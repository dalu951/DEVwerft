//! Ablage des Verlaufs: eine JSON-Datei je Sitzung in einem Ordner.

use std::fs;
use std::path::{Path, PathBuf};

use super::record::{SessionRecord, SessionStatus, SessionSummary};

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("Ungültige Sitzungs-ID.")]
    InvalidId,
    #[error("Diese Sitzung gibt es nicht mehr.")]
    NotFound,
    #[error("Der Verlauf konnte nicht gespeichert werden: {0}")]
    Storage(String),
}

/// IDs kommen aus der Oberfläche und werden zu Dateinamen: nur Buchstaben,
/// Ziffern und Bindestriche.
pub fn is_valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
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

    /// Schreibt erst in eine Hilfsdatei und benennt sie dann um, damit ein
    /// Absturz keine halbe Datei hinterlässt.
    pub fn save(&self, record: &SessionRecord) -> Result<(), HistoryError> {
        let io = |e: std::io::Error| HistoryError::Storage(e.to_string());
        let file = self.file(&record.id)?;
        fs::create_dir_all(&self.dir).map_err(io)?;
        let text =
            serde_json::to_string(record).map_err(|e| HistoryError::Storage(e.to_string()))?;
        let tmp = file.with_extension("json.tmp");
        fs::write(&tmp, text).map_err(io)?;
        fs::rename(&tmp, &file).map_err(io)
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

    pub fn delete(&self, id: &str) -> Result<(), HistoryError> {
        match fs::remove_file(self.file(id)?) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(HistoryError::Storage(err.to_string())),
        }
    }
}
