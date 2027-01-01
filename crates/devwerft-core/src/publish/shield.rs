//! Lücken in der Fassung, die online steht (ADR-0162). Die Pflege hält das
//! Projekt aktuell, im Netz läuft aber, was zuletzt veröffentlicht wurde. Hier
//! steht, wann beide verglichen werden, was das ergibt und wann DEVwerft eine
//! Korrektur ohne Nachfrage veröffentlichen darf.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::host::PublishError;
use super::prepare::{checkout, commit_of, git};
use super::shipped::shipped_packages;
use crate::care::{LockScan, find_vulnerabilities};
use crate::forge::HttpClient;
use crate::journey::{Gap, Journey, Stage, Status, gaps};
use crate::storage::{with_path_lock, write_atomic};

const HOUR: i64 = 60 * 60;
/// Neue Lücken stehen in der Datenbank zu jeder Tageszeit.
const EVERY: i64 = 12 * HOUR;
/// Ohne Verbindung.
const RETRY: i64 = HOUR;

/// Was verglichen wird.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subject {
    /// Der Commit, der online steht.
    pub shown: String,
    /// Der geprüfte neuere Stand, falls es einen gibt.
    pub ready: Option<String>,
}

/// Ein Stand und die bekannten Lücken in dem, was davon ausgeliefert wird.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stock {
    pub commit: String,
    /// So viele fremde Bausteine werden ausgeliefert.
    pub blocks: usize,
    /// Für einen Teil ließ sich nicht sagen, was darin steckt.
    pub unchecked: bool,
    pub gaps: Vec<Gap>,
}

/// Eine Korrektur, die nicht von selbst online ging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub commit: String,
    #[serde(flatten)]
    pub why: Refused,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "why", rename_all = "kebab-case")]
pub enum Refused {
    /// Fremde könnten an Daten kommen, oder es ließ sich nicht klären.
    Open,
    /// Auf dem Webspace liegen fremde Dateien.
    Conflicts,
    /// Der Stand lässt sich nicht veröffentlichen.
    Blocked,
    /// Online lief sie nicht wie geprüft.
    Setback,
    Failed {
        message: String,
    },
}

/// Warum DEVwerft trotz eingeschalteter Automatik fragt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "hold", rename_all = "kebab-case")]
pub enum Hold {
    /// Seit der Fassung im Netz hat sich mehr geändert als Bausteine.
    Changes,
    /// Bei der letzten Prüfung blieb etwas offen.
    Checks,
    /// Das Aussehen hat sich verändert.
    Look,
    /// Ein Versuch ist schon gescheitert.
    Refused { refused: Refused },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Standing {
    /// Noch nicht nachgesehen.
    Unknown,
    /// Keine bekannte Lücke in dem, was online steht.
    Fine { blocks: usize, unchecked: bool },
    /// Eine geprüfte Fassung schließt Lücken.
    Ready {
        commit: String,
        closes: Vec<Gap>,
        left: Vec<Gap>,
    },
    /// Es gibt noch keine Fassung, die hilft.
    Open { gaps: Vec<Gap> },
}

/// Was DEVwerft je Produkt über seine Fassung im Netz weiß.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shield {
    /// Sicherheitskorrekturen ohne Nachfrage veröffentlichen. Ab Werk aus.
    pub alone: bool,
    /// Der Stand des Pakets, das zuletzt für den eigenen Server hinausging.
    pub handed: Option<String>,
    shown: Option<Stock>,
    ready: Option<Stock>,
    pub checked_at: Option<i64>,
    next_at: i64,
    /// Zuletzt kam keine Auskunft.
    pub missed: bool,
    /// Seit wann es die jüngste der offenen Lücken gibt.
    pub since: i64,
    refused: Option<Refusal>,
}

