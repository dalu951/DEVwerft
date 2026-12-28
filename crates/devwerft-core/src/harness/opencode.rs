//! OpenCode 1 und 2 (ADR-0048). Beide heißen `opencode`, setzen Rechte aber
//! verschieden um. Der Befehl entsteht ohne Kenntnis der Version;
//! [`prepare`] passt ihn direkt vor dem Start an.

use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tempfile::NamedTempFile;

use super::acp::{AcpOrder, file_block, text_block};
use super::command::{Autonomy, HarnessCommand, SessionRequest, with_workflow};
use super::shim::Program;
use crate::attachments::Kind;
use crate::models::HarnessEnv;
use crate::sandbox::{self, Job, Reach};

/// Umgebungsvariable für die Laufzeit-Konfiguration von OpenCode.
pub const OPENCODE_CONFIG: &str = "OPENCODE_CONFIG_CONTENT";

/// Konfigurationsdatei, die zwischen den Einstellungen des Nutzers und denen
/// des Projekts steht.
const CONFIG_FILE: &str = "OPENCODE_CONFIG";

/// Version 1 hält diesen Ordner für das Projekt, nicht den, in dem sie läuft.
/// Geerbt wäre es der, aus dem die App gestartet wurde.
const PWD: &str = "PWD";

/// Agenten, die OpenCode mitbringt und die Werkzeuge nutzen.
const BUILT_IN: [&str; 4] = ["build", "plan", "general", "explore"];

/// In „Vorsichtig“ nie zu ändern: Hier entstünde Code, den Git oder OpenCode
/// später ohne Rückfrage ausführt. `node_modules` und `.git` durchsucht
/// [`outward_links`] außerdem nicht nach Verweisen.
const PROTECTED: [&str; 8] = [
    ".git/*",
    "*/.git/*",
    ".opencode/*",
    "*/.opencode/*",
    "opencode.json*",
    "*/opencode.json*",
    "node_modules/*",
    "*/node_modules/*",
];

/// So lang darf die Konfiguration in der Umgebung werden. Windows erlaubt
/// 32.767 Zeichen je Variable, Linux 128 KiB.
const MAX_CONFIG: usize = 30_000;

/// Zugang zum Dienst, den Version 1 für ACP auf diesem Rechner öffnet.
const SERVER_PASSWORD: &str = "OPENCODE_SERVER_PASSWORD";

/// `opencode run --format json … -- <aufgabe>`, mit Rückfragen `opencode acp`
/// (ADR-0082). Freigaben und ein eigenes
/// Modell-Backend gehen als Konfiguration über `OPENCODE_CONFIG_CONTENT` mit;
/// sie gelten nur für diesen Lauf.
pub(super) fn args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
    env: &mut HarnessEnv,
) -> (Vec<String>, Option<AcpOrder>) {
    let edit = match req.autonomy {
        Autonomy::ReadOnly => Some("deny"),
        Autonomy::Careful => Some("allow"),
        Autonomy::Autonomous => None,
    };
    let approve = req.ask && req.autonomy != Autonomy::ReadOnly;
    let mut config = backend
        .get(OPENCODE_CONFIG)
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    config["share"] = json!("disabled");
    config["autoupdate"] = json!(false);
    if let Some(edit) = edit {
        // Version 1 fragt bei fremden Ordnern nach, Version 2 erlaubt sie.
        let other = if approve { "ask" } else { "deny" };
        config["permission"] = json!({ "edit": edit, "bash": other, "external_directory": other });
    }
    if req.ask {
        // Sonst endet Version 1 nach der ersten Ablehnung.
        config["experimental"]["continue_loop_on_deny"] = json!(true);
    }
    env.put(OPENCODE_CONFIG, &config.to_string());
    env.put("OPENCODE_DISABLE_AUTOUPDATE", "1");
    // Zugang zum gemeinsamen Dienst des Nutzers; der Lauf hat seinen eigenen.
    for name in ["OPENCODE_PASSWORD", SERVER_PASSWORD] {
        env.remove.push(name.into());
    }
    let task = with_workflow(task, req.resume.is_some());
    let files = req.attachments.fresh(|kind| kind != Kind::Other);
    if req.ask {
        let mut prompt = vec![text_block(&task)];
        prompt.extend(files.map(file_block));
        let order = AcpOrder {
            harness: req.harness,
            workdir: req.workdir.clone(),
            resume: req.resume.clone(),
            reads: req.attachments.dir().map(PathBuf::from),
            mode: (req.autonomy == Autonomy::ReadOnly).then_some("plan"),
            prompt,
            ask: true,
            approve,
            edits: false,
        };
        return (vec!["acp".into()], Some(order));
    }
    let mut args: Vec<String> = vec!["run".into(), "--format".into(), "json".into()];
    match req.autonomy {
        Autonomy::ReadOnly => args.extend(["--agent".into(), "plan".into()]),
        Autonomy::Careful => {}
        Autonomy::Autonomous => args.push("--auto".into()),
    }
    args.extend(backend.args.iter().cloned());
    if let Some(id) = &req.resume {
        args.extend(["--session".into(), id.clone()]);
    }
    for file in files {
        args.extend(["--file".into(), file.display().to_string()]);
    }
    args.extend(["--".into(), task]);
    (args, None)
}

