use thiserror::Error;

#[derive(Debug, Error)]
pub enum ForgeError {
    #[error("Ungültige Einstellung: {0}")]
    InvalidConfig(String),
    #[error("Anmeldung abgelehnt: Token prüfen")]
    Unauthorized,
    #[error("Nicht gefunden oder keine Berechtigung")]
    NotFound,
    #[error("{}", super::limits::message(*.until))]
    RateLimited {
        /// Ab wann es weitergeht (Unix-Sekunden), falls der Dienst es sagt.
        until: Option<i64>,
    },
    #[error("Der Dienst meldet {status}: {message}")]
    Api { status: u16, message: String },
    #[error("Netzwerkfehler: {0}")]
    Network(String),
    #[error("Der Schlüsselbund des Systems ist nicht erreichbar ({0}). Ist er entsperrt?")]
    Keychain(String),
    #[error("{0} bietet dieser Dienst in Devwerft noch nicht an")]
    Unsupported(&'static str),
    #[error("Unerwartete Antwort: {0}")]
    InvalidResponse(String),
}
