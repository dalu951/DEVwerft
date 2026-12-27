//! Aufbau der Befehlszeile je Harness. Kein Shell-Aufruf: Aufgabe und Optionen
//! gehen als getrennte Argumente an das Programm.

use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::acp::{AcpOrder, file_block, text_block};
use super::antigravity;
use super::codex::{self, CodexOrder};
use super::kimi;
use super::opencode;
use super::stream::StreamFormat;
use crate::attachments::{Attached, Kind, read_image};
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
    Antigravity,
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
    pub const ALL: [HarnessKind; 7] = [
        HarnessKind::Claude,
        HarnessKind::Codex,
        HarnessKind::Kimi,
        HarnessKind::OpenCode,
        HarnessKind::Gemini,
        HarnessKind::Antigravity,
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
            HarnessKind::Antigravity => "agy",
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
            HarnessKind::Antigravity => "Antigravity CLI",
        }
    }

    /// Ziel-ID für `ecc-universal` (`--target` bzw. `--harness`).
    pub fn ecc_target(self) -> &'static str {
        match self {
            HarnessKind::Antigravity => "antigravity",
            _ => self.program(),
        }
    }

    pub fn setup_scope(self) -> SetupScope {
        match self {
            HarnessKind::Kimi | HarnessKind::Gemini | HarnessKind::Antigravity => {
                SetupScope::Project
            }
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
    /// kann. Ältere Versionen können weniger, siehe [`super::autonomy_levels`].
    pub fn autonomy_levels(self) -> &'static [Autonomy] {
        &[Autonomy::ReadOnly, Autonomy::Careful, Autonomy::Autonomous]
    }

    /// Ob das Harness Rückfragen und Freigaben live an Devwerft weitergeben
    /// kann. Claude Code tut das über sein Steuerprotokoll auf stdin/stdout
    /// (ADR-0026), Codex über seinen App Server (ADR-0086), alle anderen über
    /// ACP (ADR-0082).
    pub fn live_questions(self) -> bool {
        true
    }

    /// Ob der Agent über diesen Weg auch eigene Fragen stellt. Gemini CLI
    /// schaltet sein Werkzeug dafür ab und bittet nur um Freigaben.
    pub fn asks_questions(self) -> bool {
        self != HarnessKind::Gemini
    }

    /// Ob gemeldete Kosten die ganze Unterhaltung umfassen statt nur den
    /// letzten Lauf. OpenCode zählt so, wenn es live nachfragt (ADR-0082).
    pub fn sums_cost(self, ask: bool) -> bool {
        match self {
            HarnessKind::Claude => true,
            HarnessKind::OpenCode => ask,
            _ => false,
        }
    }

    /// Ob ein Auftrag jeder Länge ankommt. Die anderen bekommen ihn als
    /// Argument, und das ist unter Windows auf rund 32.000 Zeichen begrenzt.
    pub fn long_tasks(self) -> bool {
        matches!(self, HarnessKind::Claude | HarnessKind::Antigravity)
    }

    /// Ob das Harness mitten in der Arbeit eine Nachricht annimmt und sagt,
    /// wann der Agent sie gelesen hat (ADR-0070).
    pub fn steerable(self) -> bool {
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
            HarnessKind::Antigravity => StreamFormat::Antigravity,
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
    /// Codex: Befehle in seiner Sandbox, nur im Projekt, Qwen/Gemini/OpenCode/
    /// Kimi: alles erlaubt).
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
    /// Während der Arbeit Nachrichten annehmen (ADR-0070). Setzt nur die App.
    /// Wirkt nur bei Harnesses mit [`HarnessKind::steerable`].
    #[serde(skip)]
    pub steerable: bool,
    /// Bilder und Dateien (ADR-0065). Die Pfade setzt nur die App, nie die
    /// Oberfläche.
    #[serde(skip)]
    pub attachments: Attached,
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
    /// (Rückfragen live, ADR-0026) oder seinen Auftrag nur so bekommt
    /// (ADR-0093). Dann bleibt stdin offen, bis der Lauf fertig ist; sonst ist
    /// stdin leer.
    pub stdin: Option<String>,
    /// Auftrag über das Agent Client Protocol (ADR-0082), statt ihn als
    /// Argument mitzugeben.
    pub acp: Option<AcpOrder>,
    /// Dasselbe für Codex und seinen App Server (ADR-0086).
    pub codex: Option<CodexOrder>,
    /// Der Weg ohne Rückfragen, falls das Gespräch mit dem Agenten nicht
    /// zustande kommt. Er darf nie mehr als dieser Lauf.
    pub fallback: Option<Box<HarnessCommand>>,
    /// Nur lesen: Die Abschottung sperrt dann auch das Projekt (ADR-0043).
    pub read_only: bool,
    /// Ordner mit Anhängen, die dieser Lauf lesen darf.
    pub reads: Vec<PathBuf>,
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
    #[error("Dieser Anhang lässt sich nicht lesen: {0}")]
    MissingAttachment(String),
    #[error("Ungültige Sitzungs-ID: {0}")]
    InvalidResume(String),
    #[error(
        "{harness} kann im Hintergrund nur selbstständig arbeiten. Wähle „Selbstständig“ oder einen anderen Agenten."
    )]
    UnsupportedAutonomy { harness: &'static str },
}