/// Wann ein Stand als geprüft gilt: Das Produkt ist fertig, nichts läuft, und
/// seit der letzten Endkontrolle kam nichts dazu.
pub fn proved(journey: &Journey, tip: &str) -> bool {
    journey.stage == Stage::Live
        && journey.status == Status::Idle
        && journey.care.as_ref().is_some_and(|care| {
            commit_of(&journey.project, &care.commit).is_some()
                && !super::changed_since(&journey.project, &care.commit, tip)
        })
}

/// Was zu vergleichen ist, wenn `shown` online steht.
pub fn subject(journey: &Journey, shown: &str) -> Subject {
    let project = &journey.project;
    let ready = commit_of(project, &journey.base)
        .filter(|tip| proved(journey, tip) && super::changed_since(project, shown, tip));
    Subject {
        shown: shown.into(),
        ready,
    }
}

/// Fragt nach Lücken in beiden Ständen.
pub fn compare<H: HttpClient + ?Sized>(
    project: &Path,
    subject: &Subject,
    http: &H,
) -> Result<(Stock, Option<Stock>), PublishError> {
    let shipped = |commit: &str| -> Result<LockScan, PublishError> {
        let (_work, copy, _) = checkout(project, commit)?;
        Ok(shipped_packages(&copy))
    };
    let shown = shipped(&subject.shown)?;
    let ready = subject.ready.as_deref().map(shipped).transpose()?;
    let all: BTreeSet<_> = shown
        .packages
        .iter()
        .chain(ready.iter().flat_map(|scan| &scan.packages))
        .cloned()
        .collect();
    let all: Vec<_> = all.into_iter().collect();
    let found = if all.is_empty() {
        Vec::new()
    } else {
        find_vulnerabilities(&all, http).map_err(|e| PublishError::Local(e.to_string()))?
    };
    let stock = |commit: &str, scan: LockScan| {
        let own: Vec<_> = found
            .iter()
            .filter(|v| {
                scan.packages
                    .iter()
                    .any(|p| (&p.name, &p.version, &p.file) == (&v.package, &v.version, &v.file))
            })
            .cloned()
            .collect();
        Stock {
            commit: commit.into(),
            blocks: scan.packages.len(),
            unchecked: !scan.unchecked.is_empty(),
            gaps: gaps(&own),
        }
    };
    let ready = subject.ready.as_deref().zip(ready);
    Ok((
        stock(&subject.shown, shown),
        ready.map(|(commit, scan)| stock(commit, scan)),
    ))
}

fn ids(gaps: &[Gap]) -> BTreeSet<(&str, &str)> {
    gaps.iter()
        .flat_map(|gap| gap.ids.iter().map(|id| (gap.block.as_str(), id.as_str())))
        .collect()
}

impl Shield {
    pub fn is_due(&self, subject: &Subject, now: i64) -> bool {
        let fits = |stock: &Option<Stock>, commit: Option<&str>| {
            stock.as_ref().map(|s| s.commit.as_str()) == commit
        };
        // Eine zurückgestellte Uhr soll nicht für Wochen blind machen.
        if now >= self.next_at || self.next_at - now > EVERY {
            return true;
        }
        // Nach einem Fehlschlag nicht jede Minute neu.
        !self.missed
            && !(fits(&self.shown, Some(&subject.shown))
                && fits(&self.ready, subject.ready.as_deref()))
    }

    /// Merkt sich das Ergebnis. `true`, wenn im Netz eine Lücke neu auffiel, für
    /// die noch keine Fassung bereitliegt: Dann soll sich die Pflege beeilen.
    pub fn learn(&mut self, found: (Stock, Option<Stock>), now: i64) -> bool {
        let (shown, ready) = found;
        let before = self
            .shown
            .as_ref()
            .map(|s| ids(&s.gaps))
            .unwrap_or_default();
        let news = ids(&shown.gaps).difference(&before).next().is_some();
        if news {
            self.since = now;
        }
        self.shown = Some(shown);
        self.ready = ready;
        self.checked_at = Some(now);
        self.missed = false;
        self.next_at = now + EVERY;
        news && matches!(self.standing(), Standing::Open { gaps } if gaps.iter().any(|g| g.fixable))
    }

