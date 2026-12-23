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

/// Ob ein Agent in unserer Abschottung noch eine eigene aufbauen kann. Ubuntu
/// ab 24.04 erlaubt `bwrap` über ein AppArmor-Profil, darin aber keine zweite.
pub fn nests() -> bool {
    static NESTS: OnceLock<bool> = OnceLock::new();
    *NESTS.get_or_init(probe_nested)
}

/// Ob die Abschottung der App die eigene des Agenten ersetzen muss.
pub(super) fn must_replace(level: Level, nests: bool) -> bool {
    level != Level::Limited && !(level == Level::Full && nests)
}

#[cfg(target_os = "linux")]
fn probe_nested() -> bool {
    const INNER: [&str; 10] = [
        "bwrap",
        "--unshare-user",
        "--unshare-pid",
        "--unshare-net",
        "--ro-bind",
        "/",
        "/",
        "--dev",
        "/dev",
        "true",
    ];
    detect() == Level::Full && bwrap_runs(&INNER)
}

#[cfg(not(target_os = "linux"))]
fn probe_nested() -> bool {
    false
}

#[cfg(target_os = "linux")]
fn bwrap_runs(program: &[&str]) -> bool {
    std::process::Command::new("bwrap")
        .args(["--unshare-pid", "--ro-bind", "/", "/", "--proc", "/proc"])
        .args(["--dev", "/dev", "--tmpfs", "/tmp", "--"])
        .args(program)
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|out| out.status.success())
}

#[cfg(target_os = "linux")]
fn probe() -> Level {
    if bwrap_runs(&["true"]) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_verschachtelbares_bubblewrap_laesst_die_eigene_sandbox_an() {
        assert!(!must_replace(Level::Full, true));
        assert!(must_replace(Level::Full, false));
        assert!(must_replace(Level::Basic, false));
        // Ohne eigene Abschottung bleibt die des Agenten der einzige Schutz.
        assert!(!must_replace(Level::Limited, false));
    }
}
