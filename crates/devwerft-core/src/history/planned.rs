//! Arbeit, die auf Wunsch des Menschen von selbst weitergeht, sobald eine
//! Nutzungsgrenze vorbei ist (ADR-0079). Ein Wunsch gilt genau einmal: Kommt die
//! nächste Grenze, entscheidet wieder der Mensch.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::HistoryError;
use crate::harness::{Autonomy, HarnessKind};
use crate::storage::{with_path_lock, write_atomic};

/// War die App zur vereinbarten Zeit aus, geht es höchstens so viel später noch
/// von selbst weiter. Nach Tagen soll kein Agent überraschend loslegen.
const LATE: i64 = 12 * 60 * 60;
/// Weiter voraus lässt sich nichts vormerken.
const AHEAD: i64 = 32 * 24 * 60 * 60;
/// Der Anbieter rundet, und Uhren gehen verschieden.
const MARGIN: i64 = 60;
/// So lange warten, wenn der Agent das Ende seiner Grenze nicht nennt.
const UNKNOWN: i64 = 60 * 60;

/// Wann es nach einer Nutzungsgrenze bis `until` weitergehen kann. `None`, wenn
/// das zu weit weg ist.
pub fn restart_at(until: Option<i64>, now: i64) -> Option<i64> {
    let at = until.map_or(now + UNKNOWN, |until| until.max(now) + MARGIN);
    (at <= now + AHEAD).then_some(at)
}

/// War die App zu lange aus, um das noch von selbst zu starten?
pub(crate) fn too_late(at: i64, now: i64) -> bool {
    now - at > LATE
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Work {
    Session,
    /// Agent in einer eigenen Arbeitskopie (ADR-0019).
    Parallel,
    Flow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Planned {
    pub work: Work,
    /// Verlaufs-ID.
    pub id: String,
    pub workdir: PathBuf,
    pub harness: HarnessKind,
    /// Unix-Sekunden.
    pub at: i64,
    pub autonomy: Autonomy,
    pub ask: bool,
    pub hooks: bool,
    /// Was der Agent zum Weitermachen gesagt bekommt.
    pub text: String,
}

/// Was jetzt dran ist und was zu lange liegen blieb.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Due {
    pub ready: Vec<Planned>,
    pub missed: Vec<Planned>,
}

pub struct PlannedStore {
    file: PathBuf,
}

impl PlannedStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    fn load(&self) -> Result<Vec<Planned>, HistoryError> {
        crate::damaged::read(&self.file).map_err(|e| HistoryError::Storage(e.to_string()))
    }

    fn change<T>(&self, work: impl FnOnce(&mut Vec<Planned>) -> T) -> Result<T, HistoryError> {
        with_path_lock(&self.file, || {
            let before = self.load()?;
            let mut list = before.clone();
            let done = work(&mut list);
            if list != before {
                let text = serde_json::to_string_pretty(&list)
                    .map_err(|e| HistoryError::Storage(e.to_string()))?;
                write_atomic(&self.file, text.as_bytes())
                    .map_err(|e| HistoryError::Storage(e.to_string()))?;
            }
            Ok(done)
        })
    }

    /// Merkt vor, wann es weitergeht. Eine frühere Vormerkung derselben Arbeit
    /// gilt dann nicht mehr. Ob der Agent dann ohne den Menschen arbeiten darf,
    /// klärt [`crate::logins::route`] vorher und beim Start noch einmal.
    pub fn set(&self, planned: Planned, now: i64) -> Result<(), HistoryError> {
        if planned.at > now + AHEAD {
            return Err(HistoryError::TooFar);
        }
        self.change(|list| {
            list.retain(|p| p.id != planned.id);
            list.push(planned);
        })
    }

    /// `true`, wenn es eine Vormerkung gab.
    pub fn cancel(&self, id: &str) -> Result<bool, HistoryError> {
        self.change(|list| {
            let before = list.len();
            list.retain(|p| p.id != id);
            list.len() < before
        })
    }

    /// Alle Vormerkungen, die nächste zuerst.
    pub fn list(&self) -> Result<Vec<Planned>, HistoryError> {
        let mut list = self.load()?;
        list.sort_by_key(|p| p.at);
        Ok(list)
    }

    /// Nimmt heraus, was fällig ist. Wer es bekommt, muss es auch starten.
    pub fn take_due(&self, now: i64) -> Result<Due, HistoryError> {
        self.change(|list| {
            let (due, later) = std::mem::take(list).into_iter().partition(|p| p.at <= now);
            *list = later;
            let due: Vec<Planned> = due;
            let (ready, missed) = due.into_iter().partition(|p| !too_late(p.at, now));
            Due { ready, missed }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(id: &str, at: i64) -> Planned {
        Planned {
            work: Work::Session,
            id: id.into(),
            workdir: "/projekt".into(),
            harness: HarnessKind::Claude,
            at,
            autonomy: Autonomy::Careful,
            ask: false,
            hooks: false,
            text: "Mach weiter.".into(),
        }
    }

    fn store() -> (tempfile::TempDir, PlannedStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = PlannedStore::new(&dir.path().join("fortsetzen.json"));
        (dir, store)
    }

    #[test]
    fn faelliges_kommt_genau_einmal() {
        let (_dir, store) = store();
        assert_eq!(store.take_due(100).unwrap(), Due::default());
        store.set(planned("spaeter", 500), 0).unwrap();
        store.set(planned("bald", 50), 0).unwrap();
        // Eine neue Zeit ersetzt die alte.
        store.set(planned("bald", 80), 0).unwrap();
        let ids: Vec<_> = store.list().unwrap().into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["bald", "spaeter"]);

        assert_eq!(store.take_due(79).unwrap(), Due::default());
        assert_eq!(store.take_due(80).unwrap().ready, [planned("bald", 80)]);
        assert_eq!(store.take_due(80).unwrap(), Due::default());
    }

    #[test]
    fn nach_langer_pause_startet_nichts_mehr_von_selbst() {
        let (_dir, store) = store();
        store.set(planned("alt", 0), 0).unwrap();
        let due = store.take_due(LATE + 1).unwrap();
        assert!(due.ready.is_empty());
        assert_eq!(due.missed, [planned("alt", 0)]);
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn abgesagtes_startet_nicht() {
        let (_dir, store) = store();
        store.set(planned("a", 10), 0).unwrap();
        assert!(store.cancel("a").unwrap());
        assert!(!store.cancel("a").unwrap());
        assert_eq!(store.take_due(10).unwrap(), Due::default());
    }

    #[test]
    fn weiter_geht_es_kurz_nach_dem_ende_der_grenze() {
        assert_eq!(restart_at(Some(500), 100), Some(560));
        assert_eq!(restart_at(None, 100), Some(3700));
        // Ein Ende, das schon vorbei ist, heißt nicht „sofort noch einmal“.
        assert_eq!(restart_at(Some(50), 100), Some(160));
        assert_eq!(restart_at(Some(AHEAD + 200), 100), None);
    }

    #[test]
    fn nichts_liegt_monate_voraus() {
        let (_dir, store) = store();
        assert!(store.set(planned("fern", AHEAD + 1), 0).is_err());
    }
}
