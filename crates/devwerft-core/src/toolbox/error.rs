//! Jede Meldung nennt den nächsten Schritt. Rohe Systemmeldungen kommen hier
//! nicht durch, sie stehen höchstens im Protokoll.

use std::io::{Error, ErrorKind};
use std::path::Path;

use crate::models::local::LocalError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolboxError {
    #[error(
        "DEVwerft erreicht das Internet nicht. Prüfe deine Verbindung und versuch es noch einmal. Was schon geladen ist, bleibt erhalten."
    )]
    Offline,
    #[error("{0} gibt die Datei gerade nicht heraus (Fehler {1}). Versuch es später noch einmal.")]
    Refused(String, u16),
    #[error(
        "Der Download kam beschädigt an und wurde gelöscht. Versuch es noch einmal. Passiert es wieder, verändert vielleicht ein Virenscanner oder das Netz die Datei."
    )]
    Damaged,
    #[error(
        "Auf der Festplatte fehlen {}. Schaff etwas Platz und versuch es noch einmal.",
        gigabytes(*.0)
    )]
    NoSpace(u64),
    #[error(
        "DEVwerft hat keine Schreibrechte im Ordner {0}. Prüfe, ob er dir gehört und ob ein Virenscanner ihn sperrt."
    )]
    NoAccess(String),
    #[error(
        "Für dieses System kann DEVwerft {0} nicht selbst installieren. Nimm die Seite des Herstellers und klicke danach auf „Erneut prüfen“."
    )]
    Unsupported(&'static str),
    #[error(
        "{0} ist geladen, startet aber nicht. Installiere es von der Seite des Herstellers und klicke danach auf „Erneut prüfen“."
    )]
    Broken(&'static str),
    #[error(
        "Der Agent ließ sich nicht installieren. Versuch es noch einmal oder nimm die Seite des Herstellers. npm meldet: {0}"
    )]
    Npm(String),
    #[error(
        "Die neue Fassung von {0} läuft auf diesem Rechner nicht. Die bisherige ist wieder da und funktioniert weiter wie zuvor."
    )]
    Kept(&'static str),
    #[error(
        "Gerade arbeitet noch ein Programm. DEVwerft erneuert seine Werkzeuge, sobald nichts mehr läuft."
    )]
    InUse,
    #[error("Es wird schon etwas installiert.")]
    Busy,
    #[error("Angehalten. Beim nächsten Mal geht es an derselben Stelle weiter.")]
    Stopped,
    #[error("Beim Speichern ging etwas schief. Versuch es noch einmal.")]
    Other,
    #[error(
        "Die Anmeldung wurde nicht abgeschlossen. Klicke noch einmal auf „Anmelden“ und bestätige sie im Browser."
    )]
    Login,
}

/// `1200000000` → `1,2 GB`
fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", (bytes as f64 / 1e9).max(0.1)).replace('.', ",")
}

impl ToolboxError {
    /// Ein Programm fehlt. Der Satz führt dorthin, wo DEVwerft es installiert.
    pub(crate) fn missing(program: &str) -> String {
        let name = match program {
            "git" => "Git",
            "node" | "npm" | "npx" => "Node.js",
            other => return format!("Programm nicht gefunden: {other}"),
        };
        format!(
            "{name} fehlt auf diesem Rechner. Unter „Einrichtung“ installiert DEVwerft es für dich."
        )
    }

    /// Warum `program` nicht startete. Fehlt nur der Ordner, in dem es laufen
    /// sollte, meldet das System denselben Fehler wie bei einem fehlenden Programm.
    pub(crate) fn not_started(program: &str, err: &Error) -> String {
        if err.kind() == ErrorKind::NotFound && !super::place::is_there(program) {
            return Self::missing(program);
        }
        format!("{program} konnte nicht gestartet werden: {err}")
    }

