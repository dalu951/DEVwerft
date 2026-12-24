//! Antigravity CLI (`agy`, ADR-0093). Mit Rückfragen läuft es über ACP, sonst im
//! Hintergrundmodus. Auch dort kommt der Auftrag über stdin, damit die App nach
//! einer Ablehnung noch etwas sagen kann.
//!
//! Zwei Eigenheiten bestimmen diese Datei. Ohne Regel lehnt der
//! Hintergrundmodus ab, wofür er sonst fragen würde, und hört danach still auf.
//! Nur was eine Regel verbietet, überspringt der Agent und arbeitet weiter.
//! Deshalb bekommt jede Stufe eigene Regeln. Und die mitgegebenen Rechte
//! ersetzen die des Nutzers. Was er selbst verboten hat, steht deshalb mit darin.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::acp::AcpOrder;
use super::command::{Autonomy, HarnessCommand, SessionRequest, acp_order, folder, with_workflow};
use crate::models::HarnessEnv;

const SETTINGS: &str = "--settings";
const PERMISSIONS: &str = "toolPermission";
/// Voreinstellung: fragt vor Befehlen, Netz und MCP.
const ASKING: &str = "request-review";
/// Einstellungen, mit denen der Agent wie gewohnt nachfragt. In den übrigen
/// führt er Befehle ohne Frage aus.
const ASKS: [&str; 2] = [ASKING, "strict"];

/// Was über das Bearbeiten von Dateien hinausgeht.
const COMMANDS: [&str; 5] = [
    "command(*)",
    "unsandboxed(*)",
    "mcp(*)",
    "read_url(*)",
    "execute_url(*)",
];
const WRITES: &str = "write_file(*)";
/// Sonst hielte schon das Lesen neben dem Projekt den Lauf an.
const READS: &str = "read_file(*)";

