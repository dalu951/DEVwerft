//! Sicherung und Spiegel (ADR-0042): Stände aller Projekte in einem lokalen
//! Sicherungsordner, Wiederherstellung in einen neuen Ordner, auf Wunsch Kopien
//! bei weiteren Git-Diensten und die Daten der App ohne Zugangsdaten.
//!
//! Das Projekt selbst wird dabei nie verändert.

mod appdata;
pub(crate) mod command;
mod mirror;
mod retention;
pub(crate) mod stand;
mod store;

pub use appdata::{AppData, AppDirs, DAILY_FOLDER, save_daily};
pub use mirror::{MirrorOutcome, MirrorPlan, Update, local_refs, plan_mirror, run_mirror};
pub use retention::outdated;
pub use stand::{
    BackupOutcome, RemoteEntry, SavedProject, Stand, back_up, project_dir, restore, saved_projects,
    stands,
};
pub use store::{BackupState, BackupStore, Interval, Mirror, ProjectBackup};

use serde::Serialize;
use thiserror::Error;

/// Unterordner, den DEVwerft in einem gewählten Sicherungsordner anlegt.
pub const FOLDER_NAME: &str = "DEVwerft-Sicherung";

#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize)]
pub enum BackupError {
    #[error("{0}")]
    Git(String),
    #[error("Kein Git-Repository: {0}")]
    NoRepository(String),
    #[error("Der Sicherungsordner ist nicht erreichbar: {0}. Ist das Laufwerk angeschlossen?")]
    FolderMissing(String),
    #[error("Der Sicherungsordner darf nicht in einem Projekt liegen: {0}")]
    FolderInProject(String),
    #[error("Diesen Stand gibt es nicht mehr.")]
    UnknownStand,
    #[error("Der Zielordner ist bereits belegt: {0}")]
    Occupied(String),
    #[error("Mögliche Zugangsdaten in {0}. Entferne sie, bevor das Projekt gespiegelt wird.")]
    Secrets(String),
    #[error("Im Ziel liegt schon etwas anderes ({0}). Wähle ein leeres Repository.")]
    ForeignTarget(String),
    #[error("Die Datei ist keine Sicherung der App-Daten: {0}")]
    InvalidAppData(String),
    #[error("Datei lesen oder schreiben: {0}")]
    Io(String),
}

impl From<std::io::Error> for BackupError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}
