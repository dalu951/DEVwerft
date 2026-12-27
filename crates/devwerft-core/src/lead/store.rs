//! Bewahrt die Bretter aller Projekte auf. Jede Änderung geschieht unter einer
//! Sperre, damit zwei Threads nie dieselbe Datei bekommen.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::board::{Board, Thread};
use crate::storage::{with_path_lock, write_atomic};

#[derive(Debug, thiserror::Error)]
pub enum LeadError {
    #[error("Die Projektleitung ist nicht lesbar: {0}")]
    Unreadable(String),
    #[error("Die Projektleitung ließ sich nicht speichern: {0}")]
    Unwritable(String),
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    boards: Vec<Board>,
}

#[derive(Debug, Clone)]
pub struct LeadStore {
    path: PathBuf,
}

impl LeadStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn load(&self) -> Result<Book, LeadError> {
        crate::damaged::read(&self.path).map_err(|e| LeadError::Unreadable(e.to_string()))
    }

    fn save(&self, book: &Book) -> Result<(), LeadError> {
        let unwritable = |e: &dyn std::fmt::Display| LeadError::Unwritable(e.to_string());
        let text = serde_json::to_string_pretty(book).map_err(|e| unwritable(&e))?;
        write_atomic(&self.path, text.as_bytes()).map_err(|e| unwritable(&e))
    }

    /// Lesen wartet auf das Schreiben, sonst kämen sich viele Threads unter
    /// Windows in die Quere.
    fn look(&self) -> Result<Book, LeadError> {
        with_path_lock(&self.path, || self.load())
    }

    pub fn board(&self, project: &Path) -> Result<Board, LeadError> {
        let known = self.look()?.boards.into_iter();
        let mut known = known.filter(|b| b.project == project);
        Ok(known.next().unwrap_or_else(|| Board::new(project)))
    }

    pub fn all(&self) -> Result<Vec<Board>, LeadError> {
        Ok(self.look()?.boards)
    }

    pub fn change<T>(
        &self,
        project: &Path,
        work: impl FnOnce(&mut Board) -> T,
    ) -> Result<T, LeadError> {
        with_path_lock(&self.path, || {
            let mut book = self.load()?;
            let at = match book.boards.iter().position(|b| b.project == project) {
                Some(at) => at,
                None => {
                    book.boards.push(Board::new(project));
                    book.boards.len() - 1
                }
            };
            let out = work(&mut book.boards[at]);
            self.save(&book)?;
            Ok(out)
        })
    }

    /// Beim Start der App: Was noch als laufend gilt, brach mit ihr ab.
    pub fn recover(&self, at: i64) -> Result<Vec<(PathBuf, Thread)>, LeadError> {
        with_path_lock(&self.path, || {
            let mut book = self.load()?;
            let mut broken = Vec::new();
            for board in &mut book.boards {
                let project = board.project.clone();
                let threads = board.interrupt("DEVwerft wurde währenddessen beendet.", at);
                broken.extend(threads.into_iter().map(|t| (project.clone(), t)));
            }
            if !book.boards.is_empty() {
                self.save(&book)?;
            }
            Ok(broken)
        })
    }
}
