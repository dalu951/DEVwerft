//! Kimi Code (ADR-0082). Der Hintergrundmodus `--prompt` erlaubt alles. Fragen
//! und engere Freiheitsstufen gibt es nur über ACP.
//!
//! Der Plan-Modus von Kimi Code ist keine Schreibsperre: Ein Unteragent
//! schreibt darin trotzdem, und Befehle laufen, sobald der Nutzer sie einmal
//! dauerhaft erlaubt hat. „Nur lesen“ schaltet deshalb die Werkzeuge ab.
//!
//! Welche Werkzeuge das Modell kennt, hält Kimi Code mit dem ersten Auftrag
//! einer Unterhaltung fest. Darf ein späterer Schritt mehr, beginnt deshalb
//! eine neue, die das bisherige Gespräch mitbekommt.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use serde_json::Value;
use toml_edit::DocumentMut;

use super::acp::{AcpOrder, text_block};
use super::command::{Autonomy, HarnessCommand, SessionRequest, folder, with_workflow};
use super::opencode;
use super::shim::Program;
use super::stream::shorten;
use super::versions;
use crate::models::HarnessEnv;

/// Werkzeuge, die es in diesem Lauf nicht gibt, auch nicht für Unteragenten.
/// Kimi Code prüft das vor jedem Aufruf.
const TOOLS_OFF: &str = "KIMI_CODE_TOOLS_DISABLED";
const HOME: &str = "KIMI_CODE_HOME";

/// Erste Version, die [`TOOLS_OFF`] beachtet.
pub(super) const LOCKS_SINCE: (u64, u64, u64) = (2, 11, 0);

/// Was etwas ändert, startet oder für später vormerkt.
const CHANGES: [&str; 13] = [
    "Write",
    "Edit",
    "Bash",
    "Agent",
    "AgentSwarm",
    "CronCreate",
    "CronDelete",
    "CreateGoal",
    "UpdateGoal",
    "SetGoalBudget",
    "TaskStop",
    "ExitPlanMode",
    "mcp__*",
];
const COMMANDS: [&str; 3] = ["Bash", "CronCreate", "CronDelete"];
const QUESTION: &str = "AskUserQuestion";
/// Ohne diese Werkzeuge kann ein Schritt nicht tun, was er darf.
const NEEDED: [&str; 5] = ["Write", "Edit", "Bash", "Agent", QUESTION];
/// So viel vom bisherigen Gespräch bekommt eine neue Unterhaltung mit.
const MAX_EARLIER: usize = 60_000;
const MAX_EARLIER_PART: usize = 20_000;

pub(super) fn args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    env: &mut HarnessEnv,
) -> (Vec<String>, Option<AcpOrder>) {
    env.put("KIMI_DISABLE_TELEMETRY", "1");
    env.put("KIMI_CODE_NO_AUTO_UPDATE", "1");
    let task = with_workflow(task, req.resume.is_some());
    // Eine fortgesetzte Unterhaltung braucht womöglich eine neue, siehe [`prepare`].
    if req.autonomy != Autonomy::Autonomous || req.ask || req.resume.is_some() {
        let mut off: Vec<&str> = match req.autonomy {
            Autonomy::ReadOnly => CHANGES.to_vec(),
            // Ohne Rückfragen lehnt die App jeden Befehl ab. So versucht der
            // Agent es gar nicht erst.
            Autonomy::Careful if !req.ask => COMMANDS.to_vec(),
            Autonomy::Careful | Autonomy::Autonomous => Vec::new(),
        };
        if !req.ask {
            off.push(QUESTION);
        }
        if !off.is_empty() {
            env.put(TOOLS_OFF, &off.join(","));
        }
        let order = AcpOrder {
            harness: req.harness,
            workdir: req.workdir.clone(),
            resume: req.resume.clone(),
            reads: req.attachments.dir().map(PathBuf::from),
            // Im Modus „auto“ gäbe es keine Fragen.
            mode: Some(match req.autonomy {
                Autonomy::Autonomous => "yolo",
                Autonomy::ReadOnly | Autonomy::Careful => "default",
            }),
            prompt: vec![text_block(&task)],
            ask: req.ask,
            approve: req.ask && req.autonomy != Autonomy::ReadOnly,
            edits: false,
        };
        return (vec!["acp".into()], Some(order));
    }
    // `--prompt=` hält den ganzen Auftrag in einem Argument.
    let mut args = vec![
        format!("--prompt={task}"),
        "--output-format".into(),
        "stream-json".into(),
    ];
    args.extend(backend.args.iter().cloned());
    args.extend(folder("--add-dir", req));
    (args, None)
}

