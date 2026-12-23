//! Aufbau der Befehlszeile je Harness. Kein Shell-Aufruf: Aufgabe und Optionen
//! gehen als getrennte Argumente an das Programm.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::stream::StreamFormat;
use crate::models::HarnessEnv;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessKind {
    Claude,
    Qwen,
    Codex,
    Kimi,
    #[serde(rename = "opencode")]
    OpenCode,
    Gemini,
}

/// Wo ECC für ein Harness liegt: im Benutzerordner (einmal für alle
/// Projekte) oder im jeweiligen Projektordner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SetupScope {
    Home,
    Project,
}

/// Wie ECC für ein Harness eingerichtet wird (ADR-0017).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SetupChannel {
    /// Geführte Installation von ECC 2.2 (`ecc install --guided --harness …`).
    Guided,
    /// ECC-Adapter (`ecc install --target …`).
    Adapter,
}

impl HarnessKind {
    pub const ALL: [HarnessKind; 6] = [
        HarnessKind::Claude,
        HarnessKind::Codex,
        HarnessKind::Kimi,
        HarnessKind::OpenCode,
        HarnessKind::Gemini,
        HarnessKind::Qwen,
    ];

    pub fn program(self) -> &'static str {
        match self {
            HarnessKind::Claude => "claude",
            HarnessKind::Qwen => "qwen",
            HarnessKind::Codex => "codex",
            HarnessKind::Kimi => "kimi",
            HarnessKind::OpenCode => "opencode",
            HarnessKind::Gemini => "gemini",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HarnessKind::Claude => "Claude Code",
            HarnessKind::Qwen => "Qwen Code",
            HarnessKind::Codex => "Codex",
            HarnessKind::Kimi => "Kimi Code",
            HarnessKind::OpenCode => "OpenCode",
            HarnessKind::Gemini => "Gemini CLI",
        }
    }

    /// Ziel-ID für `ecc-universal` (`--target` bzw. `--harness`).
    pub fn ecc_target(self) -> &'static str {
        self.program()
    }

    pub fn setup_scope(self) -> SetupScope {
        match self {
            HarnessKind::Kimi | HarnessKind::Gemini => SetupScope::Project,
            _ => SetupScope::Home,
        }
    }

    pub fn setup_channel(self) -> SetupChannel {
        match self {
            HarnessKind::Codex | HarnessKind::Kimi => SetupChannel::Guided,
            _ => SetupChannel::Adapter,
        }
    }

    /// Welche Freiheitsstufen das Harness ohne Rückfragen sicher umsetzen
    /// kann. Kimi Code kennt im Hintergrundmodus keine Einschränkungen.
    pub fn autonomy_levels(self) -> &'static [Autonomy] {
        match self {
            HarnessKind::Kimi => &[Autonomy::Autonomous],
            _ => &[Autonomy::ReadOnly, Autonomy::Careful, Autonomy::Autonomous],
        }
    }

    /// Ob das Harness Rückfragen und Freigaben live an Devwerft weitergeben
    /// kann (ADR-0026). Claude Code tut das über sein Steuerprotokoll auf
    /// stdin/stdout, die anderen lehnen im Hintergrund alles Nicht-Erlaubte ab.
    pub fn live_questions(self) -> bool {
        matches!(self, HarnessKind::Claude)
    }

    pub fn supports(self, autonomy: Autonomy) -> bool {
        self.autonomy_levels().contains(&autonomy)
    }

    /// Ausgabeformat der Ereignisse im Nicht-interaktiv-Modus.
    pub fn stream_format(self) -> StreamFormat {
        match self {
            HarnessKind::Claude | HarnessKind::Qwen => StreamFormat::Claude,
            HarnessKind::Codex => StreamFormat::Codex,
            HarnessKind::Kimi => StreamFormat::Kimi,
            HarnessKind::OpenCode => StreamFormat::OpenCode,
            HarnessKind::Gemini => StreamFormat::Gemini,
        }
    }
}

/// Wie viel der Agent ohne Rückfrage tun darf. Ohne Live-Rückfragen
/// ([`SessionRequest::ask`]) wird abgelehnt, was nicht erlaubt ist; mit ihnen
/// fragt der Agent stattdessen nach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Autonomy {
    /// Dateien bearbeiten ja, beliebige Befehle nein.
    Careful,
    /// Der Agent arbeitet selbstständig (Claude: Auto-Modus mit Prüfung,
    /// Codex: automatische Prüfung der Freigaben, Qwen/Gemini/OpenCode/Kimi:
    /// alles erlaubt).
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
    /// Rückfragen und Freigaben live beantworten statt sie abzulehnen
    /// (ADR-0026). Wirkt nur bei Harnesses mit [`HarnessKind::live_questions`].
    #[serde(default)]
    pub ask: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessCommand {
    pub harness: HarnessKind,
    pub program: &'static str,
    pub args: Vec<String>,
    pub workdir: PathBuf,
    /// Umgebung für den Prozess: Modell-Backend plus Datenschutz- und
    /// Freigabe-Einstellungen des Harness.
    pub env: HarnessEnv,
    /// Erste Zeile für stdin, wenn das Harness im Steuer-Modus läuft
    /// (Rückfragen live, ADR-0026). Dann bleibt stdin offen, bis der Lauf
    /// fertig ist; sonst ist stdin leer.
    pub stdin: Option<String>,
    /// Nur lesen: Die Abschottung sperrt dann auch das Projekt (ADR-0043).
    pub read_only: bool,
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
    #[error(
        "{harness} kann im Hintergrund nur selbstständig arbeiten. Wähle „Selbstständig“ oder einen anderen Agenten."
    )]
    UnsupportedAutonomy { harness: &'static str },
}

