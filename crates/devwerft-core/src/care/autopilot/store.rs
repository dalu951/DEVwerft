//! Ablage der Autopilot-Einstellungen und des Verlaufs in einer JSON-Datei im
//! Konfigordner der App. Schlüssel ist der Projektordner.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::findings::RunReport;
use super::schedule::Settings;

/// So viele Läufe bleiben je Projekt im Verlauf.
const HISTORY: usize = 10;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("Autopilot-Datei: {0}")]
    Io(String),
    #[error("Autopilot-Datei ist beschädigt: {0}")]
    Format(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProjectAutopilot {
    pub settings: Settings,
    /// Zeitpunkt des Einschaltens; Termine davor werden nicht nachgeholt.
    pub since: i64,
    /// Neuester Lauf zuerst.
    pub history: Vec<RunReport>,
}

impl ProjectAutopilot {
    /// Bezugspunkt für den Zeitplan: letzter Lauf, sonst das Einschalten.
    pub fn last_mark(&self) -> i64 {
        self.history
            .first()
            .map(|r| r.started)
            .unwrap_or(self.since)
            .max(self.since)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutopilotState {
    pub projects: BTreeMap<String, ProjectAutopilot>,
    /// Alle Läufe angehalten, z. B. aus dem Tray-Menü.
    pub paused: bool,
    /// Beim Schließen des Fensters im Tray weiterlaufen.
    pub background: bool,
}

impl Default for AutopilotState {
    fn default() -> Self {
        Self {
            projects: BTreeMap::new(),
            paused: false,
            background: true,
        }
    }
}

impl AutopilotState {
    /// Gibt es ein Projekt mit eingeschaltetem Autopiloten?
    pub fn any_enabled(&self) -> bool {
        self.projects.values().any(|p| p.settings.enabled)
    }
}

pub struct AutopilotStore {
    path: PathBuf,
}

impl AutopilotStore {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
        }
    }

    pub fn load(&self) -> Result<AutopilotState, StoreError> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| StoreError::Format(e.to_string())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AutopilotState::default()),
            Err(e) => Err(StoreError::Io(e.to_string())),
        }
    }

    /// Schreibt erst in eine Nachbardatei und benennt sie dann um, damit ein
    /// Absturz mitten im Schreiben nichts zerstört.
    pub fn save(&self, state: &AutopilotState) -> Result<(), StoreError> {
        let io = |e: std::io::Error| StoreError::Io(e.to_string());
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let text =
            serde_json::to_string_pretty(state).map_err(|e| StoreError::Format(e.to_string()))?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, text).map_err(io)?;
        std::fs::rename(&tmp, &self.path).map_err(io)
    }

    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut AutopilotState) -> T,
    ) -> Result<T, StoreError> {
        let mut state = self.load()?;
        let out = change(&mut state);
        self.save(&state)?;
        Ok(out)
    }

    /// Übernimmt neue Einstellungen. Beim Einschalten beginnt der Zeitplan jetzt.
    pub fn set_settings(
        &self,
        project: &str,
        settings: Settings,
        now: i64,
    ) -> Result<ProjectAutopilot, StoreError> {
        self.update(|state| {
            let entry = state.projects.entry(project.to_string()).or_default();
            if settings.enabled && !entry.settings.enabled {
                entry.since = now;
            }
            entry.settings = settings;
            entry.clone()
        })
    }

    /// Hängt einen Lauf vorne an den Verlauf an und gibt den vorigen zurück.
    pub fn record(
        &self,
        project: &str,
        report: RunReport,
    ) -> Result<Option<RunReport>, StoreError> {
        self.update(|state| {
            let entry = state.projects.entry(project.to_string()).or_default();
            let previous = entry.history.first().cloned();
            entry.history.insert(0, report);
            entry.history.truncate(HISTORY);
            previous
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, AutopilotStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = AutopilotStore::new(&dir.path().join("sub/autopilot.json"));
        (dir, store)
    }

    #[test]
    fn leer_ohne_datei() {
        let (_d, s) = store();
        let state = s.load().unwrap();
        assert!(state.projects.is_empty());
        assert!(state.background);
        assert!(!state.any_enabled());
    }

    #[test]
    fn einschalten_setzt_den_startpunkt_einmal() {
        let (_d, s) = store();
        let on = Settings {
            enabled: true,
            ..Settings::default()
        };
        assert_eq!(s.set_settings("/p", on.clone(), 100).unwrap().since, 100);
        // Andere Uhrzeit, weiter eingeschaltet: Startpunkt bleibt.
        let later = Settings { hour: 7, ..on };
        let entry = s.set_settings("/p", later, 200).unwrap();
        assert_eq!(entry.since, 100);
        assert_eq!(entry.settings.hour, 7);
        assert!(s.load().unwrap().any_enabled());
    }

    #[test]
    fn verlauf_ist_begrenzt_und_liefert_den_vorigen_lauf() {
        let (_d, s) = store();
        assert_eq!(s.record("/p", RunReport::default()).unwrap(), None);
        for i in 1..=12 {
            let prev = s
                .record(
                    "/p",
                    RunReport {
                        started: i,
                        ..RunReport::default()
                    },
                )
                .unwrap()
                .unwrap();
            assert_eq!(prev.started, i - 1);
        }
        let entry = &s.load().unwrap().projects["/p"];
        assert_eq!(entry.history.len(), HISTORY);
        assert_eq!(entry.history[0].started, 12);
        assert_eq!(entry.last_mark(), 12);
    }

    #[test]
    fn beschaedigte_datei_wird_gemeldet() {
        let (_d, s) = store();
        std::fs::create_dir_all(s.path.parent().unwrap()).unwrap();
        std::fs::write(&s.path, "{kaputt").unwrap();
        assert!(matches!(s.load(), Err(StoreError::Format(_))));
    }
}
