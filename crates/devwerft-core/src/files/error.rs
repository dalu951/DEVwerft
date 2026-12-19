use thiserror::Error;

#[derive(Debug, Error)]
pub enum FilesError {
    #[error("Der Projektordner wurde nicht gefunden: {0}")]
    NoRoot(String),
    #[error("Ungültiger Pfad: {0}")]
    InvalidPath(String),
    #[error("Der Pfad liegt außerhalb des Projekts: {0}")]
    OutsideProject(String),
    #[error("Nicht gefunden: {0}")]
    NotFound(String),
    #[error("Existiert schon: {0}")]
    AlreadyExists(String),
    #[error("Die Datei wurde inzwischen außerhalb des Editors geändert: {0}")]
    ChangedOnDisk(String),
    #[error("Ungültiger Suchausdruck: {0}")]
    InvalidPattern(String),
    #[error("Dateifehler: {0}")]
    Io(String),
}

impl From<std::io::Error> for FilesError {
    fn from(err: std::io::Error) -> Self {
        FilesError::Io(err.to_string())
    }
}
