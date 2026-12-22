//! Ablage der Sicherheitswache: `security-watch.json` im Konfigordner der App.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{CheckRecord, FeedState, WatchSettings};

/// So viele Prüfungen bleiben je Projekt im Verlauf.
pub const HISTORY: usize = 10;

#[derive(Debug, Error)]
pub enum WatchStoreError {
    #[error("Datei der Sicherheitswache: {0}")]
    Io(String),
    #[error("Datei der Sicherheitswache ist beschädigt: {0}")]
    Format(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchState {
    pub settings: WatchSettings,
    pub feed: FeedState,
    /// Prüfungen je Projektpfad, neueste zuerst.
    pub projects: BTreeMap<String, Vec<CheckRecord>>,
}

impl WatchState {
    pub fn last(&self, project: &str) -> Option<&CheckRecord> {
        self.projects.get(project).and_then(|h| h.first())
    }
}

pub struct WatchStore {
    path: PathBuf,
}

impl WatchStore {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
        }
    }

    pub fn load(&self) -> Result<WatchState, WatchStoreError> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => {
                serde_json::from_str(&text).map_err(|e| WatchStoreError::Format(e.to_string()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(WatchState::default()),
            Err(e) => Err(WatchStoreError::Io(e.to_string())),
        }
    }

    /// Schreibt atomar über eine eindeutige Zwischendatei.
    pub fn save(&self, state: &WatchState) -> Result<(), WatchStoreError> {
        let text = serde_json::to_string_pretty(state)
            .map_err(|e| WatchStoreError::Format(e.to_string()))?;
        crate::storage::write_atomic(&self.path, text.as_bytes())
            .map_err(|e| WatchStoreError::Io(e.to_string()))
    }

    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut WatchState) -> T,
    ) -> Result<T, WatchStoreError> {
        crate::storage::with_path_lock(&self.path, || {
            let mut state = self.load()?;
            let out = change(&mut state);
            self.save(&state)?;
            Ok(out)
        })
    }

    /// Legt eine Prüfung ab und liefert die vorige.
    pub fn record(
        &self,
        project: &str,
        record: CheckRecord,
    ) -> Result<Option<CheckRecord>, WatchStoreError> {
        self.update(|state| {
            let history = state.projects.entry(project.to_string()).or_default();
            let previous = history.first().cloned();
            history.insert(0, record);
            history.truncate(HISTORY);
            previous
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speichern_laden_und_verlauf_begrenzen() {
        let dir = tempfile::tempdir().unwrap();
        let store = WatchStore::new(&dir.path().join("sub/security-watch.json"));
        assert_eq!(store.load().unwrap(), WatchState::default());
        store.update(|s| s.settings.enabled = true).unwrap();
        assert_eq!(store.record("/p", CheckRecord::default()).unwrap(), None);
        for i in 1..=12 {
            let prev = store
                .record(
                    "/p",
                    CheckRecord {
                        started: i,
                        ..CheckRecord::default()
                    },
                )
                .unwrap()
                .unwrap();
            assert_eq!(prev.started, i - 1);
        }
        let state = store.load().unwrap();
        assert!(state.settings.enabled);
        assert_eq!(state.projects["/p"].len(), HISTORY);
        assert_eq!(state.last("/p").unwrap().started, 12);
    }

    #[test]
    fn beschaedigte_datei_wird_gemeldet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("security-watch.json");
        std::fs::write(&path, "{kaputt").unwrap();
        assert!(matches!(
            WatchStore::new(&path).load(),
            Err(WatchStoreError::Format(_))
        ));
    }

    #[test]
    fn parallele_aufzeichnungen_verlieren_keine_eintraege() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("security-watch.json");
        std::thread::scope(|s| {
            for i in 0..8 {
                let p = path.clone();
                s.spawn(move || {
                    let store = WatchStore::new(&p);
                    store
                        .record(
                            &format!("/p-{i}"),
                            CheckRecord {
                                started: i as i64,
                                ..CheckRecord::default()
                            },
                        )
                        .unwrap();
                });
            }
        });
        let state = WatchStore::new(&path).load().unwrap();
        assert_eq!(state.projects.len(), 8);
    }
}
