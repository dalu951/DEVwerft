//! Arbeitskopien paralleler Agenten sofort startklar machen (ADR-0076): Dateien
//! wie `.env` mitnehmen, einen eigenen Port vergeben, den Einrichtungsbefehl des
//! Projekts ausführen und den Platz im Blick behalten.
//!
//! Einstellungen und Ports stehen im Konfigordner der App. Dort kommt kein Agent
//! heran, und ein Pull kann den Befehl nicht ändern.

mod carry;
mod command;
mod port;
mod setup;
mod space;
mod store;
mod supply;

use std::collections::BTreeSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::git::{GitError, Leftover, MergeOutcome, Repo, Withheld, Worktree};
use crate::sandbox::{is_broad, is_secret_place, project_of};
use crate::storage::with_path_lock;
use crate::trust::Untrusted;
pub use carry::{SkipReason, Skipped};
pub(crate) use carry::{pick as carried_file, replace as replace_files};
pub(crate) use command::parse as parse_commands;
pub use port::PORTS_EACH;
pub use setup::{SetupReport, SetupRun, Suggestion};
pub use space::Space;
pub use store::CopySettings;
pub(crate) use store::setup_commands;
use store::{Record, Store};
pub use supply::{Gap, Supplier, Supply};
pub(crate) use supply::{lacks_packages, program_in, python_commands};

#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Untrusted(#[from] Untrusted),
    #[error("Die Datei gibt es im Projekt nicht: {0}")]
    FileMissing(String),
    #[error("Nur einzelne Dateien im Projekt lassen sich mitnehmen: {0}")]
    NotAFile(String),
    #[error("Git verwaltet diese Datei schon, sie kommt von selbst mit: {0}")]
    Tracked(String),
    #[error("Die Datei ist zu groß zum Mitnehmen: {0}")]
    TooLarge(String),
    #[error(
        "Schreibe einen Befehl je Zeile. Zeichen wie &&, | und > gehen hier nicht. Brauchst du sie, \
         lege ein Skript ins Projekt und rufe es auf: {0}"
    )]
    Shell(String),
    #[error("Ein Anführungszeichen ist nicht geschlossen: {0}")]
    Quote(String),
    #[error("Den Ordner gibt es nicht: {0}")]
    PlaceMissing(String),
    #[error("Dieser Ordner umfasst zu viel. Wähle einen Unterordner: {0}")]
    PlaceTooBroad(String),
    #[error("In diesem Ordner liegen Zugangsdaten. Wähle einen anderen: {0}")]
    PlaceSecret(String),
    #[error("Dieser Ordner liegt in einem Git-Projekt. Wähle einen außerhalb: {0}")]
    PlaceInRepo(String),
    #[error("Es ist kein Port mehr frei. Verwirf Arbeitskopien, die du nicht mehr brauchst.")]
    NoPort,
    #[error("Dateifehler: {0}")]
    Io(#[from] std::io::Error),
}

/// Eine Arbeitskopie mit dem, was sie startklar macht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Copy {
    #[serde(flatten)]
    pub worktree: Worktree,
    /// Erster von [`PORTS_EACH`] Ports, die nur diese Arbeitskopie nutzt.
    pub port: Option<u16>,
    /// Der Einrichtungsbefehl ist hier noch nicht durchgelaufen.
    pub needs_setup: bool,
}

/// Eine frisch angelegte Arbeitskopie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Created {
    #[serde(flatten)]
    pub copy: Copy,
    /// Gewünschte Dateien, die nicht mitkamen.
    pub skipped: Vec<Skipped>,
}

/// Alle Arbeitskopien dieses Rechners.
#[derive(Debug, Clone)]
pub struct Copies {
    store: Store,
    home: PathBuf,
    /// Wo Arbeitskopien liegen, wenn das Projekt nichts anderes wünscht.
    default_place: PathBuf,
}

