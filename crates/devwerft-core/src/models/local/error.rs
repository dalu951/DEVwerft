use thiserror::Error;

use crate::models::ModelError;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LocalError {
    #[error("Dieses Modell steht nicht in der Liste.")]
    UnknownModel,
    #[error("Das Modell passt nicht in den Speicher dieses Rechners.")]
    TooBig,
    #[error("Auf diesem Rechner läuft das Modell nur sehr langsam. Bitte ausdrücklich bestätigen.")]
    Slow,
    #[error("Auf der Festplatte fehlen {}.", gigabytes(*.0))]
    NoSpace(u64),
    #[error("Für dieses System gibt es kein passendes Ollama.")]
    Unsupported,
    #[error(
        "Der Download ist beschädigt (falsche Prüfsumme) und wurde gelöscht. Bitte noch einmal starten."
    )]
    Checksum,
    #[error(
        "Die Verbindung ist abgebrochen: {0}. Beim nächsten Start geht es an derselben Stelle weiter."
    )]
    Network(String),
    #[error("{0} meldet Fehler {1}.")]
    Http(String, u16),
    #[error(
        "Beim Anbieter ist das Modell jetzt {} groß, viel mehr als angekündigt. Es wurde nichts geladen.",
        gigabytes(*.0)
    )]
    Changed(u64),
    #[error("Ollama meldet: {0}")]
    Ollama(String),
    #[error("Ollama startet nicht: {0}")]
    Start(String),
    #[error("Es wird schon ein Modell eingerichtet.")]
    Busy,
    #[error("Angehalten. Beim nächsten Start geht es an derselben Stelle weiter.")]
    Stopped,
    #[error("Dateien konnten nicht geschrieben werden: {0}")]
    Io(String),
    #[error(transparent)]
    Model(#[from] ModelError),
}

impl From<std::io::Error> for LocalError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

/// `17750000000` → `17,8 GB`
fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", (bytes as f64 / 1e9).max(0.1)).replace('.', ",")
}
