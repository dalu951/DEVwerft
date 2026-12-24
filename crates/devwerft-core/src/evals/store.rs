//! Ablage der Vergleiche: eine JSON-Datei je Vergleich im App-Ordner
//! (`evals/<id>.json`). Gespeichert werden nur Ergebnisse, Dauer, Kosten und
//! Gründe, keine Eingaben oder Antworten der Modelle.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{EvalError, EvalReport};

pub struct EvalStore {
    dir: PathBuf,
}

/// Kurzfassung für die Liste früherer Vergleiche.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReportInfo {
    pub id: String,
    pub created_at: String,
    pub attempts: u8,
    pub tasks: usize,
    pub contenders: Vec<String>,
    /// Anteil bestandener Durchgänge je Teilnehmer.
    pub scores: Vec<f64>,
    pub cancelled: bool,
}

impl EvalStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    pub fn save(&self, report: &EvalReport) -> Result<(), EvalError> {
        let path = self.path(&report.id)?;
        fs::create_dir_all(&self.dir).map_err(storage)?;
        let text =
            serde_json::to_string_pretty(report).map_err(|e| EvalError::Storage(e.to_string()))?;
        crate::storage::write_atomic(&path, text.as_bytes()).map_err(storage)
    }

    pub fn load(&self, id: &str) -> Result<EvalReport, EvalError> {
        let text = fs::read_to_string(self.path(id)?).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                EvalError::NotFound
            } else {
                storage(e)
            }
        })?;
        serde_json::from_str(&text)
            .map_err(|e| EvalError::Storage(format!("Datei beschädigt: {e}")))
    }

    /// Alle gespeicherten Vergleiche, neueste zuerst. Beschädigte Dateien
    /// werden übersprungen.
    pub fn list(&self) -> Result<Vec<ReportInfo>, EvalError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(storage(e)),
        };
        let mut list: Vec<ReportInfo> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let id = name.strip_suffix(".json")?;
                let report = self.load(id).ok()?;
                Some(ReportInfo {
                    id: report.id.clone(),
                    created_at: report.created_at.clone(),
                    attempts: report.attempts,
                    tasks: report.tasks.len(),
                    contenders: report.contenders.iter().map(|c| c.label.clone()).collect(),
                    scores: report.summary.iter().map(|s| s.score).collect(),
                    cancelled: report.cancelled,
                })
            })
            .collect();
        list.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        Ok(list)
    }

    pub fn remove(&self, id: &str) -> Result<(), EvalError> {
        match fs::remove_file(self.path(id)?) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(EvalError::NotFound),
            Err(e) => Err(storage(e)),
        }
    }

    /// Nur einfache Kennungen, damit kein Pfad aus dem Ordner herausführt.
    fn path(&self, id: &str) -> Result<PathBuf, EvalError> {
        let ok = !id.is_empty()
            && id.len() <= 64
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !ok {
            return Err(EvalError::NotFound);
        }
        Ok(self.dir.join(format!("{id}.json")))
    }
}

fn storage(err: std::io::Error) -> EvalError {
    EvalError::Storage(err.to_string())
}
