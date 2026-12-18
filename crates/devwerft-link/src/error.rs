use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LinkError {
    #[error("Der Kopplungscode ist ungültig.")]
    InvalidTicket,
    #[error("Der Desktop hat die Verbindung abgelehnt: {0}")]
    Rejected(String),
    #[error("Der Desktop ist nicht erreichbar: {0}")]
    Network(String),
    #[error("Unerwartete Nachricht: {0}")]
    Protocol(String),
    #[error("Die Verbindung wurde beendet.")]
    Closed,
}
