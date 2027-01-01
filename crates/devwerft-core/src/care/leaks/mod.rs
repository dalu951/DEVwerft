//! Verratene Schlüssel (ADR-0142): findet Zugangsdaten auch in alten Commits und
//! hält jeden Fund offen, bis der Mensch den alten Schlüssel gesperrt hat. Ihn
//! nur aus dem Code zu nehmen genügt nicht, denn im Verlauf bleibt er lesbar.
//!
//! In der Ablage steht nie ein Schlüssel, nur seine Prüfsumme und höchstens die
//! letzten vier Zeichen.

mod provider;
mod trace;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use git2::{Oid, Repository};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use provider::Provider;
pub(crate) use trace::{Traced, trace};

use super::security::{RULES_VERSION, SecretFinding, find_marked};
use crate::git::{GitError, Repo};

/// Eine Stelle in den heutigen Dateien.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub file: String,
    pub line: usize,
}

/// Der früheste Commit, in dem der Schlüssel steht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    /// Gekürzte Kennung.
    pub commit: String,
    pub at: i64,
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Der alte Schlüssel ist beim Anbieter gesperrt.
    Revoked,
    /// Es war nie ein echter, etwa ein Beispiel in einem Test.
    Harmless,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settled {
    pub verdict: Verdict,
    pub at: i64,
}

/// Ein gefundener Schlüssel, egal an wie vielen Stellen er steht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leak {
    /// Prüfsumme des Schlüssels.
    pub id: String,
    pub rule: String,
    /// Höchstens die letzten vier Zeichen.
    pub tail: String,
    /// Fehlt, solange der Schlüssel in keinem Commit steht.
    pub origin: Option<Origin>,
    pub current: Vec<Place>,
    pub settled: Option<Settled>,
}

impl Leak {
    pub fn open(&self) -> bool {
        self.settled.is_none()
    }

    fn new(finding: &SecretFinding) -> Self {
        Self {
            id: finding.id.clone(),
            rule: finding.rule.clone(),
            tail: finding.tail.clone(),
            origin: None,
            current: Vec::new(),
            settled: None,
        }
    }

    /// Für Listen, die nur Fundstellen kennen. Der Commit ist die beständigste.
    pub fn finding(&self) -> SecretFinding {
        let now = self.current.first();
        let (file, line) = match (&self.origin, now) {
            (Some(o), _) => (o.file.clone(), o.line),
            (None, Some(p)) => (p.file.clone(), p.line),
            (None, None) => (String::new(), 0),
        };
        SecretFinding {
            file,
            line,
            rule: self.rule.clone(),
            preview: format!("••••••{}", self.tail),
            id: self.id.clone(),
            tail: self.tail.clone(),
        }
    }
}

/// Ein Fund für die Oberfläche, mit dem passenden Anbieter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Guided {
    #[serde(flatten)]
    pub leak: Leak,
    pub provider: Option<Provider>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Leaks {
    /// Offene zuerst, darunter die mit bekanntem Anbieter, darunter die neuesten.
    pub list: Vec<Guided>,
    /// Das Projekt ist ohne seinen ganzen Verlauf hier, Älteres blieb ungeprüft.
    pub shallow: bool,
}

impl Leaks {
    pub fn open(&self) -> impl Iterator<Item = &Leak> {
        self.list.iter().map(|g| &g.leak).filter(|l| l.open())
    }
}

#[derive(Debug, Error)]
pub enum LeakError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error("Diesen Fund gibt es nicht mehr. Prüfe das Projekt noch einmal.")]
    Unknown,
    #[error("Die Liste der verratenen Schlüssel ließ sich nicht lesen oder speichern: {0}")]
    Io(#[from] std::io::Error),
}

/// Was zu einem Projekt schon bekannt ist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    /// Mit diesen Regeln wurde der Verlauf durchsucht.
    rules: u32,
    /// Bis zu diesen Commits, der Rest ist neu.
    tips: Vec<String>,
    leaks: BTreeMap<String, Leak>,
    /// Vom Menschen im Code als harmlos markiert.
    marked: BTreeSet<String>,
    /// War das Repository beim letzten Durchlauf flach geklont?
    #[serde(default)]
    was_shallow: bool,
}

