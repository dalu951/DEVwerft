use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ModelError {
    #[error("Ungültige Eingabe: {0}")]
    Invalid(String),
    #[error("Die Adresse muss mit https:// beginnen (http:// nur im eigenen Netz).")]
    InsecureUrl,
    #[error("Der Zugangsschlüssel wurde abgelehnt.")]
    KeyRejected,
    #[error("Unter dieser Adresse gibt es keine Modellliste. Ist die Adresse richtig?")]
    NoModelList,
    #[error("Der Server begrenzt gerade die Anfragen. Bitte später erneut versuchen.")]
    RateLimited,
    #[error("Der Server meldet Fehler {0}.")]
    Http(u16),
    #[error("Der Server ist nicht erreichbar: {0}")]
    Network(String),
    #[error("Der Server hat zu lange nicht geantwortet.")]
    TooSlow,
    #[error("Der Server kennt dieses Modell oder diese Adresse nicht.")]
    NoSuchModel,
    #[error("Die Prüfung wurde angehalten.")]
    Stopped,
    #[error("Unerwartete Antwort vom Server: {0}")]
    InvalidResponse(String),
    #[error("Modell-Profil nicht gefunden: {0}")]
    NotFound(String),
    #[error("Für „{0}“ ist kein Zugangsschlüssel gespeichert.")]
    MissingKey(String),
    #[error("{harness} braucht einen {needed} Endpunkt. „{profile}“ passt nicht.")]
    Incompatible {
        harness: String,
        needed: String,
        profile: String,
    },
    #[error("{0} nutzt nur die eigene Anmeldung. Eigene Modell-Backends sind dort nicht möglich.")]
    OwnLoginOnly(String),
    #[error("Einstellungen konnten nicht gespeichert werden: {0}")]
    Storage(String),
    #[error("Der Schlüsselbund des Systems ist nicht erreichbar ({0}). Ist er entsperrt?")]
    Keychain(String),
}
