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
    #[error("Der Hook „{hook}“ hat abgelehnt: {reason}")]
    Hook { hook: String, reason: String },
    #[error(
        "Dieses Projekt verlangt signierte Commits, das Signieren hat aber nicht geklappt: {0}"
    )]
    Signing(String),
    #[error(
        "Das Projekt nutzt Git LFS für große Dateien, es ist hier aber nicht installiert ({0})"
    )]
    LfsMissing(String),
    #[error("Für dieses Projekt muss Git installiert sein, sonst würden seine Regeln übergangen")]
    GitNeeded,
    #[error("Im Submodul {0} liegen ungesicherte Änderungen. Committe sie zuerst dort")]
    DirtySubmodule(String),
    #[error("Der Stand des Submoduls {0} liegt nur auf diesem Rechner. Pushe zuerst das Submodul")]
    UnpushedSubmodule(String),
    #[error(
        "Der Ordner {0} ist ein eigenes Git-Repository, sein Inhalt würde im Commit fehlen. Binde ihn als Submodul ein oder entferne den Ordner .git darin"
    )]
    NestedRepository(String),
    #[error("Git-Fehler: {0}")]
    Git(String),
}

impl From<git2::Error> for GitError {
    fn from(err: git2::Error) -> Self {
        GitError::Git(err.message().to_string())
    }
}
