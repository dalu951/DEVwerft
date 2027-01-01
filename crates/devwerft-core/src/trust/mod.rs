//! Vertrauensprüfung vor jedem Agentenstart (ADR-0051).
//!
//! Projekte können Teile mitbringen, die Agenten von selbst laden oder
//! ausführen: Hooks, MCP-Server, Plugins, Skills. Dieses Modul findet sie,
//! merkt sich nach der Freigabe durch den Menschen ihren Fingerabdruck und hält
//! jeden Start an, solange etwas Neues oder Geändertes nicht freigegeben ist.
//!
//! Die App ruft einmal [`configure`] auf; danach fragt jeder Start einer
//! [`crate::harness::SessionProcess`] hier nach.

mod commands;
mod scan;
mod store;

use std::path::{Path, PathBuf};
use std::sync::RwLock;

pub use scan::{Part, PartKind};
pub use store::{Detail, OpenPart, Report, Seen, Trust, TrustError};

/// Das Projekt enthält Teile, die noch niemand freigegeben hat.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", blocked(.files))]
pub struct Untrusted {
    pub project: PathBuf,
    pub files: Vec<String>,
}

fn blocked(files: &[String]) -> String {
    let mut names = files.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if files.len() > 3 {
        names.push_str(&format!(" und {} weitere", files.len() - 3));
    }
    format!(
        "Der Agent startet nicht, weil das Projekt Neues enthält, das er von selbst ausführen \
         könnte: {names}. Sieh es dir in der Übersicht des Projekts an und gib es frei."
    )
}

static ACTIVE: RwLock<Option<Trust>> = RwLock::new(None);

/// Schaltet die Prüfung für die ganze App ein. Ohne diesen Aufruf (Tests,
/// Werkzeuge) starten Agenten ohne Nachfrage.
pub fn configure(trust: Trust) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(trust);
}

fn active() -> Option<Trust> {
    ACTIVE.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Darf in `workdir` ein Agent starten?
pub fn check(workdir: &Path) -> Result<(), Untrusted> {
    active().map_or(Ok(()), |trust| trust.check(workdir))
}

/// Führt `change` aus, eine Änderung, die der Mensch gerade in der App
/// veranlasst hat (z. B. einen MCP-Server eintragen), und gibt frei, was
/// dadurch entstanden ist. Was vorher schon offen war, bleibt offen.
/// Wenn die Zielpfade bekannt sind, bitte [`keep_paths`] bevorzugen.
pub fn keep<T>(workdir: Option<&Path>, change: impl FnOnce() -> T) -> T {
    match (active(), workdir) {
        (Some(trust), Some(dir)) => trust.keep(dir, change),
        _ => change(),
    }
}

/// Wie [`keep`], beschränkt die automatische Freigabe jedoch auf `allowed`
/// (relative Dateipfade oder Ordnerpräfixe mit abschließendem `/`).
pub fn keep_paths<T>(workdir: Option<&Path>, allowed: &[&str], change: impl FnOnce() -> T) -> T {
    match (active(), workdir) {
        (Some(trust), Some(dir)) => trust.keep_paths(dir, allowed, change),
        _ => change(),
    }
}

/// Übernimmt nur exakt die `(path, hash)`-Freigaben aus `from`, die auch in
/// `to` unverändert vorliegen.
pub fn carry_over(from: &Path, to: &Path) {
    if let Some(trust) = active() {
        trust.carry_over(from, to);
    }
}