const ANSWER_LIMIT: Duration = Duration::from_secs(60);

/// Was [`prepare`] für den Start ergibt.
pub(super) struct Launch {
    pub args: Vec<String>,
    pub env: HarnessEnv,
    /// Richtlinien für Version 2. OpenCode liest sie auch während des Laufs
    /// neu ein, die Datei muss also so lange bestehen.
    pub policies: Option<NamedTempFile>,
}

/// Passt Argumente und Umgebung an die installierte Version an.
pub(super) fn prepare(command: &HarnessCommand, program: &Program) -> io::Result<Launch> {
    let first = is_first_generation(&ask(command, program, &["--version"])?);
    let mut args = command.args.clone();
    let mut env = command.env.clone();
    env.put(PWD, &command.workdir.display().to_string());
    let live = command.acp.is_some();
    if live && first {
        // Der Dienst ist für andere Programme auf diesem Rechner erreichbar.
        env.put(SERVER_PASSWORD, &crate::history::message_id());
    }
    if !first && !live {
        // Sonst übernimmt ein schon laufender Dienst des Nutzers den Auftrag:
        // außerhalb der Abschottung, mit seinem Modell und ohne unsere Regeln.
        // Mit ACP startet Version 2 immer einen eigenen.
        args.insert(1, "--standalone".into());
    }
    let mut config: Value = env
        .get(OPENCODE_CONFIG)
        .and_then(|raw| serde_json::from_str(raw).ok())
        .unwrap_or_else(|| json!({}));
    if config.get("permission").is_none() {
        if live && first {
            config["permission"] = json!({ "task": "deny" });
            env.put(OPENCODE_CONFIG, &config.to_string());
        }
        return Ok(Launch {
            args,
            env,
            policies: None,
        });
    }
    let everything = vec!["*".to_string()];
    let locked = |links: Vec<String>| {
        let mut paths: Vec<String> = PROTECTED.map(String::from).to_vec();
        paths.extend(links);
        paths
    };
    let mut policies = None;
    if first {
        let known = ask(command, program, &["debug", "config"]).unwrap_or_default();
        let mut choices = Vec::new();
        if !command.read_only {
            let links = outward_links(&command.workdir);
            choices.push(locked(patterns(&links, false)));
            choices.push(locked(patterns(&links, true)));
        }
        choices.push(everything);
        let first = First {
            other: match live && !command.read_only {
                true => "ask",
                false => "deny",
            },
            alone: live,
        };
        env.put(OPENCODE_CONFIG, &fitting(&config, &known, &choices, &first));
    } else {
        let paths = if command.read_only {
            everything
        } else {
            locked(patterns(&outward_links(&command.workdir), false))
        };
        let mut denied = vec!["external_directory:*", "shell:*"];
        if live && !command.read_only {
            // Richtlinien können nur verbieten, nicht nachfragen. Ohne die
            // Namen aller Agenten bleiben Befehle deshalb verboten.
            let agents = ask(command, program, &["--standalone", "debug", "agents"]);
            if let Some(asking) = agents.ok().and_then(|agents| ask_second(&config, &agents)) {
                env.put(OPENCODE_CONFIG, &asking);
                denied.clear();
            }
        }
        let mut file = tempfile::Builder::new()
            .prefix("devwerft-opencode-")
            .suffix(".json")
            .tempfile()?;
        file.write_all(rules_second(&denied, &paths).to_string().as_bytes())?;
        env.put(CONFIG_FILE, &file.path().display().to_string());
        policies = Some(file);
    }
    Ok(Launch {
        args,
        env,
        policies,
    })
}

