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

impl FilesError {
    /// Stabiler Fehlercode für die Oberfläche (unabhängig von der Sprache).
    pub fn code(&self) -> &'static str {
        match self {
            FilesError::NoRoot(_) => "no_root",
            FilesError::InvalidPath(_) => "invalid_path",
            FilesError::OutsideProject(_) => "outside_project",
            FilesError::NotFound(_) => "not_found",
            FilesError::AlreadyExists(_) => "already_exists",
            FilesError::ChangedOnDisk(_) => "changed_on_disk",
            FilesError::InvalidPattern(_) => "invalid_pattern",
            FilesError::Io(_) => "io",
        }
    }

    /// Kodiert Fehlercode und Text als `[code] nachricht`.
    pub fn to_wire(&self) -> String {
        format!("[{}] {self}", self.code())
    }
}

impl From<std::io::Error> for FilesError {
    fn from(err: std::io::Error) -> Self {
        FilesError::Io(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_traegt_stabilen_code() {
        let err = FilesError::ChangedOnDisk("a.rs".into());
        assert_eq!(err.code(), "changed_on_disk");
        assert!(err.to_wire().starts_with("[changed_on_disk] "));
        assert_eq!(
            FilesError::InvalidPattern("[".into()).code(),
            "invalid_pattern"
        );
    }
}