type Projects = BTreeMap<String, Known>;

/// Alle Funde aller Projekte in einer Datei im Konfigordner.
pub struct LeakStore {
    file: PathBuf,
}

impl LeakStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn known(&self, root: &Path) -> Result<Known, LeakError> {
        let mut all: Projects = crate::damaged::read(&self.file)?;
        Ok(all.remove(&entry(root)).unwrap_or_default())
    }

    fn change<T>(
        &self,
        root: &Path,
        work: impl FnOnce(&mut Known) -> Result<T, LeakError>,
    ) -> Result<T, LeakError> {
        crate::storage::with_path_lock(&self.file, || {
            let mut all: Projects = crate::damaged::read(&self.file)?;
            let known = all.entry(entry(root)).or_default();
            let before = known.clone();
            let out = work(known)?;
            if *known != before {
                let text = serde_json::to_string_pretty(&all).map_err(std::io::Error::other)?;
                crate::storage::write_atomic(&self.file, text.as_bytes())?;
            }
            Ok(out)
        })
    }

    /// Durchsucht die heutigen Dateien und alles, was seit dem letzten Mal an
    /// Commits dazukam. Beim ersten Mal (oder nach einem Unshallow) ist das der
    /// ganze Verlauf.
    pub fn scan(&self, project: &Path) -> Result<Leaks, LeakError> {
        let repo = Repo::open(project)?;
        let root = repo.info()?.root;
        let git = Repository::open(&root).map_err(GitError::from)?;
        let known = self.known(&root)?;
        let shallow = git.is_shallow();
        let unshallowed = known.was_shallow && !shallow;
        let old: Vec<Oid> = known
            .tips
            .iter()
            .filter(|_| known.rules == RULES_VERSION && !unshallowed)
            .filter_map(|id| Oid::from_str(id).ok())
            .collect();
        let tips = trace::tips(&git).map_err(GitError::from)?;
        let traced = trace(&git, &tips, &old).map_err(GitError::from)?;
        let now = find_marked(&repo)?;
        let known = self.change(&root, |known| {
            known.add(traced, now);
            known.rules = RULES_VERSION;
            known.tips = tips.iter().map(Oid::to_string).collect();
            known.was_shallow = shallow;
            Ok(known.clone())
        })?;
        Ok(known.leaks(shallow))
    }

    /// Hält fest, was aus einem Fund wurde. `None` öffnet ihn wieder.
    pub fn settle(
        &self,
        project: &Path,
        id: &str,
        verdict: Option<Verdict>,
        now: i64,
    ) -> Result<Leaks, LeakError> {
        let root = Repo::open(project)?.info()?.root;
        let shallow = Repository::open(&root).is_ok_and(|r| r.is_shallow());
        self.change(&root, |known| {
            let leak = known.leaks.get_mut(id).ok_or(LeakError::Unknown)?;
            leak.settled = verdict.map(|verdict| Settled { verdict, at: now });
            Ok(known.clone().leaks(shallow))
        })
    }

    /// Prüfsummen, die dem Spiegeln nicht mehr im Weg stehen.
    pub fn settled(&self, project: &Path) -> Result<BTreeSet<String>, LeakError> {
        let root = Repo::open(project)?.info()?.root;
        let known = self.known(&root)?;
        let settled = known.leaks.into_values().filter(|l| !l.open());
        Ok(settled.map(|l| l.id).collect())
    }
}

impl Known {
    fn add(&mut self, traced: Traced, now: Vec<(SecretFinding, bool)>) {
        // Alte, nur nach Fingerabdruck abgelegte Einträge nicht mehr global nutzen.
        self.marked.retain(|entry| entry.contains(':'));
        self.marked.extend(traced.marked);
        self.marked
            .extend(now.iter().filter(|(_, m)| *m).map(|(f, _)| mark_id(f)));
        for leak in self.leaks.values_mut() {
            leak.current.clear();
        }
        for (finding, origin) in traced.found {
            if let Some(leak) = self.leak(&finding) {
                leak.origin.get_or_insert(origin);
            }
        }
        for (finding, _) in now.iter().filter(|(_, marked)| !marked) {
            if let Some(leak) = self.leak(finding) {
                leak.current.push(Place {
                    file: finding.file.clone(),
                    line: finding.line,
                });
            }
        }
        // Was nie in einem Commit stand und wieder weg ist, hat nichts verraten.
        self.leaks
            .retain(|_, l| l.origin.is_some() || !l.current.is_empty() || !l.open());
    }