/// Startet `program` abgeschottet für eine kurze Auskunft.
pub(super) fn ask(
    command: &HarnessCommand,
    program: &Program,
    args: &[&str],
) -> io::Result<String> {
    let args = program.args(args.iter().map(|a| a.to_string()));
    let reach = Reach {
        model: command.env.endpoint.as_deref(),
        serves: false,
    };
    let job = Job {
        program: &program.name,
        args: &args,
        workdir: &command.workdir,
        harness: Some(command.harness),
        read_only: command.read_only,
        fenced: false,
        reads: &[],
    };
    let mut child = sandbox::command_reaching(&job, reach)?;
    for name in &command.env.remove {
        child.env_remove(name);
    }
    child.envs(command.env.set.iter().map(|(k, v)| (k, v)));
    child.env(PWD, &command.workdir);
    answer(child, ANSWER_LIMIT)
}

/// Wer nicht antwortet, hielte sonst den ganzen Lauf auf, noch bevor es etwas
/// zum Anhalten gibt (ADR-0050).
fn answer(command: Command, limit: Duration) -> io::Result<String> {
    let done = sandbox::finish(command, None, limit, &AtomicBool::new(false))?;
    if done.stopped.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Der Agent antwortet nicht.",
        ));
    }
    Ok(done.stdout)
}

/// Nur eine sicher erkannte Version 1. Alles andere gilt als Version 2: Eine
/// verkannte Version 1 lehnt `--standalone` ab, statt ungeschützt zu laufen.
fn is_first_generation(version: &str) -> bool {
    version
        .split_whitespace()
        .last()
        .is_some_and(|v| v.trim_start_matches('v').starts_with("1."))
}

/// Die längste Folge von `*`, damit unsere Einträge auch dann neu sind, wenn
/// ein Projekt solche Namen schon benutzt.
fn longest_stars(text: &str) -> usize {
    text.split(|c| c != '*').map(str::len).max().unwrap_or(0)
}

fn agent_names(config: &str) -> Option<Vec<String>> {
    let config: Value = serde_json::from_str(config).ok()?;
    let agents = config.as_object()?.get("agent").and_then(Value::as_object);
    Some(agents.map_or_else(Vec::new, |a| a.keys().cloned().collect()))
}

/// Wie Version 1 außerhalb des Bearbeitens arbeitet.
struct First {
    /// Regel für Befehle und Zugriffe neben dem Projekt.
    other: &'static str,
    /// Ohne Unteragenten. Mit ACP gibt Version 1 deren Anfragen nicht weiter,
    /// und der Lauf wartete für immer.
    alone: bool,
}

/// Die erste Auswahl an Sperren, die in die Umgebung passt. Die letzte sperrt
/// das Bearbeiten ganz und ist die kürzeste.
fn fitting(config: &Value, known: &str, choices: &[Vec<String>], how: &First) -> String {
    let mut text = String::new();
    for paths in choices {
        let mut config = config.clone();
        lock_first(&mut config, known, paths, how);
        text = config.to_string();
        if text.len() <= MAX_CONFIG {
            break;
        }
    }
    text
}

/// Version 1: Regeln eines Agenten gelten vor den allgemeinen, und die letzte
/// passende gewinnt. Das Projekt kann eigene mitbringen, deshalb bekommt jeder
/// Agent die Sperren ans Ende. `bash**` passt auf dieselbe Aktion wie `bash`,
/// ist aber ein neuer Eintrag und landet damit hinter allen vorhandenen.
/// `known` ist die Ausgabe von `debug config`.
fn lock_first(config: &mut Value, known: &str, locked: &[String], how: &First) {
    let agents = agent_names(known);
    let stars = "*".repeat(longest_stars(known).max(1) + 1);
    let edit = if locked == ["*"] {
        json!("deny")
    } else {
        locked
            .iter()
            .map(|path| (path.clone(), json!("deny")))
            .collect::<Map<_, _>>()
            .into()
    };
    let mut rules = json!({
        format!("external_directory{stars}"): how.other,
        format!("bash{stars}"): how.other,
        format!("edit{stars}"): edit,
    });
    if how.alone {
        rules[format!("task{stars}")] = json!("deny");
    }
    if agents.is_none() {
        // Unbekannte Agenten ließen sich nicht sperren.
        rules[format!("task{stars}")] = json!("deny");
        config["default_agent"] = json!("build");
    }
    let named = agents.iter().flatten().map(String::as_str);
    for name in BUILT_IN.into_iter().chain(named) {
        config["agent"][name]["permission"] = rules.clone();
    }
}