/// Längere Aufträge gehen nicht mehr als Argument mit (Bytes).
const LONG_TASK: usize = 20_000;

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
    let task = &*req.attachments.describe(task);
    // Bilder nimmt Claude Code nur auf diesem Weg gleich mit dem Auftrag an.
    let images = match req.harness {
        HarnessKind::Claude => image_blocks(&req.attachments)?,
        _ => Vec::new(),
    };
    let steerable = req.steerable && req.harness.steerable();
    let live_input = live && req.harness == HarnessKind::Claude;
    let long = req.harness == HarnessKind::Claude && task.len() > LONG_TASK;
    let mut stdin =
        (live_input || steerable || long || !images.is_empty()).then(|| message_with(images, task));
    let mut acp = None;
    let mut app_server = None;
    let args = match req.harness {
        HarnessKind::Qwen if live => {
            let (args, order) = qwen_acp(req, task, backend);
            acp = Some(order);
            args
        }
        HarnessKind::Claude | HarnessKind::Qwen => {
            claude_like_args(req, task, backend, live, stdin.is_some())
        }
        HarnessKind::Codex if live => {
            let (args, order) = codex::args(req, task, backend);
            app_server = Some(order);
            args
        }
        HarnessKind::Codex => codex_args(req, task, backend),
        HarnessKind::Kimi => {
            let (args, order) = kimi::args(req, task, backend, &mut env);
            acp = order;
            args
        }
        HarnessKind::OpenCode => {
            let (args, order) = opencode::args(req, task, backend, &mut env);
            acp = order;
            args
        }
        // Ohne diesen Weg lehnt Gemini CLI jede `package.json` still ab (ADR-0113).
        HarnessKind::Gemini if req.autonomy != Autonomy::ReadOnly => {
            let (args, order) = gemini_acp(req, task, backend, &mut env);
            acp = Some(order);
            args
        }
        HarnessKind::Gemini => gemini_args(req, task, backend, &mut env),
        HarnessKind::Antigravity => {
            let (args, start) = antigravity::args(req, task, &mut env);
            match start {
                antigravity::Start::Dialog(order) => acp = Some(order),
                antigravity::Start::Message(line) => stdin = Some(line),
            }
            args
        }
    };
    let fallback = if acp.is_some() || app_server.is_some() {
        without_questions(req, backend)?
    } else {
        None
    };
    // Gemini CLI arbeitet auch ohne Rückfragen über ACP. Der Ausweg ist hier
    // deshalb der Weg, auf dem es nur Baudateien auslässt.
    let plain = (live && req.harness == HarnessKind::Gemini && acp.is_some()).then(|| {
        let mut env = env.clone();
        gemini_args(req, task, backend, &mut env)
    });

    let command = HarnessCommand {
        harness: req.harness,
        program: req.harness.program(),
        args,
        workdir: req.workdir.clone(),
        env,
        stdin,
        acp,
        codex: app_server,
        fallback,
        read_only: req.autonomy == Autonomy::ReadOnly,
        reads: req
            .attachments
            .dir()
            .map(PathBuf::from)
            .into_iter()
            .collect(),
    };
    Ok(match plain {
        Some(args) => {
            let quiet = HarnessCommand {
                args,
                acp: None,
                ..command.clone()
            };
            HarnessCommand {
                fallback: Some(Box::new(quiet)),
                ..command
            }
        }
        None => command,
    })
}

/// Derselbe Auftrag auf dem Weg ohne Rückfragen, falls es ihn in dieser Stufe
/// gibt. Kimi Code spricht auch dann meist ACP, dort hülfe er nicht.
fn without_questions(
    req: &SessionRequest,
    backend: &HarnessEnv,
) -> Result<Option<Box<HarnessCommand>>, CommandError> {
    if !req.ask {
        return Ok(None);
    }
    let mut quiet = req.clone();
    quiet.ask = false;
    let command = build_command_with(&quiet, backend)?;
    Ok(command.acp.is_none().then(|| Box::new(command)))
}

