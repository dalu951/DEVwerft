//! Zurück zu einem gesicherten Stand, mit Code, Daten und Plan (ADR-0069).
//!
//! Vor jeder Reise entsteht eine Kopie der jetzigen Daten. Deshalb lässt sich
//! auch das Zurückgehen wieder umkehren.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::model::{Journey, LogKind, Stage, Status};
use super::report::Round;
use super::trouble::Trouble;
use super::workshop::{commit_all, failed, git, settle_repo};
use crate::care::git_command;
use crate::git::Repo;
use crate::process::HeldOutput;
use crate::project::Block;
use crate::roadmap::{REOPENED, Rewound, Roadmap, TRAILER, rewind, store};
use crate::trial::KEPT;
use crate::vault::{self, Copy, DATA, DATABASE, Migrations, Now, OWN_BACKUPS, Vault, VaultError};

/// So viele Datenkopien stehen zur Wahl.
const MAX_OFFERS: usize = 8;

/// Welche Daten nach dem Zurückgehen gelten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DataChoice {
    /// Die jetzigen bleiben.
    Keep,
    Copy {
        id: String,
    },
    /// Das Produkt beginnt mit einer leeren Datenbank.
    Empty,
}

/// Eine Datenkopie, die zum gewählten Stand passt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub id: String,
    pub at: i64,
    pub entries: Option<u64>,
    /// Diese Kopie wurde zu genau diesem Stand gemerkt.
    pub own: bool,
}

impl Offer {
    fn of(copy: Copy, own: bool) -> Self {
        Self {
            id: copy.id,
            at: copy.at,
            entries: copy.entries,
            own,
        }
    }
}

/// Was beim Zurückgehen geschieht, bevor es geschieht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outlook {
    /// Schritte, die danach nicht mehr im Produkt sind.
    pub undone: Vec<String>,
    /// Einträge, die jetzt im Produkt stehen. `None` ohne Daten.
    pub now: Option<Offer>,
    /// Können die jetzigen Daten bleiben?
    pub keep_fits: bool,
    pub copies: Vec<Offer>,
    pub proposal: DataChoice,
}

/// Wie gut eine Datenbank zu den Umstellungen eines Stands passt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// Der Code von damals kennt diese Form nicht.
    No,
    /// Ein älterer Stand, den der Code beim Start selbst nachzieht.
    Older,
    Exact,
}

fn fit(applied: Option<&Migrations>, wanted: Option<&Migrations>) -> Fit {
    // Ohne Verzeichnis lässt sich nichts einwenden.
    let (Some(applied), Some(wanted)) = (applied, wanted) else {
        return Fit::Exact;
    };
    if applied == wanted {
        Fit::Exact
    } else if applied.iter().all(|(n, sum)| wanted.get(n) == Some(sum)) {
        Fit::Older
    } else {
        Fit::No
    }
}

fn known_commit(commit: &str) -> Result<(), String> {
    if commit.len() < 7 || !commit.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Dieser Stand ist nicht bekannt.".into());
    }
    Ok(())
}