/// Version 2: Richtlinien gelten nach allen Regeln und Freigaben, für jeden
/// Agenten. Dabei schlägt die Datei aus [`CONFIG_FILE`] das Projekt; in
/// [`OPENCODE_CONFIG`] wäre es umgekehrt.
fn rules_second(denied: &[&str], locked: &[String]) -> Value {
    let edits = locked.iter().map(|path| format!("edit:{path}"));
    let policies: Vec<Value> = denied
        .iter()
        .map(|resource| resource.to_string())
        .chain(edits)
        .map(|resource| json!({ "action": "tool.use", "resource": resource, "effect": "deny" }))
        .collect();
    json!({ "policies": policies })
}

/// Version 2 mit Rückfragen: Jeder Agent bekommt die Nachfrage ans Ende seiner
/// Regeln, damit das Projekt sie nicht abstellt (siehe [`lock_first`]).
/// `agents` ist die Ausgabe von `debug agents`.
fn ask_second(config: &Value, agents: &str) -> Option<String> {
    let known: Vec<Value> = serde_json::from_str(agents).ok()?;
    let stars = "*".repeat(longest_stars(agents).max(1) + 1);
    let rules = json!({
        format!("external_directory{stars}"): "ask",
        format!("shell{stars}"): "ask",
    });
    let mut config = config.clone();
    let named = known.iter().map(|agent| agent["id"].as_str());
    for name in BUILT_IN.into_iter().map(Some).chain(named) {
        config["agent"][name?]["permission"] = rules.clone();
    }
    let text = config.to_string();
    (!known.is_empty() && text.len() <= MAX_CONFIG).then_some(text)
}

/// Verweise eines Projekts, die zu sperren sind.
#[derive(Default)]
struct Links {
    root: PathBuf,
    workdir: PathBuf,
    paths: Vec<PathBuf>,
}

/// Symbolische Verweise, wenn mindestens einer aus dem Projekt hinausführt. OpenCode
/// prüft nur den Pfad im Projekt, nicht das Ziel. Gibt es einen solchen
/// Verweis, zählen alle: Auch einer nach innen kann über ihn hinausführen.
fn outward_links(workdir: &Path) -> Links {
    let Ok(workdir) = workdir.canonicalize() else {
        return Links::default();
    };
    // Wie OpenCode: Zum Projekt gehört das ganze Repository.
    let root = workdir
        .ancestors()
        .find(|dir| dir.join(".git").symlink_metadata().is_ok())
        .unwrap_or(&workdir)
        .to_path_buf();
    let mut links = Vec::new();
    let mut open = vec![root.clone()];
    while let Some(dir) = open.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            if kind.is_symlink() {
                links.push(entry.path());
            } else if kind.is_dir() && name != ".git" && name != "node_modules" {
                open.push(entry.path());
            }
        }
    }
    let leaves = |link: &PathBuf| !link.canonicalize().is_ok_and(|to| to.starts_with(&root));
    if !links.iter().any(leaves) {
        links.clear();
    }
    Links {
        root,
        workdir,
        paths: links,
    }
}

/// Muster zum Sperren der Verweise. `coarse` sperrt stattdessen den ganzen
/// Ordner direkt unter dem Projekt, in dem einer liegt.
fn patterns(links: &Links, coarse: bool) -> Vec<String> {
    let top = |link: &PathBuf| {
        let first = link.strip_prefix(&links.root).ok()?.iter().next()?;
        Some(links.root.join(first))
    };
    let mut patterns: Vec<String> = links
        .paths
        .iter()
        .map(|link| top(link).filter(|_| coarse).unwrap_or_else(|| link.clone()))
        .flat_map(|link| names(&link, &links.root, &links.workdir))
        .flat_map(|name| [format!("{name}/*"), name])
        .collect();
    patterns.sort();
    patterns.dedup();
    patterns
}