    /// Es kam keine Auskunft. Was bekannt ist, bleibt stehen.
    pub fn miss(&mut self, now: i64) {
        self.missed = true;
        self.next_at = now + RETRY;
    }

    fn standing(&self) -> Standing {
        let Some(shown) = &self.shown else {
            return Standing::Unknown;
        };
        if shown.gaps.is_empty() {
            return Standing::Fine {
                blocks: shown.blocks,
                unchecked: shown.unchecked,
            };
        }
        if let Some(ready) = &self.ready {
            let still = ids(&ready.gaps);
            let (left, closes): (Vec<Gap>, Vec<Gap>) = shown.gaps.iter().cloned().partition(|g| {
                g.ids
                    .iter()
                    .any(|id| still.contains(&(g.block.as_str(), id.as_str())))
            });
            if !closes.is_empty() {
                return Standing::Ready {
                    commit: ready.commit.clone(),
                    closes,
                    left,
                };
            }
        }
        Standing::Open {
            gaps: shown.gaps.clone(),
        }
    }

    /// Wie es um die Fassung im Netz steht. Was zu einem anderen Stand gehört,
    /// zählt nicht.
    pub fn standing_of(&self, subject: &Subject) -> Standing {
        if self
            .shown
            .as_ref()
            .is_none_or(|s| s.commit != subject.shown)
        {
            return Standing::Unknown;
        }
        let ready = self.ready.as_ref().map(|s| s.commit.as_str());
        if ready == subject.ready.as_deref() {
            return self.standing();
        }
        // Am Projekt wird gerade gearbeitet, die Fassung von eben gilt nicht mehr.
        Self {
            ready: None,
            ..self.clone()
        }
        .standing()
    }

    pub fn refuse(&mut self, commit: &str, why: Refused) {
        self.refused = Some(Refusal {
            commit: commit.into(),
            why,
        });
    }

    pub fn set_alone(&mut self, alone: bool) {
        self.alone = alone;
        // Wer neu einschaltet, will es noch einmal versuchen.
        self.refused = None;
    }

    /// Spricht etwas dagegen, die bereite Fassung ohne Nachfrage zu
    /// veröffentlichen? Im Zweifel fragt DEVwerft.
    pub fn hold(&self, journey: &Journey, setback: Option<&str>) -> Option<Hold> {
        let (Some(shown), Some(ready)) = (&self.shown, &self.ready) else {
            return Some(Hold::Checks);
        };
        if let Some(refused) = self.refused.as_ref().filter(|r| r.commit == ready.commit) {
            return Some(Hold::Refused {
                refused: refused.why.clone(),
            });
        }
        if setback == Some(ready.commit.as_str()) {
            return Some(Hold::Refused {
                refused: Refused::Setback,
            });
        }
        let sound = proved(journey, &ready.commit)
            && journey
                .care
                .as_ref()
                .is_some_and(|c| c.open.is_empty() && c.unchecked.is_empty() && !c.offline)
            && !ready.unchecked
            // Eine Korrektur bringt keine neue Lücke mit.
            && ids(&ready.gaps).is_subset(&ids(&shown.gaps));
        if !sound {
            return Some(Hold::Checks);
        }
        if !only_packages_changed(&journey.project, &shown.commit, &ready.commit) {
            return Some(Hold::Changes);
        }
        if journey
            .trial
            .as_ref()
            .is_some_and(|t| !t.changed.is_empty())
        {
            return Some(Hold::Look);
        }
        None
    }
}