/// Eine Datei aus einem Commit, unverändert.
pub(super) fn file_at(root: &Path, commit: &str, path: &str) -> Option<Vec<u8>> {
    let out = git_command(root, None)
        .args(["cat-file", "blob", &format!("{commit}:{path}")])
        .held_output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// Die Umstellungen, die der Code in `commit` mitbringt, mit denselben
/// Prüfsummen wie in `server/db.js`. `None`, wenn er keine hat.
fn migrations_at(root: &Path, commit: &str) -> Option<Migrations> {
    let list = git(
        root,
        &["ls-tree", "-z", "--name-only", commit, "migrations/"],
    )
    .ok()?;
    let found: Migrations = list
        .split('\0')
        .filter(|path| path.ends_with(".sql"))
        .filter_map(|path| {
            let sql = String::from_utf8(file_at(root, commit, path)?).ok()?;
            let sum = Sha256::digest(sql.replace("\r\n", "\n").as_bytes());
            let sum = sum.iter().map(|b| format!("{b:02x}")).collect();
            Some((path.strip_prefix("migrations/")?.to_string(), sum))
        })
        .collect::<BTreeMap<_, _>>();
    (!found.is_empty()).then_some(found)
}

fn plan_at(root: &Path, commit: &str) -> Option<Roadmap> {
    let text = file_at(root, commit, &format!("{}/{}", store::DIR, store::FILE))?;
    serde_json::from_slice(&text).ok()
}

/// Die Daten, wie sie zu Stand Nummer `nr` gehörten. Beim jetzigen entsteht eine
/// Kopie. Sonst ist es die letzte passende, bevor der nächste Stand kam: Vor
/// jeder Änderung am Produkt hebt DEVwerft die Daten auf.
pub(super) fn copy_for(
    journey: &Journey,
    nr: usize,
    vault: &Vault,
) -> Result<Option<Copy>, VaultError> {
    let root = &journey.project;
    let Some(next) = nr.checked_sub(1).map(|i| journey.savepoints[i].at) else {
        return match Block::of(root) {
            Some(_) => vault.keep(&root.join(DATA)),
            None => Ok(None),
        };
    };
    let mut copies = Data::look(root, &journey.savepoints[nr].commit, vault).copies;
    copies.retain(|(_, c)| c.at <= next);
    let exact = copies.iter().position(|(fit, _)| *fit == Fit::Exact);
    let found = exact.unwrap_or(0);
    Ok((found < copies.len()).then(|| copies.swap_remove(found).1))
}

struct Data {
    now: Option<Now>,
    fit: Fit,
    copies: Vec<(Fit, Copy)>,
}

impl Data {
    fn look(root: &Path, commit: &str, vault: &Vault) -> Self {
        let wanted = migrations_at(root, commit);
        // Nur ein Baustein hat einen Datenordner, der nicht zum Code gehört.
        let block = Block::of(root).is_some();
        let now = block.then(|| vault::now(&root.join(DATA))).flatten();
        let fit_now = now
            .as_ref()
            .map_or(Fit::Exact, |n| fit(n.migrations.as_ref(), wanted.as_ref()));
        let copies = vault
            .list()
            .into_iter()
            .filter(|_| block)
            .map(|c| (fit(c.migrations.as_ref(), wanted.as_ref()), c))
            .filter(|(fit, _)| *fit > Fit::No)
            .collect();
        Self {
            now,
            fit: fit_now,
            copies,
        }
    }

    fn proposal(&self) -> DataChoice {
        let newest = |wanted: Fit| {
            self.copies
                .iter()
                .find(|(fit, _)| *fit == wanted)
                .map(|(_, c)| DataChoice::Copy { id: c.id.clone() })
        };
        if self.now.is_some() && self.fit == Fit::Exact {
            return DataChoice::Keep;
        }
        // Eine Kopie genau dieser Form stammt von diesem Stand oder einem
        // Nachbarn. Sie geht vor älteren Daten, die jetzt im Produkt liegen.
        newest(Fit::Exact)
            .or_else(|| (self.now.is_some() && self.fit == Fit::Older).then_some(DataChoice::Keep))
            .or_else(|| newest(Fit::Older))
            .unwrap_or(if self.now.is_some() {
                DataChoice::Empty
            } else {
                DataChoice::Keep
            })
    }

    fn allows(&self, choice: &DataChoice) -> bool {
        match choice {
            DataChoice::Keep => self.fit > Fit::No,
            DataChoice::Copy { id } => self.copies.iter().any(|(_, c)| c.id == *id),
            DataChoice::Empty => self.now.is_some(),
        }
    }
}

/// Ist das der Stand, der gerade gilt? Dann geht es nur um die Daten.
fn is_current(journey: &Journey, commit: &str) -> bool {
    journey
        .savepoints
        .first()
        .is_some_and(|s| s.commit == commit)
}

/// Sieht nach, was beim Zurückgehen geschähe. Ändert nichts.
pub fn outlook(journey: &Journey, commit: &str, vault: &Vault) -> Result<Outlook, String> {
    known_commit(commit)?;
    let root = &journey.project;
    let undone = match store::load(root) {
        Ok(Some(mut plan)) if !is_current(journey, commit) => {
            let before = plan.clone();
            rewind(
                &mut plan,
                plan_at(root, commit).as_ref(),
                false,
                NaiveDate::default(),
            )
            .undone
            .iter()
            .filter_map(|id| before.task(id).map(|t| t.title.clone()))
            .collect()
        }
        _ => Vec::new(),
    };
    let data = Data::look(root, commit, vault);
    let state = journey.savepoints.iter().find(|s| s.commit == commit);
    let own = state.and_then(|s| s.copy.as_deref());
    Ok(Outlook {
        undone,
        now: data.now.as_ref().map(|n| Offer {
            id: String::new(),
            at: chrono::Utc::now().timestamp(),
            entries: n.entries,
            own: false,
        }),
        keep_fits: data.fit > Fit::No,
        proposal: data.proposal(),
        copies: data
            .copies
            .into_iter()
            .map(|(_, c)| {
                let own = own == Some(c.id.as_str());
                Offer::of(c, own)
            })
            .enumerate()
            // Die gemerkte Kopie steht auch dann zur Wahl, wenn sie alt ist.
            .filter(|(nr, offer)| *nr < MAX_OFFERS || offer.own)
            .map(|(_, offer)| offer)
            .collect(),
    })
}

/// Der ausgetauschte Datenordner. Ohne [`Swap::accept`] kommt der alte zurück.
struct Swap {
    data: PathBuf,
    old: PathBuf,
    done: bool,
}

impl Swap {
    fn begin(root: &Path, work: &Path, fresh: Option<&Path>) -> Result<Self, String> {
        let data = root.join(DATA);
        let old = work.join("vorher");
        let error = |e: std::io::Error| format!("Die Daten ließen sich nicht austauschen: {e}");
        if data.exists() {
            fs::rename(&data, &old).map_err(error)?;
        }
        let swap = Self {
            data,
            old,
            done: false,
        };
        if let Some(fresh) = fresh {
            fs::rename(fresh, &swap.data).map_err(error)?;
        }
        Ok(swap)
    }

    fn accept(mut self) {
        self.done = true;
        // Was das Produkt selbst aufgehoben hat, bleibt bei ihm.
        let own = self.old.join(OWN_BACKUPS);
        if own.is_dir() && fs::create_dir_all(&self.data).is_ok() {
            let _ = fs::rename(own, self.data.join(OWN_BACKUPS));
        }
    }
}

impl Drop for Swap {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let _ = fs::remove_dir_all(&self.data);
        if self.old.exists()
            && let Err(err) = fs::rename(&self.old, &self.data)
        {
            crate::diagnostics::fault("Datenordner nicht zurückgelegt", err);
        }
    }
}

