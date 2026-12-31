//! Einstellungen und Zustand von Sicherung und Spiegeln, eine JSON-Datei im
//! Konfigordner der App. Tokens stehen hier nie.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::BackupError;
use crate::storage::{with_path_lock, write_atomic};

/// Nach einem Fehler frühestens so viel später von selbst erneut versuchen.
const RETRY: i64 = 3600;
/// Mindestabstand zwischen zwei Abgleichen eines Spiegels.
const MIRROR_PAUSE: i64 = 600;
/// Abstand zwischen zwei Proben des Rückwegs.
const REHEARSE: i64 = 30 * 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Interval {
    Hourly,
    #[default]
    Daily,
}

impl Interval {
    fn seconds(self) -> i64 {
        match self {
            Self::Hourly => 3600,
            Self::Daily => 86_400,
        }
    }
}

/// Eine Kopie bei einem weiteren Git-Dienst.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mirror {
    pub id: String,
    pub account_id: String,
    /// Name beim Dienst, z. B. `ada/app`.
    pub repo: String,
    pub url: String,
    pub enabled: bool,
    pub last_try: i64,
    pub last_ok: Option<i64>,
    pub error: Option<String>,
    /// Branches und Tags, die im Ziel von anderer Seite geändert wurden.
    pub conflicts: Vec<String>,
    /// Was DEVwerft zuletzt übertragen hat.
    pub pushed: BTreeMap<String, String>,
}

impl Mirror {
    /// Fällig, wenn es Neues gibt und die Pause seit dem letzten Versuch um ist.
    pub fn is_due(&self, local: &BTreeMap<String, String>, now: i64) -> bool {
        let pause = if self.error.is_some() || !self.conflicts.is_empty() {
            RETRY
        } else {
            MIRROR_PAUSE
        };
        self.enabled
            && since(self.last_try, now) >= pause
            && local.iter().any(|(n, id)| self.pushed.get(n) != Some(id))
    }
}

/// Ergebnis der letzten Probe des Rückwegs (ADR-0132).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rehearsal {
    pub last_try: i64,
    pub last_ok: Option<i64>,
    pub error: Option<String>,
    /// Wann zuletzt eine beschädigte Sicherung ersetzt wurde.
    pub replaced: Option<i64>,
}

/// Eine geschützte Sicherung. Der Schlüssel selbst liegt im Schlüsselbund.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Protection {
    /// Kennung des Schlüssels.
    pub id: String,
    /// Der mit dem Passwort verschlossene Schlüssel (Base64), damit er auch in
    /// einen neu gewählten Ordner kommt.
    pub locked: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectBackup {
    /// Der Nutzer will dieses Projekt nicht sichern.
    pub excluded: bool,
    pub last_try: i64,
    /// Letzter Lauf ohne Fehler, auch wenn es nichts Neues gab.
    pub last_ok: Option<i64>,
    pub error: Option<String>,
    pub mirrors: Vec<Mirror>,
    pub rehearsal: Rehearsal,
}

impl ProjectBackup {
    pub fn is_due(&self, interval: Interval, now: i64) -> bool {
        let pause = if self.error.is_some() {
            RETRY
        } else {
            interval.seconds()
        };
        !self.excluded && since(self.last_try, now) >= pause
    }

    /// Eine neue Sicherung wird gleich zurückgespielt, danach einmal im Monat.
    pub fn rehearsal_due(&self, now: i64) -> bool {
        let pause = if self.rehearsal.error.is_some() {
            86_400
        } else {
            REHEARSE
        };
        !self.excluded
            && self.error.is_none()
            && self.last_ok.is_some()
            && since(self.rehearsal.last_try, now) >= pause
    }
}