/// Wie OpenCode `path` in einer Regel nennt: relativ zum Repository, relativ
/// zum Arbeitsordner oder, ohne Git, ab der Wurzel des Laufwerks.
fn names(path: &Path, root: &Path, workdir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(inside) = path.strip_prefix(root) {
        names.push(slashes(inside));
    }
    let shared = workdir
        .ancestors()
        .find(|dir| path.starts_with(dir))
        .unwrap_or(root);
    if let (Ok(up), Ok(down)) = (workdir.strip_prefix(shared), path.strip_prefix(shared)) {
        names.push("../".repeat(up.components().count()) + &slashes(down));
    }
    names.push(slashes(path));
    names
}

fn slashes(path: &Path) -> String {
    path.components()
        .filter_map(|part| match part {
            // `\` gilt in Mustern als Trennzeichen, `?` passt auf jedes Zeichen.
            Component::Normal(name) => Some(name.to_string_lossy().replace('\\', "?")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DENY: First = First {
        other: "deny",
        alone: false,
    };

    #[cfg(unix)]
    #[test]
    fn wartet_nicht_ewig_auf_eine_antwort() {
        let mut command = Command::new("sh");
        command.args(["-c", "while :; do sleep 1; done"]);
        let err = answer(command, Duration::from_millis(200)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn erkennt_die_version() {
        for (text, first) in [
            ("1.19.6\n", true),
            ("v1.2.3", true),
            ("opencode v1.20.0", true),
            ("opencode v2.6.7\n", false),
            ("10.0.0", false),
            ("0.0.0-beta-17823", false),
            ("", false),
        ] {
            assert_eq!(is_first_generation(text), first, "{text}");
        }
    }

    #[test]
    fn sperren_stehen_hinter_gleichnamigen_des_projekts() {
        let mut config = json!({});
        let known = r#"{"agent":{"build":{"permission":{"bash***":"allow"}}}}"#;
        lock_first(&mut config, known, &["*".to_string()], &DENY);
        let rules = &config["agent"]["build"]["permission"];
        assert_eq!(rules["bash****"], "deny");
        assert!(rules.get("task****").is_none());
    }

    #[test]
    fn rueckfragen_stehen_hinter_den_regeln_des_projekts() {
        let agents = r#"[{"id":"boss","permissions":[{"action":"sh**"}]},{"id":"build"}]"#;
        let config = json!({ "agent": { "boss": { "model": "x" } }, "model": "m" });
        let config: Value = serde_json::from_str(&ask_second(&config, agents).unwrap()).unwrap();
        for name in ["boss", "build", "plan"] {
            let rules = &config["agent"][name]["permission"];
            assert_eq!(rules["shell***"], "ask", "{name}");
            assert_eq!(rules["external_directory***"], "ask", "{name}");
        }
        assert_eq!(config["model"], "m");
        for unknown in ["", "[]", "{}", r#"[{"name":"ohne id"}]"#] {
            assert_eq!(ask_second(&json!({}), unknown), None, "{unknown}");
        }
    }

    #[test]
    fn nennt_pfade_wie_opencode() {
        let names = names(
            Path::new("/repo/a/link"),
            Path::new("/repo"),
            Path::new("/repo/b/c"),
        );
        assert_eq!(names, ["a/link", "../../a/link", "repo/a/link"]);
    }

    #[test]
    fn zu_viele_sperren_werden_groeber_statt_zu_lang() {
        let links = Links {
            root: "/p".into(),
            workdir: "/p".into(),
            paths: (0..500).map(|i| format!("/p/tief/{i}").into()).collect(),
        };
        let choices = [
            patterns(&links, false),
            patterns(&links, true),
            vec!["*".to_string()],
        ];
        let edit = |text: &str| {
            let config: Value = serde_json::from_str(text).unwrap();
            config["agent"]["build"]["permission"]["edit**"].clone()
        };
        let text = fitting(&json!({}), "{}", &choices, &DENY);
        assert!(text.len() <= MAX_CONFIG);
        assert_eq!(edit(&text)["tief/*"], "deny");

        let agents: Map<_, _> = (0..240).map(|i| (format!("a{i}"), json!({}))).collect();
        let known = json!({ "agent": agents }).to_string();
        let text = fitting(&json!({}), &known, &choices, &DENY);
        assert!(text.len() <= MAX_CONFIG);
        assert_eq!(edit(&text), "deny");
    }
}