/// Was beim Zurückgehen gewählt wurde.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Trip {
    pub commit: String,
    pub data: DataChoice,
    /// Spätere Schritte aus dem Plan nehmen, statt sie wieder zu öffnen.
    #[serde(default)]
    pub leave_out: bool,
}

/// Holt einen gesicherten Stand zurück. Entweder gelingt alles, oder Code, Daten
/// und Plan bleiben, wie sie waren. Danach ruht der Weg, wenn wieder etwas zu
/// bauen ist.
pub fn travel(
    journey: &mut Journey,
    trip: &Trip,
    vault: &Vault,
    today: NaiveDate,
    now: i64,
) -> Result<(), String> {
    known_commit(&trip.commit)?;
    let label = journey
        .savepoints
        .iter()
        .find(|s| s.commit == trip.commit)
        .map(|s| s.shown().to_string())
        .ok_or("Dieser Stand ist nicht bekannt.")?;
    let since = journey.savepoints.iter().find(|s| s.commit == trip.commit);
    let since = since.map_or(now, |s| s.at);
    let only_data = is_current(journey, &trip.commit);
    let root = journey.project.clone();
    let text = |t: Trouble| t.to_string();
    let repo = Repo::open(&root).map_err(|e| e.to_string())?;
    settle_repo(&repo, &root, &journey.base).map_err(text)?;

    let data = Data::look(&root, &trip.commit, vault);
    if !data.allows(&trip.data) {
        return Err("Diese Daten passen nicht zu dem Stand. Öffne die Auswahl noch einmal.".into());
    }
    // Zuerst anhalten, sonst fehlten der Kopie die letzten Einträge.
    if trip.data != DataChoice::Keep && vault::in_use(&root.join(DATA).join(DATABASE)) {
        return Err(
            "Dein Produkt läuft noch und benutzt die Daten. Beende es zuerst, zum Beispiel unter „Terminal“."
                .into(),
        );
    }
    let work = tempfile::Builder::new()
        .prefix("devwerft-reise-")
        .tempdir_in(repo_dir(&root).map_err(text)?)
        .map_err(|e| e.to_string())?;
    let lay_out = |id: &str| -> Result<PathBuf, VaultError> {
        let place = work.path().join("neu");
        vault.lay_out(id, &place)?;
        Ok(place)
    };
    // Erst auslegen, dann sichern: Beim Sichern könnte die älteste Kopie gehen.
    let fresh = match &trip.data {
        DataChoice::Copy { id } => Some(lay_out(id).map_err(|e| e.to_string())?),
        DataChoice::Keep | DataChoice::Empty => None,
    };
    // Die Kopie gehört noch zum bisherigen Stand, der neue beginnt danach.
    let mut now = now;
    if data.now.is_some() {
        let kept = vault
            .keep(&root.join(DATA))
            .map_err(|e| format!("Es ist nichts geändert. {e}"))?;
        now = now.max(kept.map_or(now, |c| c.at));
    }
    let swap = match trip.data {
        DataChoice::Keep => None,
        _ => Some(Swap::begin(&root, work.path(), fresh.as_deref())?),
    };

    let rewound = if only_data {
        Rewound::default()
    } else {
        let before = git(&root, &["rev-parse", "HEAD"]).map_err(text)?;
        match bring_code(&repo, &root, trip, today) {
            Ok((made, rewound)) => {
                journey.savepoint(now, &made, &label);
                vault.album().again(&trip.commit, &made);
                rewound
            }
            Err(err) => {
                // Der Stand davor ist ein Commit, nichts Ungesichertes geht verloren.
                let _ = git(&root, &["reset", "--hard", "--quiet", &before]);
                return Err(err.to_string());
            }
        }
    };
    if let Some(swap) = swap {
        swap.accept();
    }

    journey.note(
        now,
        if only_data {
            LogKind::DataRestored
        } else {
            LogKind::Restored
        },
        label,
    );
    for id in rewound.undone.iter().chain(&rewound.done) {
        journey.struggles.remove(id);
        journey.hints.remove(id);
    }
    if !only_data {
        journey.unmend(since);
        // Bilder und Klickwege zeigen den Stand, der eben noch galt (ADR-0063).
        journey.trial = None;
        journey.care = None;
        journey.round = Round::default();
        journey.overhaul.reset();
        let open = !rewound.undone.is_empty() && !trip.leave_out;
        if open && matches!(journey.stage, Stage::Check | Stage::Live) {
            journey.stage = Stage::Build;
        }
        if journey.stage != Stage::Live {
            journey.status = Status::Paused;
        }
    }
    Ok(())
}

