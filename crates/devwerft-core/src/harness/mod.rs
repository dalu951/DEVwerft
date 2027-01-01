//! Harness-Steuerung: Devwerft startet vorhandene Agenten-CLIs (ADR-0002,
//! ADR-0017, ADR-0093: Claude Code, Codex, Kimi Code, OpenCode, Gemini CLI,
//! Antigravity CLI, Qwen Code) im
//! Nicht-interaktiv-Modus, liest ihre Stream-JSON-Ausgabe und übersetzt sie in
//! einfache Ereignisse für die Oberfläche. Die ECC-Arbeitsweise läuft dabei im
//! Hintergrund mit (ADR-0008).

mod acp;
mod answer;
mod antigravity;
mod codex;
mod command;
mod dialog;
mod form;
mod harmless;
mod kimi;
mod limit;
mod opencode;
mod process;
mod retired;
mod shim;
mod stream;
mod unchecked;
mod versions;

pub use acp::AcpOrder;
pub use answer::{Answer, AnswerError, control_response};
pub use codex::CodexOrder;
pub use command::{
    Autonomy, CommandError, HarnessCommand, HarnessKind, SessionRequest, SetupChannel, SetupScope,
    WORKFLOW_PROMPT, build_command, build_command_with, user_message,
};
pub use limit::{Limit, is_limit, recognize as recognize_limit};
pub use opencode::OPENCODE_CONFIG;
pub use process::{SayError, SessionHandle, SessionProcess, StopHandle};
pub(crate) use shim::{resolve, resolve_at};
pub use stream::{
    OpenRequest, QUESTION_TOOL, Question, QuestionOption, QuotaWindow, SessionEvent, StreamFormat,
    StreamParser, Tokens, own_cost,
};
pub(crate) use stream::{shorten, tool_detail};
pub use unchecked::{CommandAccess, command_access, effective_autonomy};
pub use versions::Compat;
pub(crate) use versions::checked_package;

use serde::Serialize;

use crate::ecc::CommandRunner;
use crate::models::{ApiKind, accepted_apis};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HarnessInfo {
    pub kind: HarnessKind,
    pub label: &'static str,
    /// Ziel-ID für `ecc-universal`.
    pub target: &'static str,
    pub installed: bool,
    pub version: Option<String>,
    /// Ob die App mit dieser Version geprüft ist (ADR-0059); fehlt, wenn der
    /// Agent nicht installiert ist.
    pub compat: Option<Compat>,
    /// Freiheitsstufen, die das Harness im Hintergrund umsetzen kann.
    pub autonomy: &'static [Autonomy],
    /// APIs, die als eigenes Modell-Backend passen (leer: nur eigene Anmeldung).
    pub model_apis: &'static [ApiKind],
    /// Einrichtung im Benutzerordner oder je Projekt.
    pub setup_scope: SetupScope,
    /// Rückfragen und Freigaben live beantworten möglich (ADR-0026).
    pub live_questions: bool,
    /// Stellt auch eigene Fragen, statt nur um Freigaben zu bitten (ADR-0086).
    pub asks_questions: bool,
    /// Nimmt mitten in der Arbeit Nachrichten an (ADR-0070).
    pub steerable: bool,
}

/// Prüft, welche unterstützten Harnesses installiert sind. Die Abfragen
/// laufen parallel, weil manche CLIs für `--version` Sekunden brauchen.
pub fn detect<R: CommandRunner + Sync>(runner: &R) -> Vec<HarnessInfo> {
    let versions: Vec<Option<String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = HarnessKind::ALL
            .iter()
            .map(|kind| {
                scope.spawn(move || {
                    runner
                        .run(kind.program(), &["--version"])
                        .ok()
                        .filter(|out| out.success)
                        .map(|out| first_line(&out.stdout))
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or(None))
            .collect()
    });
    HarnessKind::ALL
        .iter()
        .zip(versions)
        .map(|(kind, version)| HarnessInfo {
            kind: *kind,
            label: kind.label(),
            target: kind.ecc_target(),
            installed: version.is_some(),
            compat: version.as_deref().map(|v| versions::compat(*kind, v)),
            autonomy: autonomy_levels(*kind, version.as_deref()),
            version: version.filter(|v| !v.is_empty()),
            model_apis: accepted_apis(*kind),
            setup_scope: kind.setup_scope(),
            live_questions: kind.live_questions(),
            asks_questions: kind.asks_questions(),
            steerable: kind.steerable(),
        })
        .collect()
}

/// Die Freiheitsstufen, die `kind` in der installierten Version umsetzt. Kimi
/// Code lässt sich erst ab 2.11 auf Lesen beschränken (ADR-0082).
pub fn autonomy_levels(kind: HarnessKind, version: Option<&str>) -> &'static [Autonomy] {
    let levels = kind.autonomy_levels();
    match version {
        Some(version)
            if kind == HarnessKind::Kimi && !versions::at_least(version, kimi::LOCKS_SINCE) =>
        {
            &levels[1..]
        }
        _ => levels,
    }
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
    fn aeltere_versionen_von_kimi_lesen_nicht_nur() {
        let levels = |version| autonomy_levels(HarnessKind::Kimi, version);
        assert_eq!(levels(Some("2.11.0")), HarnessKind::Kimi.autonomy_levels());
        assert_eq!(levels(Some("3.0.0")), HarnessKind::Kimi.autonomy_levels());
        for old in ["2.10.2", "2.11.0-canary.1", "unlesbar"] {
            assert_eq!(
                levels(Some(old)),
                [Autonomy::Careful, Autonomy::Autonomous],
                "{old}"
            );
        }
        assert_eq!(autonomy_levels(HarnessKind::Codex, Some("0.1.0")).len(), 3);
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
        assert!(claude.compat.is_some());
        assert!(claude.live_questions);
        let qwen = found.iter().find(|h| h.kind == HarnessKind::Qwen).unwrap();
        assert!(!qwen.installed);
        assert_eq!(qwen.compat, None);
        assert_eq!(qwen.target, "qwen");
        assert_eq!(found.len(), HarnessKind::ALL.len());
        let kimi = found.iter().find(|h| h.kind == HarnessKind::Kimi).unwrap();
        assert_eq!(kimi.setup_scope, SetupScope::Project);
        let gemini = found
            .iter()
            .find(|h| h.kind == HarnessKind::Gemini)
            .unwrap();
        assert!(gemini.model_apis.is_empty());
    }
}