/// Unterscheiden sich beide Stände nur in den Versionen fremder Bausteine? Der
/// Plan zählt nicht. Alles Unklare heißt nein.
pub fn only_packages_changed(project: &Path, old: &str, new: &str) -> bool {
    let Ok(list) = git(
        project,
        &[
            "diff",
            "--raw",
            "--no-renames",
            "-z",
            old,
            new,
            "--",
            ":/",
            ":(top,exclude).devwerft",
        ],
    ) else {
        return false;
    };
    let Some(files) = parse_raw_diff(&list) else {
        return false;
    };
    let read = |commit: &str, file: &str| {
        let text = git(project, &["show", &format!("{commit}:{file}")]).ok()?;
        serde_json::from_str::<Value>(&text).ok()
    };
    files.into_iter().all(|file| {
        match file.rsplit('/').next().unwrap_or_default() {
            "package-lock.json" | "npm-shrinkwrap.json" => read(old, file)
                .zip(read(new, file))
                .is_some_and(|(old, new)| only_lock_versions(old, new)),
            // Nicht-JSON-Lockfiles lassen sich ohne eigenen Parser nicht zuverlässig
            // auf Fremdquellen, Integrität und Install-Skripte prüfen → im Zweifel nachfragen.
            "pnpm-lock.yaml" | "yarn.lock" | "bun.lock" => false,
            "package.json" => read(old, file)
                .zip(read(new, file))
                .is_some_and(|(old, new)| only_versions(old, new)),
            _ => false,
        }
    })
}

/// Liest `git diff --raw --no-renames -z` und erlaubt ausschließlich reine
/// Inhaltsänderungen (`M`) an regulären, nicht ausführbaren Dateien (`100644`).
fn parse_raw_diff(raw: &str) -> Option<Vec<&str>> {
    let mut files = Vec::new();
    let mut parts = raw.split('\0');
    while let Some(head) = parts.next() {
        if head.is_empty() {
            if parts.next().is_some() {
                return None;
            }
            break;
        }
        let path = parts.next()?;
        if path.is_empty() {
            return None;
        }
        let meta = head.strip_prefix(':')?;
        let mut fields = meta.split(' ');
        let (Some(old_mode), Some(new_mode), Some(_old_oid), Some(_new_oid), Some(status), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return None;
        };
        if old_mode != "100644" || new_mode != "100644" || status != "M" {
            return None;
        }
        files.push(path);
    }
    Some(files)
}

const NPM_REGISTRY_HOST: &str = "registry.npmjs.org";

fn allowed_lock_origins(old: &Value) -> BTreeSet<(String, String, u16)> {
    fn add_resolved(entry: &Value, origins: &mut BTreeSet<(String, String, u16)>) {
        if let Some(resolved) = entry.get("resolved").and_then(Value::as_str)
            && let Some(origin) = crate::url::url_origin(resolved)
            && origin.0 == "https"
        {
            origins.insert(origin);
        }
    }
    fn collect_deps(
        deps: &serde_json::Map<String, Value>,
        origins: &mut BTreeSet<(String, String, u16)>,
    ) {
        for entry in deps.values() {
            add_resolved(entry, origins);
            if let Some(sub) = entry.get("dependencies").and_then(Value::as_object) {
                collect_deps(sub, origins);
            }
        }
    }
    let mut origins = BTreeSet::new();
    origins.insert(("https".to_string(), NPM_REGISTRY_HOST.to_string(), 443));
    if let Some(packages) = old.get("packages").and_then(Value::as_object) {
        for (key, entry) in packages {
            if !key.is_empty() {
                add_resolved(entry, &mut origins);
            }
        }
    }
    if let Some(deps) = old.get("dependencies").and_then(Value::as_object) {
        collect_deps(deps, &mut origins);
    }
    origins
}

/// Bewertet npm-SRI-Integritätsangaben. `sha1`, `md5`, leere oder verkürzte
/// Hashes gelten als ungültig.
fn integrity_rank(value: &Value) -> Option<u8> {
    let text = value.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    let mut best = None;
    for part in text.split_whitespace() {
        let (algo, digest) = part.split_once('-')?;
        let (rank, min_len) = match algo {
            "sha512" => (3, 86),
            "sha384" => (2, 64),
            "sha256" => (1, 43),
            _ => return None,
        };
        if digest.len() < min_len
            || !digest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        {
            return None;
        }
        best = Some(best.map_or(rank, |prev: u8| prev.max(rank)));
    }
    best
}

