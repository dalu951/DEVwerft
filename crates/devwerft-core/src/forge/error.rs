use thiserror::Error;

#[derive(Debug, Error)]
pub enum ForgeError {
    #[error("Ungültige Einstellung: {0}")]
    InvalidConfig(String),
    #[error("Anmeldung abgelehnt: Token prüfen")]
    Unauthorized,
    #[error("Nicht gefunden oder keine Berechtigung")]
    NotFound,
    #[error("Der Dienst meldet {status}: {message}")]
    Api { status: u16, message: String },
    #[error("Netzwerkfehler: {0}")]
    Network(String),
    #[error("Unerwartete Antwort: {0}")]
    InvalidResponse(String),
}