pub(super) fn args(req: &SessionRequest, task: &str, env: &mut HarnessEnv) -> (Vec<String>, Start) {
    env.put("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    let free = req.autonomy == Autonomy::Autonomous;
    // „Nur lesen“ hält nur über Regeln, und die nimmt ACP nicht an.
    if req.ask && req.autonomy != Autonomy::ReadOnly {
        // Im Hintergrundmodus gibt es diesen Schalter nicht.
        let mut args = ["acp", "--disable-telemetry"].map(String::from).to_vec();
        if free {
            args.push("--dangerously-skip-permissions".into());
        }
        args.extend(folder("--add-dir", req));
        let mode = if free { "default" } else { "accept-edits" };
        return (args, Start::Dialog(acp_order(req, task, mode)));
    }
    // Ein gemeinsamer Dienst liefe außerhalb der Abschottung.
    let mut args = vec!["--no-server".to_string()];
    match req.autonomy {
        Autonomy::ReadOnly => {
            args.extend([SETTINGS.into(), rules(true, &Value::Null)]);
        }
        Autonomy::Careful => {
            args.extend(["--mode".into(), "accept-edits".into()]);
            args.extend([SETTINGS.into(), rules(false, &Value::Null)]);
        }
        Autonomy::Autonomous => args.push("--dangerously-skip-permissions".into()),
    }
    args.extend(folder("--add-dir", req));
    if let Some(id) = &req.resume {
        args.extend(["--conversation".into(), id.clone()]);
    }
    args.extend(["--input-format", "stream-json"].map(String::from));
    args.extend(["--output-format", "stream-json"].map(String::from));
    let task = with_workflow(task, req.resume.is_some());
    (args, Start::Message(user_message(&task)))
}

/// Wie der Auftrag zum Agenten kommt.
pub(super) enum Start {
    Dialog(AcpOrder),
    /// Erste Zeile für stdin.
    Message(String),
}

/// Eine Nachricht des Nutzers im Hintergrundmodus.
pub(super) fn user_message(text: &str) -> String {
    json!({ "event": "user", "message": { "content": text } }).to_string()
}

/// Regeln einer Stufe, ergänzt um die Verbote aus den Einstellungen des
/// Nutzers. Wofür er gefragt werden will, gilt hier als verboten.
fn rules(read_only: bool, own: &Value) -> String {
    let mut deny: Vec<&str> = COMMANDS.to_vec();
    if read_only {
        deny.push(WRITES);
    }
    for list in ["deny", "ask"] {
        let own = own["permissions"][list].as_array().into_iter().flatten();
        deny.extend(own.filter_map(Value::as_str));
    }
    json!({
        PERMISSIONS: ASKING,
        "permissions": { "allow": [READS], "ask": [], "deny": deny },
    })
    .to_string()
}

/// Ergänzt die Verbote des Nutzers, die erst beim Start bekannt sind.
pub(super) fn prepare(command: &HarnessCommand) -> Vec<String> {
    with_own_rules(
        &command.args,
        command.read_only,
        &own_settings(&command.env),
    )
}

fn with_own_rules(args: &[String], read_only: bool, own: &Value) -> Vec<String> {
    let mut args = args.to_vec();
    if let Some(at) = args.iter().position(|a| a == SETTINGS)
        && let Some(settings) = args.get_mut(at + 1)
    {
        *settings = rules(read_only, own);
    }
    args
}

/// Ob der Agent in diesem Lauf nachfragen soll, es nach den Einstellungen des
/// Nutzers aber nicht täte. Über ACP lässt sich das nicht umstellen.
pub(super) fn never_asks(command: &HarnessCommand) -> bool {
    let careful = command
        .acp
        .as_ref()
        .is_some_and(|order| order.mode == Some("accept-edits"));
    careful && !asks(&own_settings(&command.env))
}

fn asks(own: &Value) -> bool {
    match &own[PERMISSIONS] {
        Value::Null => true,
        Value::String(level) => level.is_empty() || ASKS.contains(&level.as_str()),
        _ => false,
    }
}

fn own_settings(env: &HarnessEnv) -> Value {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = env
        .get(name)
        .map(str::to_string)
        .or_else(|| std::env::var(name).ok());
    home.map(|home| PathBuf::from(home).join(".gemini/antigravity-cli/settings.json"))
        .and_then(|file| fs::read(file).ok())
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

/// Unter Linux und Windows liegt die Anmeldung sonst im Schlüsselbund, und zu dem
/// hat ein abgeschotteter Agent keinen Zugang (ADR-0043, ADR-0090).
pub(super) fn not_logged_in() -> String {
    if cfg!(target_os = "linux") {
        "Antigravity CLI ist nicht angemeldet. Führe im Terminal einmal \
         „AGY_CLI_FORCE_FILE_TOKEN_STORAGE=true agy login“ aus. Damit liegt die Anmeldung in \
         einer Datei, denn an den Schlüsselbund kommt der Agent mit dem Schutz von DEVwerft \
         nicht heran."
            .into()
    } else if cfg!(windows) {
        "Antigravity CLI ist nicht angemeldet. Führe in PowerShell einmal \
         „$env:AGY_CLI_FORCE_FILE_TOKEN_STORAGE='true'; agy login“ aus. Damit liegt die Anmeldung \
         in einer Datei, denn an den Schlüsselbund kommt der Agent mit dem Schutz von DEVwerft \
         nicht heran."
            .into()
    } else {
        "Antigravity CLI ist nicht angemeldet. Führe im Terminal einmal „agy login“ aus.".into()
    }
}

/// So meldet der Hintergrundmodus, dass niemand angemeldet ist.
pub(super) fn is_login_error(message: &str) -> bool {
    let message = message.to_lowercase();
    [
        "authentication failed or timed out",
        "authentication required",
    ]
    .iter()
    .any(|text| message.contains(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbote_des_nutzers_gelten_weiter() {
        let own = json!({
            "toolPermission": "always-proceed",
            "permissions": {
                "allow": ["command(*)"],
                "deny": ["write_file(geheim)"],
                "ask": ["write_file(wichtig)"],
            },
        });
        let careful = ["--no-server".into(), SETTINGS.into(), "{}".into()];
        let args = with_own_rules(&careful, false, &own);
        let rules: Value = serde_json::from_str(&args[2]).unwrap();
        assert_eq!(rules[PERMISSIONS], ASKING);
        assert_eq!(rules["permissions"]["allow"], json!([READS]));
        let deny = rules["permissions"]["deny"].as_array().unwrap();
        for rule in ["command(*)", "write_file(geheim)", "write_file(wichtig)"] {
            assert!(deny.contains(&json!(rule)), "{rule}");
        }
        assert!(!deny.contains(&json!(WRITES)));
        // Selbstständig gelten die Einstellungen des Nutzers unverändert.
        let free = ["--dangerously-skip-permissions".to_string()];
        assert_eq!(with_own_rules(&free, false, &own), free);
    }

    #[test]
    fn wer_alles_erlaubt_hat_wird_nicht_gefragt() {
        for (level, asked) in [
            (json!({}), true),
            (json!({ "toolPermission": "" }), true),
            (json!({ "toolPermission": "request-review" }), true),
            (json!({ "toolPermission": "strict" }), true),
            (json!({ "toolPermission": "always-proceed" }), false),
            (json!({ "toolPermission": "proceed-in-sandbox" }), false),
            (json!({ "toolPermission": "neu" }), false),
        ] {
            assert_eq!(asks(&level), asked, "{level}");
        }
    }

    #[test]
    fn fehlende_anmeldung_wird_erkannt() {
        assert!(is_login_error("authentication failed or timed out"));
        assert!(is_login_error(
            "Error: authentication required. Run 'agy' to log in."
        ));
        assert!(!is_login_error("Der Test für authentication schlägt fehl"));
        assert!(not_logged_in().contains("agy login"));
    }
}
