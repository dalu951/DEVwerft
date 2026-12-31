//! Merkt sich Umstellungen, damit ihr Ergebnis einen Neustart übersteht.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::checkpoint::{Checkpoint, CheckpointFile};
use super::{Ending, Jump, State};
use crate::copies::CopyError;
use crate::harness::{Autonomy, HarnessKind};
use crate::storage::{with_path_lock, write_atomic};

#[derive(Debug, thiserror::Error)]
pub enum UpgradeError {
    #[error("Die Liste der Umstellungen ist nicht lesbar: {0}")]
    Unreadable(String),
    #[error("Die Liste der Umstellungen ließ sich nicht speichern: {0}")]
    Unwritable(String),
    #[error("Für dieses Projekt läuft schon eine Umstellung.")]
    Busy,
    #[error("Diese Umstellung gibt es nicht mehr.")]
    Gone,
    #[error("Diese Umstellung lässt sich nicht fortsetzen. Beginne sie neu.")]
    Final,
    #[error(
        "Die Arbeitskopie dieser Umstellung fehlt oder passt nicht mehr zum gespeicherten Stand. \
         Verwirf die Umstellung und beginne sie neu."
    )]
    CopyGone,
    #[error(transparent)]
    Copy(#[from] CopyError),
}

/// Warum eine Umstellung endete, die beim Start der App noch lief.
pub(crate) const CLOSED: &str = "DEVwerft wurde währenddessen beendet.";

/// Eine Umstellung, laufend oder beendet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upgrade {
    pub id: u64,
    pub project: PathBuf,
    pub jump: Jump,
    pub harness: HarnessKind,
    /// Was der Agent darf, auch nach dem Fortsetzen.
    #[serde(default = "careful")]
    pub autonomy: Autonomy,
    pub started: i64,
    #[serde(default)]
    pub finished: Option<i64>,
    /// Name der Arbeitskopie, solange es sie gibt.
    #[serde(default)]
    pub copy: Option<String>,
    #[serde(default)]
    pub path: Option<PathBuf>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub base: Option<String>,
    /// Der Branch ist übertragen, mit oder ohne Pull Request.
    #[serde(default)]
    pub published: bool,
    #[serde(default)]
    pub pr_url: Option<String>,
    #[serde(default)]
    pub state: State,
}

fn careful() -> Autonomy {
    Autonomy::Careful
}

impl Upgrade {
    pub fn running(&self) -> bool {
        self.state.ending.is_none()
    }

    /// Fertig, aber der Mensch hat noch nichts daraus gemacht.
    pub fn waits(&self) -> bool {
        !self.running() && !self.published && self.state.ending != Some(Ending::Cancelled)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    last: u64,
    #[serde(default)]
    upgrades: Vec<Upgrade>,
}

pub struct UpgradeStore {
    path: PathBuf,
    /// Hier liegen die Zwischenstände, unerreichbar für Agenten.
    kept: PathBuf,
}

impl UpgradeStore {
    pub fn new(path: impl Into<PathBuf>, kept: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            kept: kept.into(),
        }
    }

    /// Der Zwischenstand einer Umstellung.
    pub fn checkpoint(&self, id: u64) -> CheckpointFile<PathBuf> {
        CheckpointFile(self.kept.join(format!("{id}.json")))
    }

    fn load(&self) -> Result<Book, UpgradeError> {
        crate::damaged::read(&self.path).map_err(|e| UpgradeError::Unreadable(e.to_string()))
    }

    fn change<T>(
        &self,
        work: impl FnOnce(&mut Book) -> Result<T, UpgradeError>,
    ) -> Result<T, UpgradeError> {
        with_path_lock(&self.path, || {
            let mut book = self.load()?;
            let out = work(&mut book)?;
            let text = serde_json::to_string_pretty(&book)
                .map_err(|e| UpgradeError::Unwritable(e.to_string()))?;
            write_atomic(&self.path, text.as_bytes())
                .map_err(|e| UpgradeError::Unwritable(e.to_string()))?;
            Ok(out)
        })
    }

    /// Alle Umstellungen, neueste zuerst.
    pub fn all(&self) -> Result<Vec<Upgrade>, UpgradeError> {
        Ok(self.load()?.upgrades)
    }

    pub fn of(&self, project: &Path) -> Result<Vec<Upgrade>, UpgradeError> {
        let mut all = self.all()?;
        all.retain(|u| u.project == project);
        Ok(all)
    }

    pub fn get(&self, id: u64) -> Result<Upgrade, UpgradeError> {
        self.all()?
            .into_iter()
            .find(|u| u.id == id)
            .ok_or(UpgradeError::Gone)
    }

    /// Beginnt eine Umstellung. Je Projekt läuft nur eine.
    pub fn begin(
        &self,
        project: &Path,
        jump: &Jump,
        harness: HarnessKind,
        autonomy: Autonomy,
    ) -> Result<Upgrade, UpgradeError> {
        self.change(|book| {
            if book
                .upgrades
                .iter()
                .any(|u| u.project == project && u.running())
            {
                return Err(UpgradeError::Busy);
            }
            book.last += 1;
            let upgrade = Upgrade {
                id: book.last,
                project: project.to_path_buf(),
                jump: jump.clone(),
                harness,
                autonomy,
                started: chrono::Utc::now().timestamp(),
                finished: None,
                copy: None,
                path: None,
                branch: None,
                base: None,
                published: false,
                pr_url: None,
                state: State::default(),
            };
            book.upgrades.insert(0, upgrade.clone());
            Ok(upgrade)
        })
    }