/// Stellt vor dem Start sicher, dass die Sperre wirkt und dass der Agent alle
/// Werkzeuge kennt, die er nutzen darf.
pub(super) fn prepare(
    command: &HarnessCommand,
    program: &Program,
) -> io::Result<(HarnessEnv, Option<AcpOrder>)> {
    let mut env = command.env.clone();
    let mut order = command.acp.clone();
    if command.read_only {
        let version = opencode::ask(command, program, &["--version"])?;
        if !versions::at_least(&version, LOCKS_SINCE) {
            return Err(io::Error::other(
                "Nur lesend arbeitet Kimi Code erst ab Version 2.11. Aktualisiere es mit „kimi \
                 upgrade“ oder wähle einen anderen Agenten.",
            ));
        }
    }
    // Die Variable ersetzt die Liste des Nutzers, seine Sperren gelten weiter.
    let mut locks: BTreeSet<String> = own_locks(&env).into_iter().collect();
    if let Some(off) = env.get(TOOLS_OFF).map(str::to_string) {
        locks.extend(off.split(',').map(str::to_string));
        let all: Vec<_> = locks.iter().map(String::as_str).collect();
        env.put(TOOLS_OFF, &all.join(","));
    }
    if let Some(order) = &mut order
        && let Some(id) = &order.resume
        && let Some(earlier) = home(&env).and_then(|home| Earlier::read(&home, id))
        && earlier.lacks(&locks)
    {
        order.resume = None;
        order.prompt.insert(0, text_block(&earlier.brief()));
    }
    Ok((env, order))
}

/// Eine frühere Unterhaltung, wie Kimi Code sie ablegt.
#[derive(Debug, Default)]
struct Earlier {
    /// Werkzeuge, die das Modell darin kennt.
    tools: Vec<String>,
    talk: Vec<(&'static str, String)>,
}

impl Earlier {
    fn read(home: &Path, id: &str) -> Option<Self> {
        if Path::new(id).file_name()?.to_str() != Some(id) {
            return None;
        }
        let file = fs::read_dir(home.join("sessions"))
            .ok()?
            .flatten()
            .map(|dir| dir.path().join(id).join("agents/main/wire.jsonl"))
            .find_map(|path| fs::File::open(path).ok())?;
        let mut earlier = Self::default();
        for line in BufReader::new(file).lines() {
            if let Ok(value) = serde_json::from_str(&line.ok()?) {
                earlier.add(&value);
            }
        }
        Some(earlier)
    }

