//! Sicherung und Spiegel (ADR-0042): Stände aller Projekte in einem lokalen
//! Sicherungsordner, Wiederherstellung in einen neuen Ordner, auf Wunsch Kopien
//! bei weiteren Git-Diensten und die Daten der App ohne Zugangsdaten. Auf Wunsch
//! mit Passwort geschützt, und regelmäßig zur Probe zurückgespielt (ADR-0132).
//!
//! Das Projekt selbst wird dabei nie verändert.

mod appdata;
pub(crate) mod command;
mod key;
mod mirror;
mod place;
mod rehearsal;
mod retention;
mod sealed;
pub(crate) mod stand;
mod store;

pub use appdata::{AppData, AppDirs, DAILY_FOLDER, open_text, save_daily};
pub use key::{Key, MIN_PASSWORD, locks, place_lock};
pub use mirror::{MirrorOutcome, MirrorPlan, Update, local_refs, plan_mirror, run_mirror};
pub use place::same_drive;
pub use rehearsal::rehearse;
pub use retention::outdated;
pub use sealed::{
    Sealing, back_up_sealed, restore_sealed, seal_folder, sealed_dir, sealed_project,
    sealed_projects, unsealed,
};
pub use stand::{
    BackupOutcome, RemoteEntry, SavedProject, Stand, back_up, project_dir, restore, saved_project,
    saved_projects, set_aside, stands,
};
pub use store::{BackupState, BackupStore, Interval, Mirror, ProjectBackup, Protection, Rehearsal};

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
    #[error(
        "Mögliche Zugangsdaten in {file}, Zeile {line}. Tausche sie unter „Repo-Pflege“ aus, danach wird das Projekt gespiegelt."
    )]
    Secrets { file: String, line: usize },
    #[error(
        "Mögliche Zugangsdaten in einem älteren Stand: {file}, Commit {commit}. Tausche sie unter „Repo-Pflege“ aus, danach wird das Projekt gespiegelt."
    )]
    OldSecrets { file: String, commit: String },
    #[error("Im Ziel liegt schon etwas anderes ({0}). Wähle ein leeres Repository.")]
    ForeignTarget(String),
    #[error("Die Datei ist keine Sicherung der App-Daten: {0}")]
    InvalidAppData(String),
    #[error("Das Passwort passt nicht.")]
    WrongPassword,
    #[error("Das Passwort braucht mindestens 10 Zeichen.")]
    WeakPassword,
    #[error(
        "Diese Sicherung ist mit einem Passwort geschützt. Gib es unter „Sicherung“ ein, dann geht es weiter."
    )]
    Locked,
    #[error("Die Sicherung ist beschädigt: {0}")]
    Damaged(String),
    #[error("Für die Probe ist auf diesem Rechner zu wenig Platz frei.")]
    NoRoom,
    #[error("Datei lesen oder schreiben: {0}")]
    Io(String),
}

impl From<std::io::Error> for BackupError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}
