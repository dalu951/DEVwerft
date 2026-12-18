//! Aufbau der Befehlszeile je Harness. Kein Shell-Aufruf: Aufgabe und Optionen
//! gehen als getrennte Argumente an das Programm.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessKind {
    Claude,
    Qwen,
}

impl HarnessKind {
    pub const ALL: [HarnessKind; 2] = [HarnessKind::Claude, HarnessKind::Qwen];

    pub fn program(self) -> &'static str {
        match self {
            HarnessKind::Claude => "claude",
            HarnessKind::Qwen => "qwen",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HarnessKind::Claude => "Claude Code",
            HarnessKind::Qwen => "Qwen Code",
        }
    }

    pub fn ecc_target(self) -> &'static str {
        match self {
            HarnessKind::Claude => "claude",
            HarnessKind::Qwen => "qwen",
        }
    }
}

/// Wie viel der Agent ohne Rückfrage tun darf. Rückfragen gibt es im
/// Nicht-interaktiv-Modus nicht: was nicht erlaubt ist, wird abgelehnt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Autonomy {
    /// Dateien bearbeiten ja, beliebige Befehle nein.
    Careful,
    /// Der Agent arbeitet selbstständig (Claude: Auto-Modus mit Prüfung,
    /// Qwen: alles erlaubt).
    Autonomous,
    /// Nur lesen, nichts ändern: Standardmodus ohne Rückfragen, Änderungen
    /// und Befehle werden also abgelehnt.
    /// Nutzt der geführte Ablauf für die Planungsphase.
    ReadOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRequest {
    pub harness: HarnessKind,
    pub workdir: PathBuf,
    pub task: String,
    pub autonomy: Autonomy,
    /// Sitzungs-ID zum Fortsetzen eines früheren Laufs.
    #[serde(default)]
    pub resume: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessCommand {
    pub program: &'static str,
    pub args: Vec<String>,
    pub workdir: PathBuf,
}

/// Die ECC-Arbeitsweise, die jede Sitzung im Hintergrund mitbekommt. Die
/// installierten ECC-Skills und -Agenten liefern die Details; dieser Text sorgt
/// nur dafür, dass der Agent sie in der richtigen Reihenfolge nutzt.
pub const WORKFLOW_PROMPT: &str = "\
Work the way Everything Claude Code (ECC) prescribes, using its installed skills and agents when available:
1. Plan first: restate the goal, list phases, risks and acceptance criteria before editing code.
2. Search first: check the codebase and existing packages before writing new code.
3. Test-driven: write a failing test first, run it and watch it fail, then make the smallest change to pass, then refactor (tdd-workflow).
4. Review your own diff and fix every CRITICAL or HIGH finding (code-review).
5. Run the verification loop before you finish: build, lint, type check, tests, secret scan (verification-loop).
6. Follow AGENTS.md and CLAUDE.md in the repository. Never commit secrets. Do not push, merge or open pull requests unless the task asks for it.
7. End with a short summary of what changed and what the verification showed.";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("Die Aufgabe ist leer.")]
    EmptyTask,
    #[error("Der Projektordner existiert nicht: {0}")]
    MissingWorkdir(String),
    #[error("Ungültige Sitzungs-ID: {0}")]
    InvalidResume(String),
}

pub fn build_command(req: &SessionRequest) -> Result<HarnessCommand, CommandError> {
    let task = req.task.trim();
    if task.is_empty() {
        return Err(CommandError::EmptyTask);
    }
    if !req.workdir.is_dir() {
        return Err(CommandError::MissingWorkdir(
            req.workdir.display().to_string(),
        ));
    }
    if let Some(id) = &req.resume
        && !is_session_id(id)
    {
        return Err(CommandError::InvalidResume(id.clone()));
    }

    // `-p <aufgabe>` steht vorne: Der Wert direkt nach `-p` wird immer als
    // Aufgabe gelesen, auch wenn er mit `--` beginnt.
    let mut args: Vec<String> = vec!["-p".into(), task.to_string()];
    args.extend(["--output-format".into(), "stream-json".into()]);

    match req.harness {
        HarnessKind::Claude => {
            args.push("--verbose".into());
            args.extend([
                "--permission-mode".into(),
                match req.autonomy {
                    Autonomy::Careful => "acceptEdits",
                    Autonomy::Autonomous => "auto",
                    Autonomy::ReadOnly => "default",
                }
                .into(),
            ]);
            args.extend(["--permission-prompts".into(), "none".into()]);
        }
        HarnessKind::Qwen => {
            args.extend([
                "--approval-mode".into(),
                match req.autonomy {
                    Autonomy::Careful => "auto-edit",
                    Autonomy::Autonomous => "yolo",
                    Autonomy::ReadOnly => "default",
                }
                .into(),
            ]);
        }
    }

    args.extend(["--append-system-prompt".into(), WORKFLOW_PROMPT.into()]);
    if let Some(id) = &req.resume {
        args.extend(["--resume".into(), id.clone()]);
    }

    Ok(HarnessCommand {
        program: req.harness.program(),
        args,
        workdir: req.workdir.clone(),
    })
}

fn is_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}