fn check_lock_entry(
    old_entry: Option<&Value>,
    new_entry: &Value,
    origins: &BTreeSet<(String, String, u16)>,
) -> bool {
    let Some(new_obj) = new_entry.as_object() else {
        return false;
    };
    let old_obj = match old_entry {
        Some(v) => {
            let Some(obj) = v.as_object() else {
                return false;
            };
            Some(obj)
        }
        None => None,
    };
    if let Some(version) = new_obj.get("version")
        && old_obj.and_then(|o| o.get("version")) != Some(version)
        && !version.as_str().is_some_and(|v| !v.contains([':', '/']))
    {
        return false;
    }
    for flag in ["hasInstallScript", "link"] {
        let new_val = new_obj.get(flag);
        let old_val = old_obj.and_then(|o| o.get(flag));
        if new_val != old_val && !matches!(new_val, None | Some(Value::Bool(false))) {
            return false;
        }
    }
    if new_obj.get("scripts") != old_obj.and_then(|o| o.get("scripts")) {
        return false;
    }
    let old_resolved = old_obj.and_then(|o| o.get("resolved"));
    let new_resolved = new_obj.get("resolved");
    if old_resolved.is_some() && new_resolved.is_none() {
        return false;
    }
    let resolved_changed = old_resolved != new_resolved;
    if resolved_changed {
        let Some(url) = new_resolved.and_then(Value::as_str) else {
            return false;
        };
        let Some(origin) = crate::url::url_origin(url) else {
            return false;
        };
        if origin.0 != "https" || !origins.contains(&origin) {
            return false;
        }
        if new_obj.get("integrity").and_then(integrity_rank).is_none() {
            return false;
        }
    }
    let old_integrity = old_obj.and_then(|o| o.get("integrity"));
    let new_integrity = new_obj.get("integrity");
    if old_integrity != new_integrity {
        if old_integrity.is_some() && new_integrity.is_none() {
            return false;
        }
        let Some(new_rank) = new_integrity.and_then(integrity_rank) else {
            return false;
        };
        if let Some(old_rank) = old_integrity.and_then(integrity_rank)
            && new_rank < old_rank
        {
            return false;
        }
    }
    true
}

fn only_lock_deps(
    old_deps: &serde_json::Map<String, Value>,
    new_deps: &serde_json::Map<String, Value>,
    origins: &BTreeSet<(String, String, u16)>,
) -> bool {
    let empty = serde_json::Map::new();
    for (name, new_entry) in new_deps {
        let old_entry = old_deps.get(name);
        if old_entry == Some(new_entry) {
            continue;
        }
        if !check_lock_entry(old_entry, new_entry, origins) {
            return false;
        }
        let old_sub = old_entry.and_then(|e| e.get("dependencies"));
        let new_sub = new_entry.get("dependencies");
        if old_sub != new_sub {
            match (old_sub, new_sub) {
                (None, Some(Value::Object(new_map))) => {
                    if !only_lock_deps(&empty, new_map, origins) {
                        return false;
                    }
                }
                (Some(Value::Object(old_map)), Some(Value::Object(new_map))) => {
                    if !only_lock_deps(old_map, new_map, origins) {
                        return false;
                    }
                }
                (_, None) => {}
                _ => return false,
            }
        }
    }
    true
}