/// Eine Nachricht des Nutzers im Stream-JSON-Format von Claude Code.
pub fn user_message(text: &str) -> String {
    message_with(Vec::new(), text)
}

/// Eine Nachricht mitten in der Arbeit. Unter `id` meldet Claude Code, dass
/// der Agent sie gelesen hat ([`super::SessionEvent::Heard`]).
pub(super) fn steering_message(id: &str, text: &str) -> String {
    json!({
        "type": "user",
        "uuid": id,
        "message": { "role": "user", "content": text },
    })
    .to_string()
}

/// Wie [`user_message`], mit Bildern vor dem Text.
fn message_with(mut blocks: Vec<Value>, text: &str) -> String {
    let content = if blocks.is_empty() {
        json!(text)
    } else {
        blocks.push(json!({ "type": "text", "text": text }));
        json!(blocks)
    };
    json!({
        "type": "user",
        "message": { "role": "user", "content": content },
    })
    .to_string()
}

/// Bilder als Inhaltsblöcke. Zu große verkleinert Claude Code selbst.
fn image_blocks(attached: &Attached) -> Result<Vec<Value>, CommandError> {
    attached
        .fresh(|kind| kind == Kind::Image)
        .filter_map(|path| match read_image(path) {
            Ok(image) => image.map(|(mime, bytes)| {
                Ok(json!({
                    "type": "image",
                    "source": {
                        "type": "base64",
                        "media_type": mime,
                        "data": BASE64.encode(bytes),
                    },
                }))
            }),
            Err(_) => Some(Err(CommandError::MissingAttachment(
                path.display().to_string(),
            ))),
        })
        .collect()
}