/// Befehl ohne eigenes Modell-Backend.
pub fn build_command(req: &SessionRequest) -> Result<HarnessCommand, CommandError> {
    build_command_with(req, &HarnessEnv::default())
}

/// Baut den Befehl für `req`. `backend` kommt aus dem gewählten
/// Modell-Profil (siehe [`crate::models::harness_env`]) und kann zusätzlich
/// Argumente (Codex) oder Konfiguration (OpenCode) mitbringen.
pub fn build_command_with(
    req: &SessionRequest,
    backend: &HarnessEnv,
) -> Result<HarnessCommand, CommandError> {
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
    if !req.harness.supports(req.autonomy) {
        return Err(CommandError::UnsupportedAutonomy {
            harness: req.harness.label(),
        });
    }

    let mut env = backend.clone();
    env.args.clear();
    let live = req.ask && req.harness.live_questions();
    let args = match req.harness {
        HarnessKind::Claude | HarnessKind::Qwen => claude_like_args(req, task, backend, live),
        HarnessKind::Codex => codex_args(req, task, backend),
        HarnessKind::Kimi => kimi_args(req, task, backend, &mut env),
        HarnessKind::OpenCode => opencode_args(req, task, backend, &mut env),
        HarnessKind::Gemini => gemini_args(req, task, backend, &mut env),
    };

    Ok(HarnessCommand {
        harness: req.harness,
        program: req.harness.program(),
        args,
        workdir: req.workdir.clone(),
        env,
        stdin: live.then(|| user_message(task)),
        read_only: req.autonomy == Autonomy::ReadOnly,
    })
}

/// Eine Nachricht des Nutzers im Stream-JSON-Format von Claude Code.
pub fn user_message(text: &str) -> String {
    json!({
        "type": "user",
        "message": { "role": "user", "content": text },
    })
    .to_string()
}

/// Claude Code und Qwen Code: `-p <aufgabe>` steht vorne, der Wert direkt
/// nach `-p` wird immer als Aufgabe gelesen, auch wenn er mit `--` beginnt.
/// Mit `live` kommt die Aufgabe über stdin, und Freigaben gehen über das
/// Steuerprotokoll an Devwerft (`--permission-prompt-tool stdio`).
fn claude_like_args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    live: bool,
) -> Vec<String> {
    let mut args: Vec<String> = if live {
        vec!["-p".into(), "--input-format".into(), "stream-json".into()]
    } else {
        vec!["-p".into(), task.to_string()]
    };
    args.extend(["--output-format".into(), "stream-json".into()]);
    if req.harness == HarnessKind::Claude {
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
        if live {
            args.extend(["--permission-prompt-tool".into(), "stdio".into()]);
            args.extend(["--permission-prompts".into(), "host".into()]);
        } else {
            args.extend(["--permission-prompts".into(), "none".into()]);
        }
    } else {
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
    args.extend(backend.args.iter().cloned());
    args.extend(["--append-system-prompt".into(), WORKFLOW_PROMPT.into()]);
    if let Some(id) = &req.resume {
        args.extend(["--resume".into(), id.clone()]);
    }
    args
}

/// Codex: `codex exec --json … [resume <id>] -- <aufgabe>`. Die Arbeitsweise
/// geht als Entwickler-Anweisung mit, die Aufgabe steht hinter `--`.
fn codex_args(req: &SessionRequest, task: &str, backend: &HarnessEnv) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "exec".into(),
        "--json".into(),
        "--skip-git-repo-check".into(),
        "--color".into(),
        "never".into(),
    ];
    match req.autonomy {
        Autonomy::ReadOnly => {
            args.extend(["--sandbox".into(), "read-only".into()]);
            args.extend(["-c".into(), "approval_policy=\"never\"".into()]);
        }
        Autonomy::Careful => {
            args.extend(["--sandbox".into(), "workspace-write".into()]);
            args.extend(["-c".into(), "approval_policy=\"never\"".into()]);
        }
        Autonomy::Autonomous => {
            args.extend(["--sandbox".into(), "workspace-write".into()]);
            args.push("--approve-for-me".into());
        }
    }
    args.extend([
        "-c".into(),
        format!("developer_instructions={}", toml_string(WORKFLOW_PROMPT)),
    ]);
    args.extend(backend.args.iter().cloned());
    if let Some(id) = &req.resume {
        args.extend(["resume".into(), id.clone()]);
    }
    args.extend(["--".into(), task.to_string()]);
    args
}

