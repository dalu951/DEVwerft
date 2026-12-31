//! Ablage der Autopilot-Einstellungen und des Verlaufs in einer JSON-Datei im
//! Konfigordner der App. Schlüssel ist der Projektordner.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::findings::RunReport;
use super::mend::Shelved;
use super::merge::{Merged, Outcome, OwnProposal};
use super::schedule::Settings;
use super::version::Versions;

/// So viele Läufe bleiben je Projekt im Verlauf.
pub(crate) const HISTORY: usize = 10;
/// So viele eigene Zusammenführungen bleiben je Projekt stehen.
const MERGED: usize = 50;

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
    /// Der letzte eigene Vorschlag, solange er offen ist.
    pub pending: Option<OwnProposal>,
    /// Selbst Zusammengeführtes, Neuestes zuerst.
    pub merged: Vec<Merged>,
    /// Pakete, an denen die CI scheiterte, Neuestes zuerst.
    pub shelved: Vec<Shelved>,
    /// Vorbereitete Versionen (ADR-0160).
    pub versions: Versions,
}

impl ProjectAutopilot {
    /// Gibt es zwischen zwei Läufen etwas nachzusehen? Was schon
    /// zusammengeführt ist, wird auch nach dem Ausschalten noch beobachtet.
    pub fn needs_look(&self) -> bool {
        self.watching().is_some()
            || self.to_tend().is_some()
            || (self.settings.mends() && self.pending.is_some())
    }

    /// Der offene Vorschlag, sofern er den Autopiloten noch angeht. Eine schon
    /// gestellte Anfrage verfolgt er auch nach dem Ausschalten.
    pub(super) fn to_tend(&self) -> Option<&OwnProposal> {
        self.pending
            .as_ref()
            .filter(|p| self.settings.merges() || p.asked.is_some())
    }

    pub fn watching(&self) -> Option<&Merged> {
        self.merged.iter().find(|m| m.outcome == Outcome::Watching)
    }

    pub(super) fn landed(&mut self, merged: Merged) {
        self.pending = None;
        self.merged.insert(0, merged);
        self.merged.truncate(MERGED);
    }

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
        crate::damaged::read(&self.path).map_err(|e| StoreError::Io(e.to_string()))
    }

    /// Schreibt atomar über eine eindeutige Nachbardatei.
    pub fn save(&self, state: &AutopilotState) -> Result<(), StoreError> {
        let text =
            serde_json::to_string_pretty(state).map_err(|e| StoreError::Format(e.to_string()))?;
        crate::storage::write_atomic(&self.path, text.as_bytes())
            .map_err(|e| StoreError::Io(e.to_string()))
    }

    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut AutopilotState) -> T,
    ) -> Result<T, StoreError> {
        crate::storage::with_path_lock(&self.path, || {
            let mut state = self.load()?;
            let out = change(&mut state);
            self.save(&state)?;
            Ok(out)
        })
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

    /// Merkt sich einen eben angelegten Vorschlag samt Stand. Nur solche führt
    /// der Autopilot später zusammen.
    pub fn proposed(&self, project: &str, own: OwnProposal) -> Result<(), StoreError> {
        self.update(|state| {
            let entry = state.projects.entry(project.to_string()).or_default();
            // Eine neuere Version bekommt eine neue Chance.
            entry
                .shelved
                .retain(|s| !own.made.steps.iter().any(|step| step.key() == s.step.key()));
            entry.pending = Some(own);
        })
    }

    /// Gibt ein zurückgelegtes Paket wieder frei.
    pub fn unshelve(&self, project: &str, ecosystem: &str, name: &str) -> Result<(), StoreError> {
        self.update(|state| {
            if let Some(entry) = state.projects.get_mut(project) {
                entry.shelved.retain(|s| s.step.key() != (ecosystem, name));
            }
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
    fn beschaedigte_datei_sperrt_den_autopiloten_nicht() {
        let (_d, s) = store();
        std::fs::create_dir_all(s.path.parent().unwrap()).unwrap();
        std::fs::write(&s.path, "{kaputt").unwrap();
        assert_eq!(s.load().unwrap(), AutopilotState::default());
        assert_eq!(
            crate::damaged::list(&[s.path.parent().unwrap().into()]).len(),
            1
        );
    }
}