/// Vergangene Zeit. Eine Uhr, die zurückgestellt wurde, hält nichts auf.
fn since(then: i64, now: i64) -> i64 {
    if then > now { i64::MAX } else { now - then }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupState {
    pub enabled: bool,
    pub interval: Interval,
    /// Selbst gewählter Sicherungsordner, sonst der Datenordner der App.
    pub folder: Option<PathBuf>,
    /// Neue Sicherungen werden damit verschlüsselt.
    pub protection: Option<Protection>,
    /// Der Vorschlag, woanders zu sichern, ist beantwortet. Er kommt nur einmal.
    pub offer_answered: bool,
    /// Schlüssel ist der Projektordner.
    pub projects: BTreeMap<String, ProjectBackup>,
}

impl Default for BackupState {
    fn default() -> Self {
        Self {
            enabled: true,
            interval: Interval::default(),
            folder: None,
            protection: None,
            offer_answered: false,
            projects: BTreeMap::new(),
        }
    }
}

pub struct BackupStore {
    file: PathBuf,
}

impl BackupStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    pub fn load(&self) -> Result<BackupState, BackupError> {
        Ok(crate::damaged::read(&self.file)?)
    }

    pub fn update<T>(&self, change: impl FnOnce(&mut BackupState) -> T) -> Result<T, BackupError> {
        with_path_lock(&self.file, || {
            let mut state = self.load()?;
            let out = change(&mut state);
            let text =
                serde_json::to_string_pretty(&state).map_err(|e| BackupError::Io(e.to_string()))?;
            write_atomic(&self.file, text.as_bytes())?;
            Ok(out)
        })
    }

    /// Hält das Ergebnis einer Sicherung fest. `true`, wenn sie gerade erst
    /// zu scheitern begonnen hat, damit nur einmal benachrichtigt wird.
    pub fn record_backup(
        &self,
        project: &str,
        now: i64,
        error: Option<String>,
    ) -> Result<bool, BackupError> {
        self.update(|state| {
            let entry = state.projects.entry(project.to_string()).or_default();
            let news = error.is_some() && entry.error.is_none();
            entry.last_try = now;
            if error.is_none() {
                entry.last_ok = Some(now);
            }
            entry.error = error;
            news
        })
    }

    /// Hält das Ergebnis einer Probe fest, Rückgabe wie bei `record_backup`.
    /// `replaced`: Die Sicherung war beschädigt und wurde neu begonnen.
    pub fn record_rehearsal(
        &self,
        project: &str,
        now: i64,
        error: Option<String>,
        replaced: bool,
    ) -> Result<bool, BackupError> {
        self.update(|state| {
            let entry = state.projects.entry(project.to_string()).or_default();
            let last = &mut entry.rehearsal;
            let news = replaced || (error.is_some() && last.error.is_none());
            last.last_try = now;
            if error.is_none() {
                last.last_ok = Some(now);
            }
            if replaced {
                last.replaced = Some(now);
            }
            last.error = error;
            news
        })
    }

    /// Hält das Ergebnis eines Spiegels fest, Rückgabe wie bei `record_backup`.
    /// Ein inzwischen entfernter Spiegel bleibt entfernt.
    pub fn record_mirror(
        &self,
        project: &str,
        id: &str,
        now: i64,
        result: Result<super::MirrorOutcome, String>,
    ) -> Result<bool, BackupError> {
        self.update(|state| {
            let Some(mirror) = state
                .projects
                .get_mut(project)
                .and_then(|p| p.mirrors.iter_mut().find(|m| m.id == id))
            else {
                return false;
            };
            let was_fine = mirror.error.is_none() && mirror.conflicts.is_empty();
            mirror.last_try = now;
            match result {
                Ok(outcome) => {
                    mirror.error = None;
                    mirror.conflicts = outcome.conflicts;
                    mirror.pushed = outcome.pushed;
                    mirror.last_ok = Some(now);
                }
                Err(error) => mirror.error = Some(error),
            }
            was_fine && (mirror.error.is_some() || !mirror.conflicts.is_empty())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::MirrorOutcome;
    use super::*;

    fn store() -> (tempfile::TempDir, BackupStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = BackupStore::new(&dir.path().join("backup.json"));
        (dir, store)
    }

    #[test]
    fn sichert_von_anfang_an_und_spiegelt_nichts() {
        let (_dir, store) = store();
        let state = store.load().unwrap();
        assert!(state.enabled);
        assert!(state.projects.is_empty());
        assert!(ProjectBackup::default().is_due(Interval::Daily, 1_000_000));
        assert!(!Mirror::default().is_due(&[("a".into(), "1".into())].into(), 1_000_000));
    }

    #[test]
    fn faelligkeit_nach_abstand_fehler_und_ausschluss() {
        let mut p = ProjectBackup {
            last_try: 100_000,
            ..Default::default()
        };
        assert!(!p.is_due(Interval::Daily, 100_000 + 86_399));
        assert!(p.is_due(Interval::Daily, 100_000 + 86_400));
        assert!(p.is_due(Interval::Hourly, 100_000 + 3_600));
        assert!(p.is_due(Interval::Daily, 50), "Uhr zurückgestellt");
        p.error = Some("voll".into());
        assert!(p.is_due(Interval::Daily, 100_000 + 3_600));
        p.excluded = true;
        assert!(!p.is_due(Interval::Daily, 900_000));
    }

    #[test]
    fn probe_nach_der_ersten_sicherung_und_dann_monatlich() {
        let (_dir, store) = store();
        let project = || store.load().unwrap().projects["/p"].clone();
        let day = 86_400;
        store.record_backup("/p", 100 * day, None).unwrap();
        assert!(project().rehearsal_due(100 * day));
        assert!(
            !store
                .record_rehearsal("/p", 100 * day, None, false)
                .unwrap()
        );
        assert!(!project().rehearsal_due(129 * day));
        assert!(project().rehearsal_due(130 * day));

        let bad = || Some("beschädigt".to_string());
        assert!(
            store
                .record_rehearsal("/p", 130 * day, bad(), false)
                .unwrap()
        );
        assert!(
            !store
                .record_rehearsal("/p", 131 * day, bad(), false)
                .unwrap()
        );
        assert!(project().rehearsal_due(132 * day));
        assert_eq!(project().rehearsal.last_ok, Some(100 * day));
        assert!(store.record_rehearsal("/p", 132 * day, None, true).unwrap());
        assert_eq!(project().rehearsal.replaced, Some(132 * day));
        assert!(!ProjectBackup::default().rehearsal_due(900 * day));
    }

    #[test]
    fn spiegel_nur_bei_neuem_und_mit_pause() {
        let local: BTreeMap<String, String> = [("refs/heads/main".into(), "2".into())].into();
        let mut m = Mirror {
            enabled: true,
            last_try: 10_000,
            ..Default::default()
        };
        assert!(!m.is_due(&local, 10_500));
        assert!(m.is_due(&local, 10_600));
        m.conflicts = vec!["main".into()];
        assert!(!m.is_due(&local, 10_600));
        assert!(m.is_due(&local, 13_600));
        m.pushed = local.clone();
        assert!(!m.is_due(&local, 99_000));
    }

    #[test]
    fn meldet_einen_fehler_nur_einmal() {
        let (_dir, store) = store();
        assert!(store.record_backup("/p", 1, Some("voll".into())).unwrap());
        assert!(!store.record_backup("/p", 2, Some("voll".into())).unwrap());
        assert!(!store.record_backup("/p", 3, None).unwrap());
        let p = &store.load().unwrap().projects["/p"];
        assert_eq!((p.last_ok, p.error.as_ref()), (Some(3), None));

        store
            .update(|s| {
                s.projects.get_mut("/p").unwrap().mirrors.push(Mirror {
                    id: "m".into(),
                    ..Default::default()
                })
            })
            .unwrap();
        let conflict = MirrorOutcome {
            conflicts: vec!["main".into()],
            ..Default::default()
        };
        assert!(store.record_mirror("/p", "m", 4, Ok(conflict)).unwrap());
        assert!(
            !store
                .record_mirror("/p", "m", 5, Err("aus".into()))
                .unwrap()
        );
        assert!(
            !store
                .record_mirror("/p", "weg", 5, Err("aus".into()))
                .unwrap()
        );
    }

    #[test]
    fn beschaedigte_datei_liegt_beiseite_bevor_neues_dazukommt() {
        let (dir, store) = store();
        let file = dir.path().join("backup.json");
        std::fs::write(&file, "{kaputt").unwrap();
        store.update(|state| state.enabled = false).unwrap();
        assert!(!store.load().unwrap().enabled);
        let kept = crate::damaged::list(&[dir.path().into()]);
        assert_eq!(std::fs::read_to_string(&kept[0].copy).unwrap(), "{kaputt");
    }
}