    /// Nimmt eine unterbrochene Umstellung wieder auf.
    pub fn resume(&self, id: u64) -> Result<(Upgrade, Checkpoint), UpgradeError> {
        let kept = self.checkpoint(id).load();
        self.change(|book| {
            let at = (book.upgrades.iter().position(|u| u.id == id)).ok_or(UpgradeError::Gone)?;
            let project = &book.upgrades[at].project;
            if (book.upgrades.iter()).any(|u| u.project == *project && u.running()) {
                return Err(UpgradeError::Busy);
            }
            let upgrade = &mut book.upgrades[at];
            let kept = kept
                .filter(|_| upgrade.state.resumable)
                .ok_or(UpgradeError::Final)?;
            upgrade.state.ending = None;
            upgrade.state.resumable = false;
            upgrade.finished = None;
            Ok((upgrade.clone(), kept))
        })
    }

    pub fn update(&self, id: u64, edit: impl FnOnce(&mut Upgrade)) -> Result<(), UpgradeError> {
        self.change(|book| {
            let upgrade = book
                .upgrades
                .iter_mut()
                .find(|u| u.id == id)
                .ok_or(UpgradeError::Gone)?;
            edit(upgrade);
            if !upgrade.running() && upgrade.finished.is_none() {
                upgrade.finished = Some(chrono::Utc::now().timestamp());
            }
            if !upgrade.running() && !upgrade.state.resumable {
                self.checkpoint(id).clear();
            }
            Ok(())
        })
    }

    pub fn remove(&self, id: u64) -> Result<(), UpgradeError> {
        self.change(|book| {
            book.upgrades.retain(|u| u.id != id);
            self.checkpoint(id).clear();
            Ok(())
        })
    }

    /// Beim Start der App läuft noch nichts. Was als laufend gespeichert ist,
    /// hat ihr Ende unterbrochen. Liefert, was davon betroffen ist.
    pub fn interrupted(&self) -> Result<Vec<Upgrade>, UpgradeError> {
        if !self.all()?.iter().any(Upgrade::running) {
            return Ok(Vec::new());
        }
        self.change(|book| {
            let mut broken = Vec::new();
            for upgrade in book.upgrades.iter_mut().filter(|u| u.running()) {
                upgrade.state.stage = None;
                upgrade.state.ending = Some(Ending::Stopped {
                    reason: CLOSED.into(),
                    detail: String::new(),
                });
                upgrade.state.resumable = self.checkpoint(upgrade.id).load().is_some();
                upgrade.finished = Some(chrono::Utc::now().timestamp());
                broken.push(upgrade.clone());
            }
            Ok(broken)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::{Ecosystem, Project};

    fn jump() -> Jump {
        Jump {
            project: Project {
                ecosystem: Ecosystem::Npm,
                dir: String::new(),
            },
            name: "zod".into(),
            current: "3.0.0".into(),
            target: "4.0.0".into(),
        }
    }

    #[test]
    fn ergebnis_uebersteht_einen_neustart() {
        let dir = tempfile::tempdir().unwrap();
        let store = UpgradeStore::new(dir.path().join("umstellungen.json"), dir.path().join("u"));
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        assert!(store.interrupted().unwrap().is_empty());
        let first = store
            .begin(a, &jump(), HarnessKind::Claude, Autonomy::Careful)
            .unwrap();
        assert!(matches!(
            store.begin(a, &jump(), HarnessKind::Claude, Autonomy::Careful),
            Err(UpgradeError::Busy)
        ));
        let other = store
            .begin(b, &jump(), HarnessKind::Claude, Autonomy::Careful)
            .unwrap();
        assert_ne!(first.id, other.id);
        store
            .update(other.id, |u| u.state.ending = Some(Ending::Done))
            .unwrap();

        let broken = store.interrupted().unwrap();
        assert_eq!(broken.len(), 1);
        let first = store.get(first.id).unwrap();
        assert!(matches!(first.state.ending, Some(Ending::Stopped { .. })));
        assert!(first.waits() && first.finished.is_some());
        assert_eq!(
            store.get(other.id).unwrap().state.ending,
            Some(Ending::Done)
        );

        assert_eq!(store.of(a).unwrap().len(), 1);
        store.remove(first.id).unwrap();
        assert!(store.of(a).unwrap().is_empty());
        assert!(matches!(store.get(first.id), Err(UpgradeError::Gone)));
        // Nummern wiederholen sich nicht.
        assert_eq!(
            store
                .begin(a, &jump(), HarnessKind::Claude, Autonomy::Careful)
                .unwrap()
                .id,
            3
        );
    }

    #[test]
    fn kaputte_liste_liegt_beiseite_bevor_neues_dazukommt() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("umstellungen.json");
        std::fs::write(&file, "{kaputt").unwrap();
        let store = UpgradeStore::new(&file, dir.path().join("u"));
        store
            .begin(
                Path::new("/a"),
                &jump(),
                HarnessKind::Claude,
                Autonomy::Careful,
            )
            .unwrap();
        let kept = crate::damaged::list(&[dir.path().into()]);
        assert_eq!(std::fs::read_to_string(&kept[0].copy).unwrap(), "{kaputt");
    }
}