/// Claude Code und Qwen Code: `-p <aufgabe>` steht vorne, der Wert direkt
/// nach `-p` wird immer als Aufgabe gelesen, auch wenn er mit `--` beginnt.
/// Mit `stdin` kommt die Aufgabe über stdin. Mit `live` gehen außerdem
/// Freigaben über das Steuerprotokoll an Devwerft (`--permission-prompt-tool stdio`).
fn claude_like_args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    live: bool,
    stdin: bool,
) -> Vec<String> {
    let mut args: Vec<String> = if stdin {
        vec!["-p".into(), "--input-format".into(), "stream-json".into()]
    } else {
        vec!["-p".into(), with_mentions(req, task)]
    };
    args.extend(["--output-format".into(), "stream-json".into()]);
    if req.harness == HarnessKind::Claude {
        args.push("--verbose".into());
        if req.steerable {
            // Wiederholt jede Nachricht, sobald der Agent sie gelesen hat.
            args.push("--replay-user-messages".into());
        }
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
    args.extend(folder("--add-dir", req));
    args.extend(["--append-system-prompt".into(), WORKFLOW_PROMPT.into()]);
    if let Some(id) = &req.resume {
        args.extend(["--resume".into(), id.clone()]);
    }
    args
}

/// Qwen Code mit Rückfragen: `qwen --acp`. Die Arbeitsweise geht mit dem
/// ersten Auftrag mit, `--append-system-prompt` gilt hier nicht.
fn qwen_acp(req: &SessionRequest, task: &str, backend: &HarnessEnv) -> (Vec<String>, AcpOrder) {
    let mode = match req.autonomy {
        Autonomy::Careful => "auto-edit",
        Autonomy::Autonomous => "yolo",
        Autonomy::ReadOnly => "default",
    };
    let mut args: Vec<String> = vec!["--acp".into(), "--approval-mode".into(), mode.into()];
    if req.autonomy == Autonomy::ReadOnly {
        for tool in QWEN_CHANGES {
            args.extend(["--exclude-tools".into(), tool.into()]);
        }
    }
    args.extend(backend.args.iter().cloned());
    args.extend(folder("--include-directories", req));
    (args, acp_order(req, task, mode))
}

/// Werkzeuge, mit denen Qwen Code etwas ändert.
const QWEN_CHANGES: [&str; 4] = ["write_file", "edit", "notebook_edit", "run_shell_command"];

pub(super) fn acp_order(req: &SessionRequest, task: &str, mode: &'static str) -> AcpOrder {
    let mut prompt = vec![text_block(&with_workflow(task, req.resume.is_some()))];
    let files = req
        .attachments
        .fresh(|kind| matches!(kind, Kind::Image | Kind::Pdf));
    prompt.extend(files.map(file_block));
    AcpOrder {
        harness: req.harness,
        workdir: req.workdir.clone(),
        resume: req.resume.clone(),
        reads: req.attachments.dir().map(PathBuf::from),
        mode: Some(mode),
        prompt,
        ask: true,
        approve: req.autonomy != Autonomy::ReadOnly,
        edits: false,
    }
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
    // Befehle laufen in beiden Schreibstufen schon selbstständig. Nicht
    // `--approve-for-me`: Damit freigegebene Befehle laufen ohne Sandbox und
    // schreiben auch außerhalb des Projekts (ADR-0017).
    let sandbox = match req.autonomy {
        Autonomy::ReadOnly => "read-only",
        Autonomy::Careful | Autonomy::Autonomous => "workspace-write",
    };
    args.extend(["--sandbox".into(), sandbox.into()]);
    args.extend(["-c".into(), "approval_policy=\"never\"".into()]);
    args.extend([
        "-c".into(),
        format!("developer_instructions={}", toml_string(WORKFLOW_PROMPT)),
    ]);
    args.extend(backend.args.iter().cloned());
    if let Some(id) = &req.resume {
        args.extend(["resume".into(), id.clone()]);
    }
    for image in req.attachments.fresh(|kind| kind == Kind::Image) {
        args.extend(["--image".into(), image.display().to_string()]);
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
    args.extend(folder("--include-directories", req));
    args
}

/// Gemini CLI mit Schreibrecht: `gemini --acp`. Baudateien wie `package.json`
/// ändert es nur mit Erlaubnis, auch in „yolo“. Wo niemand gefragt wird, gibt
/// die App sie für Dateien im Projekt und lehnt alles andere ab.
fn gemini_acp(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    env: &mut HarnessEnv,
) -> (Vec<String>, AcpOrder) {
    env.put("GEMINI_TELEMETRY_ENABLED", "false");
    let mut args: Vec<String> = vec!["--acp".into(), "--skip-trust".into()];
    args.extend(backend.args.iter().cloned());
    args.extend(folder("--include-directories", req));
    let asks = req.ask && req.autonomy == Autonomy::Careful;
    let mode = match req.autonomy {
        Autonomy::Autonomous => "yolo",
        Autonomy::ReadOnly | Autonomy::Careful => "autoEdit",
    };
    let order = AcpOrder {
        ask: asks,
        approve: asks,
        edits: !asks,
        ..acp_order(req, task, mode)
    };
    (args, order)
}

/// Gibt dem Agenten den Ordner mit den Anhängen frei. Sonst lehnt er schon das
/// Lesen außerhalb des Projekts ab.
pub(super) fn folder(option: &str, req: &SessionRequest) -> Vec<String> {
    match req.attachments.dir() {
        Some(dir) => vec![option.into(), dir.display().to_string()],
        None => Vec::new(),
    }
}

/// Qwen Code schickt Dateien gleich mit, die als `@pfad` im Auftrag stehen.
/// Unter Windows kennt es keine Schreibweise für Leerzeichen; dort bleibt es
/// dann beim Pfad, den der Agent selbst öffnet.
fn with_mentions(req: &SessionRequest, task: &str) -> String {
    let mut text = task.to_string();
    if req.harness != HarnessKind::Qwen {
        return text;
    }
    for path in req
        .attachments
        .fresh(|kind| matches!(kind, Kind::Image | Kind::Pdf))
    {
        let path = path.display().to_string();
        let special = |c: char| c.is_whitespace() || " ()[]{};|*?$`'\"#&<>!~,".contains(c);
        if !cfg!(windows) {
            text.push_str("\n@");
            for c in path.chars() {
                if special(c) || c == '\\' {
                    text.push('\\');
                }
                text.push(c);
            }
        } else if !path.contains(special) {
            text.push_str(&format!("\n@{path}"));
        }
    }
    text
}

/// Harnesses ohne eigene Systemanweisung bekommen die Arbeitsweise vor die
/// erste Aufgabe einer Sitzung. Beim Fortsetzen kennt der Agent sie schon.
pub(super) fn with_workflow(task: &str, resumed: bool) -> String {
    if resumed {
        task.to_string()
    } else {
        format!("{WORKFLOW_PROMPT}\n\nTask:\n{task}")
    }
}

/// TOML-Basiszeichenkette für `codex -c key=value`.
pub(super) fn toml_string(text: &str) -> String {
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
