//! Warum ein Schritt nicht weiterging, und was daraus folgt: warten, den
//! Menschen fragen oder anders versuchen.

use crate::flow::FlowError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    Cancelled,
    /// Nutzungsgrenze erreicht. Später geht es von selbst weiter.
    Limit(String),
    Network(String),
    /// Agent fehlt oder ist nicht angemeldet. Das kann nur der Mensch lösen.
    Agent(String),
    Budget(String),
    /// Neues im Projekt muss erst freigegeben werden (ADR-0051).
    Untrusted(String),
    Secrets(Vec<String>),
    Failed(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Trouble::Cancelled => f.write_str("Angehalten."),
            Trouble::Secrets(files) => {
                write!(f, "Zugangsdaten gefunden in: {}", files.join(", "))
            }
            Trouble::Limit(m)
            | Trouble::Network(m)
            | Trouble::Agent(m)
            | Trouble::Budget(m)
            | Trouble::Untrusted(m)
            | Trouble::Failed(m) => f.write_str(m),
        }
    }
}

impl From<FlowError> for Trouble {
    fn from(err: FlowError) -> Self {
        match err {
            FlowError::Cancelled => Trouble::Cancelled,
            FlowError::Budget(message) => Trouble::Budget(message),
            FlowError::Untrusted(message) => Trouble::Untrusted(message),
            FlowError::Agent(message) => classify(&message),
            other => Trouble::Failed(other.to_string()),
        }
    }
}

/// Ordnet die Meldung eines Agenten ein. Die Harnesses melden Grenzen und
/// Anmeldefehler nur als Text, deshalb die Stichwörter. Im Zweifel gilt ein
/// normaler Fehlschlag: Der wird höchstens dreimal versucht.
pub fn classify(message: &str) -> Trouble {
    let text = message.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    // Nur kurze Meldungen: In langen Antworten geht es um das Projekt selbst.
    if text.chars().count() <= 600 {
        // Klingt nach Anmeldung, geht aber von selbst vorbei.
        if has(&["temporary network issue"]) {
            return Trouble::Network(message.to_string());
        }
        if has(&[
            "nicht installiert oder nicht im path",
            "run /login",
            "not logged in",
            "invalid api key",
            "authentication_error",
            "authentication error",
            "isn't signed in",
            "authentication failed",
            "failed to authenticate",
            "oauth token has expired",
            "oauth session expired",
            "oauth access token has been revoked",
            "out of usage credits",
            "401 unauthorized",
            "credit balance is too low",
        ]) {
            return Trouble::Agent(message.to_string());
        }
        if has(&[
            "usage limit",
            "session limit",
            "weekly limit",
            "rate limit",
            "rate_limit",
            "too many requests",
            "quota exceeded",
            "overloaded",
            "hit your limit",
        ]) || (text.contains("reached your") && text.contains("limit"))
        {
            return Trouble::Limit(message.to_string());
        }
        if has(&[
            "connection error",
            "connection refused",
            "econnrefused",
            "econnreset",
            "enotfound",
            "etimedout",
            "network error",
            "fetch failed",
            "unable to connect",
            "service unavailable",
            "bad gateway",
        ]) {
            return Trouble::Network(message.to_string());
        }
    }
    Trouble::Failed(message.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordnet_meldungen_ein() {
        assert!(matches!(
            classify("Claude usage limit reached. Resets at 5pm"),
            Trouble::Limit(_)
        ));
        assert!(matches!(
            classify("API Error: Connection error."),
            Trouble::Network(_)
        ));
        assert!(matches!(
            classify("Invalid API key · Please run /login"),
            Trouble::Agent(_)
        ));
        assert!(matches!(
            classify("Nach 3 Nachbesserungen scheitert noch: Tests"),
            Trouble::Failed(_)
        ));
        let long = format!("rate limit für die Anmeldung gebaut {}", "x".repeat(700));
        assert!(matches!(classify(&long), Trouble::Failed(_)));
    }

    /// Wortlaute aus Claude Code 2.1.357.
    #[test]
    fn erkennt_echte_meldungen_von_claude_code() {
        for text in [
            "Authentication error · Claude Code isn't signed in inside this container",
            "Session expired. Please run /login to sign in again.",
            "OAuth access token has been revoked",
            "You're out of usage credits. Switch to another model",
        ] {
            assert!(matches!(classify(text), Trouble::Agent(_)), "{text}");
        }
        for text in [
            "You've reached your Fable limit for this week.",
            "You've hit your session limit",
        ] {
            assert!(matches!(classify(text), Trouble::Limit(_)), "{text}");
        }
        assert!(matches!(
            classify(
                "Authentication error · This may be a temporary network issue, please try again"
            ),
            Trouble::Network(_)
        ));
        assert!(matches!(
            classify("Tests scheitern: recursion limit reached"),
            Trouble::Failed(_)
        ));
    }

    #[test]
    fn anhalten_bleibt_anhalten() {
        assert_eq!(Trouble::from(FlowError::Cancelled), Trouble::Cancelled);
        assert!(matches!(
            Trouble::from(FlowError::Workspace("x".into())),
            Trouble::Failed(_)
        ));
    }
}