/// Der Git-Ordner des Projekts: auf demselben Laufwerk und nie Teil eines Commits.
pub(super) fn repo_dir(root: &Path) -> Result<PathBuf, Trouble> {
    git(root, &["rev-parse", "--absolute-git-dir"]).map(PathBuf::from)
}

/// Bringt eine einzelne Datei auf den Stand von `commit`, auch wenn es sie dort
/// noch nicht gab. `true`, wenn sie vorher anders war.
pub(super) fn bring_file(root: &Path, commit: &str, path: &str) -> Result<bool, Trouble> {
    let then = file_at(root, commit, path);
    if then == file_at(root, "HEAD", path) {
        return Ok(false);
    }
    if then.is_some() {
        let source = format!("--source={commit}");
        let args = ["restore", &source, "--staged", "--worktree", "--", path];
        git(root, &args)?;
    } else {
        git(root, &["rm", "--quiet", "--force", "--", path])?;
    }
    Ok(true)
}

/// Holt den Code als neuen Commit zurück und gleicht den Plan an.
fn bring_code(
    repo: &Repo,
    root: &Path,
    trip: &Trip,
    today: NaiveDate,
) -> Result<(String, Rewound), Trouble> {
    let commit = &trip.commit;
    let mut plan = store::load(root).map_err(failed)?;
    git(
        root,
        &[
            "restore",
            &format!("--source={commit}"),
            "--staged",
            "--worktree",
            "--",
            ".",
            &format!(":(exclude){}", store::DIR),
        ],
    )?;
    // Der Vermerk, aus welchem Baustein das Produkt stammt, gehört zum Code.
    let marker = format!("{}/project.json", store::DIR);
    if file_at(root, commit, &marker).is_some() {
        let source = format!("--source={commit}");
        git(
            root,
            &["restore", &source, "--staged", "--worktree", "--", &marker],
        )?;
    }
    // Klickwege prüfen genau diesen Code. Solche von später würden an ihm scheitern.
    bring_file(root, commit, KEPT)?;
    let mut rewound = Rewound::default();
    if let Some(plan) = &mut plan {
        let then = plan_at(root, commit);
        rewound = rewind(plan, then.as_ref(), trip.leave_out, today);
        if rewound != Rewound::default() {
            store::save_version(root, plan).map_err(failed)?;
        }
    }
    let short: String = commit.chars().take(7).collect();
    let mut message = format!("revert: Zurück zum gesicherten Stand {short}");
    // Damit der Abgleich mit Git den Plan nicht wieder zurückdreht.
    for (trailer, ids) in [(REOPENED, &rewound.undone), (TRAILER, &rewound.done)] {
        if !ids.is_empty() {
            let gap = if message.contains('\n') { "\n" } else { "\n\n" };
            message.push_str(&format!("{gap}{trailer} {}", ids.join(", ")));
        }
    }
    let made = commit_all(repo, &message)?;
    Ok((made.unwrap_or_else(|| commit.clone()), rewound))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums(list: &[(&str, &str)]) -> Migrations {
        list.iter()
            .map(|(n, s)| (n.to_string(), s.to_string()))
            .collect()
    }

    fn copy(id: &str) -> Copy {
        Copy {
            id: id.into(),
            at: 0,
            digest: String::new(),
            bytes: 0,
            entries: None,
            migrations: None,
            held: false,
        }
    }

    #[test]
    fn daten_passen_nur_wenn_der_code_ihre_form_kennt() {
        let one = sums(&[("1.sql", "a")]);
        let two = sums(&[("1.sql", "a"), ("2.sql", "b")]);
        let other = sums(&[("1.sql", "a"), ("2.sql", "c")]);
        assert_eq!(fit(Some(&two), Some(&two)), Fit::Exact);
        assert_eq!(fit(Some(&one), Some(&two)), Fit::Older);
        assert_eq!(fit(Some(&two), Some(&one)), Fit::No);
        assert_eq!(fit(Some(&other), Some(&two)), Fit::No);
        assert_eq!(fit(None, Some(&two)), Fit::Exact);
        assert_eq!(fit(Some(&two), None), Fit::Exact);
    }

    #[test]
    fn vorschlag_schont_die_jetzigen_daten_wo_es_geht() {
        let id = |id: &str| DataChoice::Copy { id: id.into() };
        let data = |fit, copies: &[(Fit, &str)], now: bool| Data {
            now: now.then(Now::default),
            fit,
            copies: copies.iter().map(|(f, i)| (*f, copy(i))).collect(),
        };
        let both = [(Fit::Older, "3"), (Fit::Exact, "2"), (Fit::Exact, "1")];
        assert_eq!(data(Fit::Exact, &both, true).proposal(), DataChoice::Keep);
        assert_eq!(data(Fit::No, &both, true).proposal(), id("2"));
        assert_eq!(data(Fit::Older, &both, true).proposal(), id("2"));
        assert_eq!(
            data(Fit::Older, &both[..1], true).proposal(),
            DataChoice::Keep
        );
        assert_eq!(data(Fit::No, &both[..1], true).proposal(), id("3"));
        assert_eq!(data(Fit::No, &[], true).proposal(), DataChoice::Empty);
        assert_eq!(data(Fit::Exact, &[], false).proposal(), DataChoice::Keep);
        assert_eq!(data(Fit::Exact, &both, false).proposal(), id("2"));
        assert!(!data(Fit::No, &[], true).allows(&DataChoice::Keep));
        assert!(!data(Fit::No, &both, true).allows(&id("9")));
    }
}