/// Prüft `package-lock.json` / `npm-shrinkwrap.json` semantisch: keine neuen
/// Fremdquellen, keine entfernte/geschwächte Integrität, keine neuen
/// Install-Skripte oder Links und keine Skriptänderungen im Root/Workspace.
fn only_lock_versions(mut old: Value, mut new: Value) -> bool {
    if !old.is_object() || !new.is_object() {
        return false;
    }
    let origins = allowed_lock_origins(&old);
    let old_packages = old["packages"].take();
    let new_packages = new["packages"].take();
    let old_deps = old["dependencies"].take();
    let new_deps = new["dependencies"].take();
    if old != new {
        return false;
    }
    let has_packages = !old_packages.is_null() || !new_packages.is_null();
    let has_deps = !old_deps.is_null() || !new_deps.is_null();
    if !has_packages && !has_deps {
        return false;
    }
    if has_packages {
        let (Some(old_map), Some(new_map)) = (old_packages.as_object(), new_packages.as_object())
        else {
            return false;
        };
        let (Some(old_root), Some(new_root)) = (old_map.get(""), new_map.get("")) else {
            return false;
        };
        if old_root != new_root && !only_versions(old_root.clone(), new_root.clone()) {
            return false;
        }
        // Workspace-Einträge außerhalb von `node_modules/` werden wie Manifeste behandelt.
        for (key, old_entry) in old_map {
            if key.is_empty() || key.starts_with("node_modules/") {
                continue;
            }
            let Some(new_entry) = new_map.get(key) else {
                return false;
            };
            if old_entry != new_entry && !only_versions(old_entry.clone(), new_entry.clone()) {
                return false;
            }
        }
        for (key, new_entry) in new_map {
            if key.is_empty() {
                continue;
            }
            if !key.starts_with("node_modules/") {
                if !old_map.contains_key(key) {
                    return false;
                }
                continue;
            }
            let old_entry = old_map.get(key);
            if old_entry == Some(new_entry) {
                continue;
            }
            if !check_lock_entry(old_entry, new_entry, &origins) {
                return false;
            }
        }
    }
    if has_deps {
        let (Some(old_map), Some(new_map)) = (old_deps.as_object(), new_deps.as_object()) else {
            return false;
        };
        if !only_lock_deps(old_map, new_map, &origins) {
            return false;
        }
    }
    true
}

fn only_versions(mut old: Value, mut new: Value) -> bool {
    fn plain(value: &Value) -> bool {
        match value {
            // Mit `:` oder `/` käme der Baustein aus einer anderen Quelle.
            Value::String(version) => !version.contains([':', '/']),
            Value::Object(inner) => inner.values().all(plain),
            _ => false,
        }
    }
    for kind in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ] {
        let (before, after) = (old[kind].take(), new[kind].take());
        let empty = serde_json::Map::new();
        let before = before.as_object().unwrap_or(&empty);
        let after = after.as_object().unwrap_or(&empty);
        let same = before.keys().eq(after.keys())
            && after.iter().all(|(k, v)| before[k] == *v || plain(v));
        if !same {
            return false;
        }
    }
    // Damit hebt DEVwerft Bausteine an, die ein anderer mitbringt (ADR-0114).
    for path in ["overrides", "resolutions"] {
        let (before, after) = (old[path].take(), new[path].take());
        if before != after && !(after.is_null() || plain(&after)) {
            return false;
        }
    }
    old == new
}

/// Je Projekt ein Eintrag in einer Datei im Datenordner.
pub struct ShieldStore {
    file: PathBuf,
}

type Entries = BTreeMap<String, Shield>;

impl ShieldStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn read(&self) -> Result<Entries, String> {
        crate::damaged::read(&self.file)
            .map_err(|e| format!("Der Stand der Sicherheitslücken ist nicht lesbar: {e}"))
    }

    pub fn get(&self, project: &Path) -> Result<Shield, String> {
        Ok(self
            .read()?
            .remove(project.to_string_lossy().as_ref())
            .unwrap_or_default())
    }

    /// Ändert einen Eintrag und gibt zurück, was `work` liefert.
    pub fn update<T>(
        &self,
        project: &Path,
        work: impl FnOnce(&mut Shield) -> T,
    ) -> Result<T, String> {
        with_path_lock(&self.file, || {
            let mut entries = self.read()?;
            let shield = entries
                .entry(project.to_string_lossy().into_owned())
                .or_default();
            let out = work(shield);
            let text = serde_json::to_vec_pretty(&entries).map_err(|e| e.to_string())?;
            write_atomic(&self.file, &text).map_err(|e| {
                format!("Der Stand der Sicherheitslücken wurde nicht gespeichert: {e}")
            })?;
            Ok(out)
        })
    }
}
