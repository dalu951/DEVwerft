//! Ablage des Verlaufs: eine JSON-Datei je Sitzung in einem Ordner.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::record::{SessionRecord, SessionStatus, SessionSummary};

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("Ungültige Sitzungs-ID.")]
    InvalidId,
    #[error("Diese Sitzung gibt es nicht mehr.")]
    NotFound,
    #[error("Dieser Eintrag steht schon im Verlauf.")]
    Exists,
    #[error("{0} darf nur weiterarbeiten, wenn du dabei bist. Setze die Arbeit von Hand fort.")]
    Attended(&'static str),
    #[error("So weit im Voraus lässt sich nichts vormerken.")]
    TooFar,
    #[error("Der Verlauf konnte nicht gespeichert werden: {0}")]
    Storage(String),
}

/// IDs kommen aus der Oberfläche und werden zu Dateinamen: nur Buchstaben,
/// Ziffern und Bindestriche.
pub fn is_valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Ordner mit Anhängen, die in den Verläufen unter `dir` stehen. Ist einer
/// nicht lesbar, ist die Antwort ein Fehler: Sonst würden seine Dateien als
/// herrenlos gelten.
pub(super) fn sets_in(
    dir: &Path,
    set: impl Fn(&serde_json::Value) -> Option<&str>,
) -> Result<HashSet<String>, HistoryError> {
    let storage = |e: std::io::Error| HistoryError::Storage(e.to_string());
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
        Err(err) => return Err(storage(err)),
    };
    let mut sets = HashSet::new();
    for entry in entries {
        let path = entry.map_err(storage)?.path();
        if path.extension().is_some_and(|x| x == "json") {
            let text = fs::read_to_string(&path).map_err(storage)?;
            let record: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| HistoryError::Storage(e.to_string()))?;
            sets.extend(set(&record["attachments"]).map(String::from));
        }
    }
    Ok(sets)
}

pub struct HistoryStore {
    dir: PathBuf,
}

impl HistoryStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    fn file(&self, id: &str) -> Result<PathBuf, HistoryError> {
        if !is_valid_id(id) {
            return Err(HistoryError::InvalidId);
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    /// Schreibt atomar über eine eindeutige Zwischendatei.
    pub fn save(&self, record: &SessionRecord) -> Result<(), HistoryError> {
        let file = self.file(&record.id)?;
        let text =
            serde_json::to_string(record).map_err(|e| HistoryError::Storage(e.to_string()))?;
        crate::storage::write_atomic(&file, text.as_bytes())
            .map_err(|e| HistoryError::Storage(e.to_string()))
    }

    pub fn load(&self, id: &str) -> Result<SessionRecord, HistoryError> {
        let file = self.file(id)?;
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(HistoryError::NotFound);
            }
            Err(err) => return Err(HistoryError::Storage(err.to_string())),
        };
        serde_json::from_str(&text).map_err(|e| HistoryError::Storage(e.to_string()))
    }

    /// Sitzungen eines Projekts, neueste zuerst. Sitzungen, die als laufend
    /// gespeichert sind, aber nicht in `live` stehen, gelten als unterbrochen.
    pub fn list(&self, project: &Path, live: &[String]) -> Vec<SessionSummary> {
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut list: Vec<SessionSummary> = dir
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| fs::read_to_string(e.path()).ok())
            .filter_map(|text| serde_json::from_str::<SessionRecord>(&text).ok())
            .filter(|r| r.project == project)
            .map(|r| {
                let mut summary = r.summary();
                if summary.status == SessionStatus::Running && !live.contains(&summary.id) {
                    summary.status = SessionStatus::Interrupted;
                }
                summary
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        list
    }

    /// Alle Sitzungen in diesem Ordner, zuletzt benutzte zuerst. Was unlesbar
    /// ist, fehlt.
    pub fn all(&self) -> Vec<SessionRecord> {
        let mut records: Vec<SessionRecord> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| fs::read_to_string(e.path()).ok())
            .filter_map(|text| serde_json::from_str(&text).ok())
            .collect();
        records.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
        records
    }

    /// Ordner mit Anhängen, die in diesem Verlauf vorkommen.
    pub fn attachment_sets(&self) -> Result<HashSet<String>, HistoryError> {
        sets_in(&self.dir, |attachments| attachments.as_str())
    }

    pub fn delete(&self, id: &str) -> Result<(), HistoryError> {
        match fs::remove_file(self.file(id)?) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(HistoryError::Storage(err.to_string())),
        }
    }
}