/// Schaltet die eigene Sandbox von Codex ab, wo die Abschottung der App sie
/// ersetzt (ADR-0043).
pub(super) fn without_codex_sandbox(args: &[String]) -> Vec<String> {
    let mut args = args.to_vec();
    // Nur die Option vor der Aufgabe, nie Text aus der Aufgabe selbst.
    if let Some(at) = args.iter().position(|a| a == "--sandbox" || a == "--")
        && args[at] == "--sandbox"
        && let Some(mode) = args.get_mut(at + 1)
    {
        *mode = "danger-full-access".into();
    }
    args
}

/// Kimi Code: Im Hintergrundmodus gibt es keine Freigabe-Stufen. Die
/// Arbeitsweise steht vor der Aufgabe, `--prompt=` hält beides in einem
/// Argument.
fn kimi_args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    env: &mut HarnessEnv,
) -> Vec<String> {
    env.put("KIMI_DISABLE_TELEMETRY", "1");
    env.put("KIMI_CODE_NO_AUTO_UPDATE", "1");
    let mut args = vec![
        format!("--prompt={}", with_workflow(task, req.resume.is_some())),
        "--output-format".into(),
        "stream-json".into(),
    ];
    args.extend(backend.args.iter().cloned());
    if let Some(id) = &req.resume {
        args.push(format!("--session={id}"));
    }
    args
}

/// OpenCode: `opencode run --format json … -- <aufgabe>`. Freigaben und ein
/// eigenes Modell-Backend gehen als Konfiguration über
/// `OPENCODE_CONFIG_CONTENT` mit; sie gelten nur für diesen Lauf.
fn opencode_args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    env: &mut HarnessEnv,
) -> Vec<String> {
    let mut args: Vec<String> = vec!["run".into(), "--format".into(), "json".into()];
    let permission = match req.autonomy {
        Autonomy::ReadOnly => {
            args.extend(["--agent".into(), "plan".into()]);
            Some(json!({ "edit": "deny", "bash": "deny" }))
        }
        Autonomy::Careful => Some(json!({ "edit": "allow", "bash": "deny" })),
        Autonomy::Autonomous => {
            args.push("--auto".into());
            None
        }
    };
    let mut config = backend
        .get(OPENCODE_CONFIG)
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    config["share"] = json!("disabled");
    config["autoupdate"] = json!(false);
    if let Some(permission) = permission {
        config["permission"] = permission;
    }
    env.set.retain(|(k, _)| k != OPENCODE_CONFIG);
    env.put(OPENCODE_CONFIG, &config.to_string());
    env.put("OPENCODE_DISABLE_AUTOUPDATE", "1");
    args.extend(backend.args.iter().cloned());
    if let Some(id) = &req.resume {
        args.extend(["--session".into(), id.clone()]);
    }
    args.extend(["--".into(), with_workflow(task, req.resume.is_some())]);
    args
}

/// Gemini CLI: `--prompt=` hält die Aufgabe in einem Argument, auch wenn sie
/// mit `--` beginnt. `--skip-trust` vertraut dem gewählten Projektordner nur
/// für diesen Lauf.
fn gemini_args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    env: &mut HarnessEnv,
) -> Vec<String> {
    env.put("GEMINI_TELEMETRY_ENABLED", "false");
    let mut args = vec![
        format!("--prompt={}", with_workflow(task, req.resume.is_some())),
        "--output-format".into(),
        "stream-json".into(),
        "--approval-mode".into(),
        match req.autonomy {
            Autonomy::ReadOnly => "plan",
            Autonomy::Careful => "auto_edit",
            Autonomy::Autonomous => "yolo",
        }
        .into(),
        "--skip-trust".into(),
    ];
    args.extend(backend.args.iter().cloned());
    if let Some(id) = &req.resume {
        args.extend(["--resume".into(), id.clone()]);
    }
    args
}

/// Umgebungsvariable für die Laufzeit-Konfiguration von OpenCode.
pub const OPENCODE_CONFIG: &str = "OPENCODE_CONFIG_CONTENT";

/// Harnesses ohne eigene Systemanweisung bekommen die Arbeitsweise vor die
/// erste Aufgabe einer Sitzung. Beim Fortsetzen kennt der Agent sie schon.
fn with_workflow(task: &str, resumed: bool) -> String {
    if resumed {
        task.to_string()
    } else {
        format!("{WORKFLOW_PROMPT}\n\nTask:\n{task}")
    }
}

/// TOML-Basiszeichenkette für `codex -c key=value`.
fn toml_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn is_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_sandbox_wird_nur_als_option_ersetzt() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(
            without_codex_sandbox(&args(&["exec", "--sandbox", "read-only", "--", "x"])),
            args(&["exec", "--sandbox", "danger-full-access", "--", "x"])
        );
        let task = args(&["exec", "--", "--sandbox", "x"]);
        assert_eq!(without_codex_sandbox(&task), task);
    }
}
