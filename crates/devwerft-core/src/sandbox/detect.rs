//! Welche Abschottung dieser Rechner bietet. Geprüft wird durch Ausprobieren:
//! Ein vorhandenes `bwrap` kann vom System gesperrt sein.

use std::sync::OnceLock;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    /// Eigenes Dateisystem (bubblewrap) oder Seatbelt.
    Full,
    /// Landlock: Dateien geschützt, aber kein Schreibschutz im Projekt.
    Basic,
    /// Nur geheime Umgebungsvariablen werden entfernt.
    Limited,
}

/// Ergebnis der einmaligen Prüfung.
pub fn detect() -> Level {
    static LEVEL: OnceLock<Level> = OnceLock::new();
    *LEVEL.get_or_init(probe)
}

#[cfg(target_os = "linux")]
fn probe() -> Level {
    let works = std::process::Command::new("bwrap")
        .args(["--unshare-pid", "--ro-bind", "/", "/", "--proc", "/proc"])
        .args(["--dev", "/dev", "--tmpfs", "/tmp", "--", "true"])
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success());
    if works {
        Level::Full
    } else if super::landlock::available() {
        Level::Basic
    } else {
        Level::Limited
    }
}

#[cfg(target_os = "macos")]
fn probe() -> Level {
    // Läuft die App selbst schon in einer Sandbox, scheitert der Aufruf.
    let works = std::process::Command::new("/usr/bin/sandbox-exec")
        .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
        .output()
        .is_ok_and(|out| out.status.success());
    if works { Level::Full } else { Level::Limited }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn probe() -> Level {
    Level::Limited
}