fn real(path: &Path) -> PathBuf {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl Copies {
    pub fn new(
        file: impl Into<PathBuf>,
        home: impl AsRef<Path>,
        default_place: impl Into<PathBuf>,
    ) -> Self {
        Self {
            store: Store::new(file),
            home: real(home.as_ref()),
            default_place: default_place.into(),
        }
    }

    /// `None`, solange für das Projekt noch nichts eingestellt ist.
    pub fn settings(&self, repo: &Repo) -> Result<Option<CopySettings>, CopyError> {
        Ok(self.store.settings(&repo.main_root()?))
    }

    pub fn save(&self, repo: &Repo, settings: &CopySettings) -> Result<CopySettings, CopyError> {
        let root = repo.main_root()?;
        let main = Repo::open(&root)?;
        command::parse(&settings.setup)?;
        let mut carry = BTreeSet::new();
        for path in settings.carry.iter().filter(|p| !p.trim().is_empty()) {
            carry.insert(carry::check(&main, &root, path)?);
        }
        let saved = CopySettings {
            setup: settings.setup.trim().to_string(),
            carry: carry.into_iter().collect(),
            place: settings
                .place
                .as_deref()
                .map(|place| self.check_place(place))
                .transpose()?,
        };
        self.store.save_settings(&root, &saved)?;
        Ok(saved)
    }

    fn check_place(&self, place: &Path) -> Result<PathBuf, CopyError> {
        let shown = place.display().to_string();
        let real = dunce::canonicalize(place)
            .ok()
            .filter(|p| p.is_dir())
            .ok_or_else(|| CopyError::PlaceMissing(shown.clone()))?;
        if is_broad(&real, &self.home) {
            return Err(CopyError::PlaceTooBroad(shown));
        }
        if is_secret_place(&real, &self.home) {
            return Err(CopyError::PlaceSecret(shown));
        }
        if Repo::open(&real).is_ok() {
            return Err(CopyError::PlaceInRepo(shown));
        }
        Ok(real)
    }

    /// Ordner für die Arbeitskopien eines Projekts, nie im Projektordner, damit
    /// sie dort weder in `git status` noch in Suchen auftauchen.
    fn base_dir(&self, root: &Path, settings: &CopySettings) -> Result<PathBuf, CopyError> {
        let place = match &settings.place {
            // Etwa ein abgezogenes Laufwerk: nicht still woanders anlegen.
            Some(place) => self.check_place(place)?,
            None => self.default_place.clone(),
        };
        let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let mut hasher = DefaultHasher::new();
        canonical.hash(&mut hasher);
        let name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "projekt".into());
        Ok(place.join(format!("{name}-{:08x}", hasher.finish() as u32)))
    }

    /// Legt eine Arbeitskopie an, nimmt die gewünschten Dateien mit und vergibt
    /// einen Port. Der Einrichtungsbefehl läuft erst mit [`Copies::set_up`].
    pub fn create(
        &self,
        repo: &Repo,
        task: &str,
        agent: &str,
        from: Option<&str>,
    ) -> Result<Created, CopyError> {
        let root = repo.main_root()?;
        let settings = self.store.settings(&root).unwrap_or_default();
        self.create_with(repo, &root, &settings, task, agent, from)
    }

    /// Eine Arbeitskopie ohne mitgenommene Dateien, für Arbeit, bei der fremde
    /// Texte im Spiel sind. Die Einrichtung gilt als noch offen.
    pub fn create_bare(
        &self,
        repo: &Repo,
        task: &str,
        agent: &str,
        from: Option<&str>,
    ) -> Result<Copy, CopyError> {
        let root = repo.main_root()?;
        let settings = CopySettings {
            carry: Vec::new(),
            ..self.store.settings(&root).unwrap_or_default()
        };
        let created = self.create_with(repo, &root, &settings, task, agent, from)?;
        Ok(created.copy)
    }

    fn create_with(
        &self,
        repo: &Repo,
        root: &Path,
        settings: &CopySettings,
        task: &str,
        agent: &str,
        from: Option<&str>,
    ) -> Result<Created, CopyError> {
        let base = self.base_dir(root, settings)?;
        // Jede Kopie steht in der Git-Konfiguration des Projekts, und dort
        // schreibt immer nur einer. Zehn Threads beginnen aber zugleich.
        with_path_lock(root, || {
            let worktree = repo.add_worktree_from(&base, task, agent, from)?;
            let prepared = self.prepare(repo, root, &worktree, settings);
            if prepared.is_err() {
                // Eine halbe Arbeitskopie nützt niemandem.
                let _ = self.forget(repo, &worktree);
                let _ = repo.remove_worktree(&worktree.name, true);
            }
            let skipped = prepared?;
            Ok(Created {
                copy: self.describe(worktree, settings),
                skipped,
            })
        })
    }

    fn prepare(
        &self,
        repo: &Repo,
        root: &Path,
        worktree: &Worktree,
        settings: &CopySettings,
    ) -> Result<Vec<Skipped>, CopyError> {
        self.store.add(&worktree.path, |stored| {
            let used = stored.copies.values().map(|c| c.port).collect();
            Ok::<_, CopyError>(Record {
                project: real(root),
                port: port::pick(&used).ok_or(CopyError::NoPort)?,
                carried: settings.carry.clone(),
                ready: settings.setup.is_empty(),
            })
        })?;
        // Vor dem Kopieren: Git soll die Dateien nie zu sehen bekommen.
        self.refresh_excludes(repo)?;
        carry::copy(root, &worktree.path, &settings.carry)
    }

    /// Nimmt eine Arbeitskopie aus dem Verzeichnis, ihr Port wird frei.
    fn forget(&self, repo: &Repo, worktree: &Worktree) -> Result<(), CopyError> {
        self.store.remove(&worktree.path)?;
        self.refresh_excludes(repo)
    }

    fn refresh_excludes(&self, repo: &Repo) -> Result<(), CopyError> {
        let root = repo.main_root()?;
        let mut paths: BTreeSet<String> = self
            .store
            .settings(&root)
            .unwrap_or_default()
            .carry
            .into_iter()
            .collect();
        paths.extend(self.store.carried(&real(&root)));
        Ok(repo.exclude(&paths)?)
    }

    fn describe(&self, worktree: Worktree, settings: &CopySettings) -> Copy {
        let record = self.store.record(&worktree.path);
        Copy {
            port: record.as_ref().map(|r| r.port),
            needs_setup: !settings.setup.is_empty()
                && !worktree.missing
                && record.is_some_and(|r| !r.ready),
            worktree,
        }
    }

    pub fn list(&self, repo: &Repo) -> Result<Vec<Copy>, CopyError> {
        let settings = self.settings(repo)?.unwrap_or_default();
        Ok(repo
            .worktrees()?
            .into_iter()
            .map(|wt| self.describe(wt, &settings))
            .collect())
    }

    /// Was aus dieser Arbeitskopie nie in einen Commit darf.
    fn withheld(&self, repo: &Repo, worktree: &Worktree) -> Result<Withheld, CopyError> {
        let root = repo.main_root()?;
        let mut paths = self.store.settings(&root).unwrap_or_default().carry;
        if let Some(record) = self.store.record(&worktree.path) {
            paths.extend(record.carried);
        }
        Ok(Withheld::new(paths, &[&root, &worktree.path]))
    }

    /// Sichert offene Änderungen, führt zusammen und räumt bei Erfolg die
    /// Arbeitskopie samt Branch auf.
    pub fn merge(&self, repo: &Repo, name: &str, message: &str) -> Result<MergeOutcome, CopyError> {
        self.merge_accepting(repo, name, message, &[])
    }

    /// Wie [`Copies::merge`]. Die Konfliktzeichen in `accepted` hat der Mensch
    /// gesehen und als Absicht bestätigt.
    pub fn merge_accepting(
        &self,
        repo: &Repo,
        name: &str,
        message: &str,
        accepted: &[Leftover],
    ) -> Result<MergeOutcome, CopyError> {
        // Zwei Merges zugleich im selben Ordner hielten sich gegenseitig für
        // ungesicherte Änderungen.
        with_path_lock(&repo.main_root()?, || {
            self.merge_alone(repo, name, message, accepted)
        })
    }

    fn merge_alone(
        &self,
        repo: &Repo,
        name: &str,
        message: &str,
        accepted: &[Leftover],
    ) -> Result<MergeOutcome, CopyError> {
        // Der Agent hat einen Konflikt angefangen und nicht zu Ende gelöst.
        let files = repo.worktree_conflicts(name)?;
        if !files.is_empty() {
            return Ok(MergeOutcome::Conflicts { files });
        }
        let worktree = repo.worktree(name)?;
        let withheld = self.withheld(repo, &worktree)?;
        repo.commit_worktree_without(name, message, &withheld)?;
        let outcome = repo.merge_worktree_without(name, &withheld, accepted)?;
        if matches!(
            outcome,
            MergeOutcome::Merged { .. } | MergeOutcome::UpToDate
        ) {
            repo.remove_worktree(name, true)?;
            self.forget(repo, &worktree)?;
        }
        Ok(outcome)
    }

    /// Sichert offene Änderungen der Arbeitskopie in ihrem Branch, ohne
    /// Geheimdateien und ohne `aside`. `None`, wenn es nichts zu sichern gab.
    pub fn commit(
        &self,
        repo: &Repo,
        name: &str,
        message: &str,
        aside: &[String],
    ) -> Result<Option<String>, CopyError> {
        let worktree = repo.worktree(name)?;
        let withheld = self.withheld(repo, &worktree)?.and(aside);
        Ok(repo.commit_worktree_without(name, message, &withheld)?)
    }

    /// Nimmt Geheimdateien aus den Commits der Arbeitskopie.
    pub fn purge(&self, repo: &Repo, name: &str, message: &str) -> Result<(), CopyError> {
        let worktree = repo.worktree(name)?;
        let withheld = self.withheld(repo, &worktree)?;
        Ok(repo.purge_worktree(name, message, &withheld)?)
    }

    /// Verwirft eine Arbeitskopie. Bleibt der Branch, steht danach alle Arbeit
    /// darin, aber keine Geheimdatei.
    pub fn remove(
        &self,
        repo: &Repo,
        name: &str,
        keep_branch: Option<&str>,
    ) -> Result<(), CopyError> {
        with_path_lock(&repo.main_root()?, || {
            let worktree = repo.worktree(name)?;
            if let Some(message) = keep_branch.filter(|_| !worktree.missing) {
                self.purge(repo, name, message)?;
            }
            repo.remove_worktree(name, keep_branch.is_none())?;
            self.forget(repo, &worktree)
        })
    }

    /// Eigener Port von `workdir`, falls es eine Arbeitskopie ist.
    pub fn port(&self, workdir: &Path) -> Option<u16> {
        Some(self.store.record(workdir)?.port)
    }

    /// Was der Agent in `workdir` zusätzlich zu seinem Auftrag wissen muss.
    pub fn note(&self, workdir: &Path) -> Option<String> {
        let record = self.store.record(workdir)?;
        let (first, last) = (record.port, record.port + PORTS_EACH - 1);
        let mut note = format!(
            "Hinweis von DEVwerft: Neben dir arbeiten weitere Agenten an eigenen Kopien dieses \
             Projekts. Starte Server deshalb nur auf Port {first}, er steht auch in der \
             Umgebungsvariable PORT. Beachtet ein Programm sie nicht, gib ihn an, zum Beispiel \
             `npm run dev -- --port {first}`. Brauchst du weitere Ports, nimm die bis {last}. \
             Trage diese Nummern nicht in Dateien des Projekts ein."
        );
        if !record.carried.is_empty() {
            note.push_str(&format!(
                " Diese Dateien können Geheimnisse enthalten und gehören in keinen Commit: {}.",
                record.carried.join(", ")
            ));
        }
        Some(note)
    }

    /// Belegter Platz je Arbeitskopie.
    pub fn space(&self, repo: &Repo) -> Result<Vec<Space>, CopyError> {
        Ok(repo
            .worktrees()?
            .into_iter()
            .filter(|wt| !wt.missing)
            .map(|wt| space::measure(&wt.name, &wt.path, &self.kept(&wt.path)))
            .collect())
    }

    /// Löscht, was sich jederzeit neu herstellen lässt (`node_modules`,
    /// `target` …). Danach muss die Einrichtung wieder laufen.
    pub fn slim(&self, repo: &Repo, name: &str) -> Result<(), CopyError> {
        let worktree = repo.worktree(name)?;
        let spare = space::rebuildable(&worktree.path, &self.kept(&worktree.path));
        if spare.is_empty() {
            return Ok(());
        }
        self.store.set_ready(&worktree.path, false)?;
        Ok(space::slim(&worktree.path, &spare)?)
    }

    /// Löscht alte Pakete einer Kopie, in der seit `before` nichts mehr geschah
    /// (ADR-0148). Gibt den frei gewordenen Platz zurück. Ob dort gerade ein
    /// Agent arbeitet, weiß nur die App.
    pub fn tidy(&self, repo: &Repo, name: &str, before: SystemTime) -> Result<u64, CopyError> {
        let worktree = repo.worktree(name)?;
        // Kopien, die nicht im Verzeichnis stehen, hat jemand anders angelegt.
        let Some(record) = self.store.record(&worktree.path) else {
            return Ok(0);
        };
        if worktree.missing || port::is_used(record.port) {
            return Ok(0);
        }
        if let Some(beside) = worktree.path.parent() {
            crate::space::sweep(beside);
        }
        let freed = space::tidy(&worktree.path, &record.carried, before);
        // Auch nach einem Fehler: Ein Teil kann schon weg sein.
        if !matches!(freed, Ok(0)) {
            self.store.set_ready(&worktree.path, false)?;
        }
        Ok(freed?)
    }

    /// Alle Projekte, zu denen Arbeitskopien im Verzeichnis stehen.
    pub fn projects(&self) -> BTreeSet<PathBuf> {
        self.store.projects()
    }

    fn kept(&self, path: &Path) -> Vec<String> {
        self.store
            .record(path)
            .map(|r| r.carried)
            .unwrap_or_default()
    }
}

/// Das Projekt hinter einem Ordner, wie es im Verzeichnis steht.
fn project_key(path: &Path) -> PathBuf {
    real(&project_of(&real(path)))
}