    fn add(&mut self, value: &Value) {
        match value["type"].as_str() {
            Some("tools.settled") => {
                self.tools = value["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|tool| tool["name"].as_str().map(str::to_string))
                    .collect();
            }
            Some("turn.prompt" | "turn.steer") => {
                let text: Vec<_> = value["input"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|part| part["text"].as_str())
                    .collect();
                self.say("User", &text.join("\n\n"));
            }
            Some("context.append_loop_event") => {
                if value.pointer("/event/part/type").and_then(Value::as_str) == Some("text")
                    && let Some(text) = value.pointer("/event/part/text").and_then(Value::as_str)
                {
                    self.say("You", text);
                }
            }
            _ => {}
        }
    }

    fn say(&mut self, who: &'static str, text: &str) {
        if !text.trim().is_empty() {
            self.talk
                .push((who, shorten(text.trim(), MAX_EARLIER_PART)));
        }
    }

    fn lacks(&self, locks: &BTreeSet<String>) -> bool {
        // Ohne die Liste ist unbekannt, was fehlt.
        !self.tools.is_empty()
            && NEEDED
                .iter()
                .any(|tool| !locks.contains(*tool) && !self.tools.iter().any(|t| t == tool))
    }

    /// Der erste Auftrag und so viel vom Ende, wie Platz hat.
    fn brief(&self) -> String {
        let mut left = MAX_EARLIER;
        let mut kept = Vec::new();
        let first = self.talk.first().into_iter();
        for (who, text) in first.chain(self.talk.iter().skip(1).rev()) {
            let size = text.chars().count();
            if size > left {
                break;
            }
            left -= size;
            kept.push(format!("{who}: {text}"));
        }
        if let Some(latest) = kept.get_mut(1..) {
            latest.reverse();
        }
        format!(
            "This continues an earlier conversation with the same user. This is what was said, \
             oldest first. Results of tools are left out, so read files again when you need \
             them.\n<earlier>\n{}\n</earlier>",
            kept.join("\n\n")
        )
    }
}

/// Ordner, in dem Kimi Code Einstellungen und Unterhaltungen ablegt.
fn home(env: &HarnessEnv) -> Option<PathBuf> {
    let var = |name: &str| {
        env.get(name)
            .map(str::to_string)
            .or_else(|| std::env::var(name).ok())
            .filter(|value| !value.is_empty())
    };
    var(HOME).map(PathBuf::from).or_else(|| {
        let user = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
        Some(PathBuf::from(user).join(".kimi-code"))
    })
}

fn own_locks(env: &HarnessEnv) -> Vec<String> {
    if let Ok(own) = std::env::var(TOOLS_OFF) {
        return own.split(',').map(|t| t.trim().to_string()).collect();
    }
    let Some(home) = home(env) else {
        return Vec::new();
    };
    fs::read_to_string(home.join("config.toml"))
        .map(|text| disabled(&text))
        .unwrap_or_default()
}

/// `[tools] disabled` aus den Einstellungen des Nutzers.
fn disabled(config: &str) -> Vec<String> {
    let Ok(config) = config.parse::<DocumentMut>() else {
        return Vec::new();
    };
    config
        .get("tools")
        .and_then(|tools| tools.get("disabled"))
        .and_then(|list| list.as_array())
        .into_iter()
        .flatten()
        .filter_map(|tool| tool.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn eigene_sperren_des_nutzers_gelten_weiter() {
        let config = "default_model = \"k\"\n[tools]\ndisabled = [\"WebSearch\", \"FetchURL\"]\n";
        assert_eq!(disabled(config), ["WebSearch", "FetchURL"]);
        assert!(disabled("[tools]\n").is_empty());
        assert!(disabled("kein = [toml").is_empty());
    }

    fn earlier(tools: &[&str]) -> Earlier {
        let mut earlier = Earlier::default();
        let tools: Vec<_> = tools.iter().map(|name| json!({ "name": name })).collect();
        for value in [
            json!({ "type": "tools.settled", "tools": tools }),
            json!({ "type": "turn.prompt", "input": [{ "type": "text", "text": "Plane" }] }),
            json!({ "type": "context.append_loop_event", "event": { "type": "content.part",
                "part": { "type": "think", "think": "geheim" } } }),
            json!({ "type": "context.append_loop_event", "event": { "type": "content.part",
                "part": { "type": "text", "text": "Der Plan" } } }),
        ] {
            earlier.add(&value);
        }
        earlier
    }

    #[test]
    fn unterhaltung_ohne_noetige_werkzeuge_wird_erkannt() {
        let locks = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        let reader = earlier(&["Read", "Grep"]);
        assert!(reader.lacks(&locks(&["Bash", QUESTION])));
        assert!(!reader.lacks(&locks(&NEEDED)));
        assert!(!earlier(&NEEDED).lacks(&locks(&[])));
        // Ältere Fassungen halten die Liste nicht fest.
        assert!(!earlier(&[]).lacks(&locks(&[])));
    }

    #[test]
    fn neue_unterhaltung_bekommt_das_gespraech_ohne_gedanken() {
        let brief = earlier(&[]).brief();
        assert!(brief.contains("<earlier>\nUser: Plane\n\nYou: Der Plan\n</earlier>"));
        assert!(!brief.contains("geheim"));
    }

    #[test]
    fn von_langen_gespraechen_bleiben_anfang_und_ende() {
        let mut earlier = Earlier::default();
        earlier.say("User", "erster Auftrag");
        for n in 0..10 {
            earlier.say("You", &format!("Antwort {n} {}", "x".repeat(15_000)));
        }
        let brief = earlier.brief();
        assert!(brief.contains("User: erster Auftrag\n\nYou: Antwort 7"));
        assert!(brief.contains("Antwort 9") && !brief.contains("Antwort 6"));
    }

    #[test]
    fn kennung_mit_pfad_wird_nicht_gelesen() {
        assert!(Earlier::read(Path::new("/"), "../etc").is_none());
    }
}