    pub(super) fn from_io(err: &Error, place: &Path) -> Self {
        match err.kind() {
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
                Self::NoAccess(place.display().to_string())
            }
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::NoSpace(1_000_000_000),
            _ => {
                crate::diagnostics::fault("Werkzeug nicht installiert", err);
                Self::Other
            }
        }
    }

    pub(super) fn from_net(err: LocalError, place: &Path) -> Self {
        match err {
            LocalError::Network(_) => Self::Offline,
            LocalError::Http(host, status) => Self::Refused(host, status),
            LocalError::Checksum => Self::Damaged,
            LocalError::Stopped => Self::Stopped,
            LocalError::NoSpace(bytes) => Self::NoSpace(bytes),
            // Die Art des Fehlers ist hier schon Text, die Nummern bleiben.
            LocalError::Io(text)
                if has(&text, &["(os error 13)", "(os error 5)", "(os error 30)"]) =>
            {
                Self::NoAccess(place.display().to_string())
            }
            LocalError::Io(text) if has(&text, &["(os error 28)", "(os error 112)"]) => {
                Self::NoSpace(1_000_000_000)
            }
            other => {
                crate::diagnostics::fault("Werkzeug nicht installiert", other);
                Self::Other
            }
        }
    }

    /// Netz, Platz oder Rechte. `None`: npm hatte ein anderes Problem.
    pub(crate) fn npm_cause(output: &str, prefix: &Path) -> Option<Self> {
        if has(
            output,
            &[
                "ENOTFOUND",
                "EAI_AGAIN",
                "ECONNREFUSED",
                "ECONNRESET",
                "ENETUNREACH",
                "EHOSTUNREACH",
                "ETIMEDOUT",
                "ERR_SOCKET_TIMEOUT",
            ],
        ) {
            return Some(Self::Offline);
        }
        if has(output, &["ENOSPC"]) {
            return Some(Self::NoSpace(1_000_000_000));
        }
        if has(output, &["EACCES", "EPERM", "EROFS"]) {
            return Some(Self::NoAccess(prefix.display().to_string()));
        }
        None
    }

    pub(super) fn from_npm(output: &str, prefix: &Path) -> Self {
        if let Some(cause) = Self::npm_cause(output, prefix) {
            return cause;
        }
        let line = output
            .lines()
            .map(str::trim)
            .filter_map(|l| l.strip_prefix("npm error ").or(l.strip_prefix("npm ERR! ")))
            .find(|l| !l.starts_with("code "))
            .unwrap_or("keine Einzelheiten");
        Self::Npm(line.chars().take(300).collect())
    }
}

fn has(text: &str, parts: &[&str]) -> bool {
    parts.iter().any(|part| text.contains(part))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meldungen_von_npm_werden_zu_schritten() {
        let place = Path::new("/x");
        let sort = |text: &str| ToolboxError::from_npm(text, place);
        assert_eq!(
            sort("npm error code ENOTFOUND\nnpm error network"),
            ToolboxError::Offline
        );
        assert_eq!(
            sort("npm error code EACCES"),
            ToolboxError::NoAccess("/x".into())
        );
        assert!(matches!(
            sort("npm error code ENOSPC"),
            ToolboxError::NoSpace(_)
        ));
        assert_eq!(
            sort("npm error code E404\nnpm error 404 Not Found"),
            ToolboxError::Npm("404 Not Found".into())
        );
        assert_eq!(sort(""), ToolboxError::Npm("keine Einzelheiten".into()));
    }

    #[test]
    fn keine_rohe_systemmeldung() {
        let place = Path::new("/x");
        for code in [1, 2, 5, 13, 17, 28, 30] {
            let err = Error::from_raw_os_error(code);
            for text in [
                ToolboxError::from_io(&err, place).to_string(),
                ToolboxError::from_net(LocalError::from(err), place).to_string(),
            ] {
                assert!(!text.contains("os error"), "{text}");
            }
        }
        assert_eq!(
            ToolboxError::from_net(LocalError::Network("dns".into()), place),
            ToolboxError::Offline
        );
        assert_eq!(
            ToolboxError::from_net(LocalError::Checksum, place),
            ToolboxError::Damaged
        );
        assert!(ToolboxError::missing("git").starts_with("Git fehlt"));
        assert!(ToolboxError::missing("npm").starts_with("Node.js fehlt"));
        assert!(ToolboxError::missing("agy").contains("agy"));
    }
}