    /// Der Fund zu diesem Schlüssel. Eine Markierung im Code verhindert nur neue
    /// Einträge an exakt dieser Stelle. Einen offenen Fund räumt sie nicht weg,
    /// sonst könnte ihn ein Agent mit einem Kommentar erledigen.
    fn leak(&mut self, finding: &SecretFinding) -> Option<&mut Leak> {
        if self.marked.contains(&mark_id(finding)) && !self.leaks.contains_key(&finding.id) {
            return None;
        }
        let leak = self.leaks.entry(finding.id.clone());
        Some(leak.or_insert_with(|| Leak::new(finding)))
    }

    fn leaks(self, shallow: bool) -> Leaks {
        let mut list: Vec<Guided> = self
            .leaks
            .into_values()
            .map(|leak| Guided {
                provider: provider::provider(&leak.rule),
                leak,
            })
            .collect();
        list.sort_by_key(|g| {
            let at = g.leak.origin.as_ref().map_or(i64::MAX, |o| o.at);
            (!g.leak.open(), g.provider.is_none(), -at)
        });
        Leaks { list, shallow }
    }
}

/// Eindeutiger Schlüssel für eine markierte Fundstelle (`devwerft:ignore`).
pub(crate) fn mark_id(finding: &SecretFinding) -> String {
    format!("{}:{}:{}", finding.id, finding.file, finding.line)
}

fn entry(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altes_known_ohne_was_shallow_laedt_als_false() {
        let json = r#"{"rules": 1, "tips": [], "leaks": {}, "marked": []}"#;
        let known: Known = serde_json::from_str(json).unwrap();
        assert!(!known.was_shallow);
    }

    #[test]
    fn unshallow_durchsucht_aeltere_commits_erneut() {
        let dir = tempfile::tempdir().unwrap();
        let store_dir = tempfile::tempdir().unwrap();
        let store = LeakStore::new(&store_dir.path().join("leaks.json"));
        let git = Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.com").unwrap();

        let commit = |parent: Option<&git2::Commit<'_>>, name: &str, body: &str| {
            std::fs::write(dir.path().join(name), body).unwrap();
            let mut idx = git.index().unwrap();
            idx.add_path(Path::new(name)).unwrap();
            idx.write().unwrap();
            let tree = git.find_tree(idx.write_tree().unwrap()).unwrap();
            let parents: Vec<&git2::Commit<'_>> = parent.into_iter().collect();
            git.commit(Some("HEAD"), &sig, &sig, name, &tree, &parents)
                .unwrap()
        };

        let secret = format!("ghp_{}", "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8");
        let first_id = commit(None, "old.txt", &format!("token = {secret}\n"));
        let first = git.find_commit(first_id).unwrap();
        let second_id = commit(Some(&first), "new.txt", "harmlos\n");
        std::fs::remove_file(dir.path().join("old.txt")).unwrap();
        let mut idx = git.index().unwrap();
        idx.remove_path(Path::new("old.txt")).unwrap();
        idx.write().unwrap();
        let tree = git.find_tree(idx.write_tree().unwrap()).unwrap();
        let second = git.find_commit(second_id).unwrap();
        let tip_id = git
            .commit(Some("HEAD"), &sig, &sig, "remove", &tree, &[&second])
            .unwrap();

        // Als flachen Klon markieren: `tip_id` gilt als Wurzel, ältere Commits fehlen.
        let shallow_file = git.path().join("shallow");
        std::fs::write(&shallow_file, format!("{tip_id}\n")).unwrap();
        let first_scan = store.scan(dir.path()).unwrap();
        assert!(first_scan.shallow);
        assert!(first_scan.list.is_empty());

        // Nach dem Unshallow muss der frühere Commit trotz gleichem `tip_id` geprüft werden.
        std::fs::remove_file(&shallow_file).unwrap();
        let second_scan = store.scan(dir.path()).unwrap();
        assert!(!second_scan.shallow);
        assert_eq!(second_scan.list.len(), 1);
    }
}
