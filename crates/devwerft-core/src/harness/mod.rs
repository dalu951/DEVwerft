//! Harness-Steuerung: Devwerft startet vorhandene Agenten-CLIs (ADR-0002) im
//! Nicht-interaktiv-Modus, liest ihre Stream-JSON-Ausgabe und übersetzt sie in
//! einfache Ereignisse für die Oberfläche. Die ECC-Arbeitsweise läuft dabei im
//! Hintergrund mit (ADR-0008).

mod command;
mod process;
mod stream;

pub use command::{
    Autonomy, HarnessCommand, HarnessKind, SessionRequest, WORKFLOW_PROMPT, build_command,
};
pub use process::{SessionProcess, StopHandle};
pub use stream::{SessionEvent, StreamParser};

use serde::Serialize;

use crate::ecc::CommandRunner;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HarnessInfo {
    pub kind: HarnessKind,
    pub label: &'static str,
    /// Ziel-ID für `ecc-universal`.
    pub target: &'static str,
    pub installed: bool,
    pub version: Option<String>,
}

/// Prüft, welche unterstützten Harnesses installiert sind.
pub fn detect<R: CommandRunner>(runner: &R) -> Vec<HarnessInfo> {
    HarnessKind::ALL
        .iter()
        .map(|kind| {
            let version = runner
                .run(kind.program(), &["--version"])
                .ok()
                .filter(|out| out.success)
                .map(|out| first_line(&out.stdout));
            HarnessInfo {
                kind: *kind,
                label: kind.label(),
                target: kind.ecc_target(),
                installed: version.is_some(),
                version: version.filter(|v| !v.is_empty()),
            }
        })
        .collect()
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecc::{CommandOutput, RunError};

    struct Runner;
    impl CommandRunner for Runner {
        fn run(&self, program: &str, _args: &[&str]) -> Result<CommandOutput, RunError> {
            match program {
                "claude" => Ok(CommandOutput {
                    success: true,
                    stdout: "2.1.350 (Claude Code)\n".into(),
                    stderr: String::new(),
                }),
                _ => Err(RunError::NotFound(program.into())),
            }
        }
    }

    #[test]
    fn erkennt_installierte_harnesses_mit_version() {
        let found = detect(&Runner);
        let claude = found
            .iter()
            .find(|h| h.kind == HarnessKind::Claude)
            .unwrap();
        assert!(claude.installed);
        assert_eq!(claude.version.as_deref(), Some("2.1.350 (Claude Code)"));
        let qwen = found.iter().find(|h| h.kind == HarnessKind::Qwen).unwrap();
        assert!(!qwen.installed);
        assert_eq!(qwen.target, "qwen");
    }
}
