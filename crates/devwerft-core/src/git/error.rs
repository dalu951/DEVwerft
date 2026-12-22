use thiserror::Error;

#[derive(Debug, Error)]
pub enum GitError {
    #[error("Kein Git-Repository gefunden: {0}")]
    NotARepository(String),
    #[error("Ungültiger Pfad: {0}")]
    InvalidPath(String),
    #[error("Ungültiger Branch-Name: {0}")]
    InvalidName(String),
    #[error("Branch nicht gefunden: {0}")]
    BranchNotFound(String),
    #[error("Es sind keine Änderungen für einen Commit bereitgestellt")]
    NothingToCommit,
    #[error("Die Commit-Nachricht ist leer")]
    EmptyMessage,
    #[error("Kein Git-Autor eingerichtet (user.name und user.email fehlen)")]
    MissingIdentity,
    #[error("Wechsel nicht möglich, ungesicherte Änderungen wären betroffen: {0}")]
    Conflict(String),
    #[error("Der Branch {0} ist geschützt (aktueller Branch oder Basis)")]
    Protected(String),
    #[error("Der Branch {0} enthält Commits, die noch nicht zusammengeführt sind")]
    Unmerged(String),
    #[error("Der Abschnitt hat sich inzwischen geändert, bitte neu laden ({0})")]
    HunkNotFound(String),
    #[error("Der Kommentar ist leer")]
    EmptyNote,
    #[error("Git-Fehler: {0}")]
    Git(String),
}

impl From<git2::Error> for GitError {
    fn from(err: git2::Error) -> Self {
        GitError::Git(err.message().to_string())
    }
}
