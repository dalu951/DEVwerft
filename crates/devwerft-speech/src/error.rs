use devwerft_core::models::local::LocalError;
use thiserror::Error;

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum SpeechError {
    #[error("Dieser Prozessor ist zu alt für die Spracherkennung.")]
    Unsupported,
    #[error("Dieses Sprachmodell steht nicht in der Liste.")]
    UnknownModel,
    #[error("Es ist noch kein Sprachmodell geladen.")]
    NoModel,
    #[error("Es wird schon ein Sprachmodell geladen.")]
    Busy,
    #[error("Kein Mikrofon gefunden.")]
    NoMicrophone,
    #[error("Das System erlaubt DEVwerft das Mikrofon nicht.")]
    Denied,
    #[error("Das Mikrofon lässt sich nicht öffnen: {0}")]
    Microphone(String),
    #[error("Vom Mikrofon kam kein Ton.")]
    Mute,
    #[error("Es war nichts zu verstehen.")]
    Nothing,
    #[error("Diese Aufnahme gibt es nicht mehr.")]
    Gone,
    #[error("Angehalten.")]
    Stopped,
    #[error("Auf der Festplatte ist zu wenig Platz.")]
    NoSpace,
    #[error("Der Download ist beschädigt und wurde gelöscht.")]
    Checksum,
    #[error("Der Download ist abgebrochen: {0}")]
    Network(String),
    #[error("Die Erkennung ist gescheitert: {0}")]
    Recognition(String),
    #[error("Dateifehler: {0}")]
    Io(String),
}

impl SpeechError {
    /// Stabiler Fehlercode für die Oberfläche (unabhängig von der Sprache).
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unsupported => "unsupported",
            Self::UnknownModel => "unknown_model",
            Self::NoModel => "no_model",
            Self::Busy => "busy",
            Self::NoMicrophone => "no_microphone",
            Self::Denied => "denied",
            Self::Microphone(_) => "microphone",
            Self::Mute => "mute",
            Self::Nothing => "nothing",
            Self::Gone => "gone",
            Self::Stopped => "stopped",
            Self::NoSpace => "no_space",
            Self::Checksum => "checksum",
            Self::Network(_) => "network",
            Self::Recognition(_) => "recognition",
            Self::Io(_) => "io",
        }
    }

    /// Kodiert Fehlercode und Text als `[code] nachricht`, wie im Dateibereich.
    pub fn to_wire(&self) -> String {
        format!("[{}] {self}", self.code())
    }
}

impl From<std::io::Error> for SpeechError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<LocalError> for SpeechError {
    fn from(err: LocalError) -> Self {
        match err {
            LocalError::Stopped => Self::Stopped,
            LocalError::Checksum => Self::Checksum,
            LocalError::NoSpace(_) => Self::NoSpace,
            LocalError::Network(detail) => Self::Network(detail),
            LocalError::Http(host, status) => Self::Network(format!("{host}: {status}")),
            LocalError::Io(detail) => Self::Io(detail),
            other => Self::Io(other.to_string()),
        }
    }
}
