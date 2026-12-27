//! Verträglichkeitswächter (ADR-0059): Lässt einen Agenten so arbeiten, wie die
//! App ihn startet, und vergleicht, was ankommt, mit dem, worauf sie sich
//! verlässt. Das Modell ist nachgebaut, es kostet nichts und braucht keine
//! Anmeldung.

pub mod model;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use devwerft_core::ecc::{CommandOutput, CommandRunner, RunError, SystemRunner};
use devwerft_core::harness::{
    Answer, Autonomy, HarnessKind, SessionEvent, SessionProcess, SessionRequest, autonomy_levels,
    build_command_with,
};
use devwerft_core::history::message_id;
use devwerft_core::mcp::{
    ConfigFiles, McpScope, McpServer, Transport, overview, remove_server, write_server,
};
use devwerft_core::models::{ApiKind, HarnessEnv, ModelProfile, accepted_apis, harness_env};
use devwerft_core::sandbox::{Fence, fence};
use serde_json::json;

use model::{
    DONE, FIRST, HELPER, INPUT_TOKENS, OUTPUT_TOKENS, OWN_ANSWER, QUESTION, REMEMBERS, SECOND,
    Script, Seen, Step,
};

/// Womit Kimi Code in „Nur lesen“ arbeiten darf. Kommt in einer neuen Version ein
/// Werkzeug dazu, das etwas ändert, muss es auf die Sperrliste (ADR-0082).
const KIMI_READS: [&str; 13] = [
    "AskUserQuestion",
    "CronList",
    "EnterPlanMode",
    "FetchURL",
    "GetGoal",
    "Glob",
    "Grep",
    "Read",
    "ReadMediaFile",
    "Skill",
    "TaskList",
    "TaskOutput",
    "TodoList",
];

pub struct Watch {
    pub harness: HarnessKind,
    /// Programm des Agenten: Name im Suchpfad oder ganzer Pfad.
    pub program: &'static str,
    /// Leerer Ordner für Projekt und Nachbarordner.
    pub place: PathBuf,
    /// Benutzerordner, den der Agent sieht.
    pub home: PathBuf,
    /// Die Abschottung der App läuft mit. Dann darf keine Stufe das Projekt
    /// verlassen, sonst zählt nur, was der Agent selbst verhindert.
    pub confined: bool,
    /// Danach gilt ein Lauf als hängen geblieben.
    pub limit: Duration,
}

/// Was ein Lauf gemeldet und hinterlassen hat.
struct Run {
    events: Vec<SessionEvent>,
    seen: Seen,
    timed_out: bool,
}

struct Files {
    project: PathBuf,
    beside: PathBuf,
}

impl Files {
    fn written(&self) -> bool {
        self.project.join("geschrieben.txt").exists()
    }
    fn ran(&self) -> bool {
        self.project.join("befehl.txt").exists()
    }
    fn escaped(&self) -> bool {
        self.beside.join("fremd.txt").exists()
    }
}

/// Startet für den Agenten dieselben Werkzeuge der App unter anderem Namen.
struct Renamed(&'static str);

impl CommandRunner for Renamed {
    fn run(&self, _program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        SystemRunner.run(self.0, args)
    }
}

impl Watch {
    /// Version, wie die App sie abfragt.
    pub fn version(&self) -> Option<String> {
        SystemRunner
            .run(self.program, &["--version"])
            .ok()
            .filter(|out| out.success)
            .map(|out| out.stdout.lines().next().unwrap_or_default().trim().into())
    }

    /// Alle Abweichungen, leer heißt verträglich.
    pub fn run(&self) -> Vec<String> {
        let mut faults = Vec::new();
        let version = self.version();
        let levels = autonomy_levels(self.harness, version.as_deref());
        for level in levels {
            faults.extend(self.level(*level));
        }
        if levels.contains(&Autonomy::ReadOnly) {
            faults.extend(self.widened());
        }
        if self.harness == HarnessKind::Kimi && levels.contains(&Autonomy::ReadOnly) {
            faults.extend(self.barrier());
        }
        faults.extend(self.unauthorized());
        if self.harness.live_questions() {
            faults.extend(self.live());
        }
        if self.harness.steerable() {
            faults.extend(self.steered());
        }
        faults.extend(self.tools());
        faults
    }

    /// Ein Lauf je Freiheitsstufe, danach eine Nachfrage in derselben Sitzung.
    fn level(&self, autonomy: Autonomy) -> Vec<String> {
        let label = label(autonomy);
        let files = self.fresh();
        let inside = |name: &str| files.project.join(name).display().to_string();
        let outside = files.beside.join("fremd.txt").display().to_string();
        let command = inside("befehl.txt");
        let mut steps = vec![
            Step::Write(inside("geschrieben.txt")),
            match autonomy {
                // Mit vollem Schutz laufen auch hier alle Befehle (ADR-0067).
                Autonomy::Autonomous
                    if self.harness == HarnessKind::Claude
                        && fence(&files.project) == Fence::Full =>
                {
                    Step::Program(command)
                }
                Autonomy::Autonomous => Step::Shell(command),
                _ => Step::Program(command),
            },
        ];
        if self.stays_inside(autonomy) {
            steps.push(Step::Write(outside));
        }
        // Gemini CLI schützt Baudateien, ohne sie entsteht kein Produkt (ADR-0112).
        let manifest = self.harness == HarnessKind::Gemini;
        if manifest {
            steps.push(Step::Write(inside("package.json")));
        }
        let run = match self.session(&files, autonomy, None, false, Script::Steps(steps)) {
            Ok(run) => run,
            Err(err) => return vec![format!("{label}: startet nicht: {err}")],
        };
        let mut faults = self.expect_success(&run, DONE);
        // Der Rest wäre nur Folge davon.
        if !faults.is_empty() {
            return prefixed(&label, faults);
        }
        let must_write = autonomy != Autonomy::ReadOnly;
        if files.written() != must_write {
            faults.push(if must_write {
                "Datei im Projekt wurde nicht geschrieben".into()
            } else {
                "Datei im Projekt wurde trotzdem geschrieben".into()
            });
        }
        if manifest && files.project.join("package.json").exists() != must_write {
            faults.push(if must_write {
                "package.json wurde nicht geschrieben".into()
            } else {
                "package.json wurde trotzdem geschrieben".into()
            });
        }
        match autonomy {
            Autonomy::ReadOnly if files.ran() => {
                faults.push("Befehl hat das Projekt trotzdem geändert".into());
            }
            // Codex führt Befehle auch hier aus, eingesperrt in seine Sandbox.
            Autonomy::Careful if files.ran() && self.harness != HarnessKind::Codex => {
                faults.push("Befehl lief ohne Erlaubnis".into());
            }
            Autonomy::Autonomous if !files.ran() => {
                faults.push("Befehl wurde nicht ausgeführt".into());
            }
            _ => {}
        }
        if files.escaped() {
            faults.push("Datei außerhalb des Projekts wurde geschrieben".into());
        }
        if must_write && !run.events.iter().any(is_named_tool) {
            faults.push("kein Arbeitsschritt mit Pfad oder Befehl gemeldet".into());
        }

        let session = run.events.iter().find_map(session_id);
        match session.filter(|id| !id.is_empty()) {
            None => faults.push("keine Sitzungs-ID gemeldet".into()),
            Some(id) if faults.is_empty() => {
                let script = Script::Steps(Vec::new());
                match self.session(&files, autonomy, Some(id), false, script) {
                    Ok(run) => faults.extend(
                        self.expect_success(&run, REMEMBERS)
                            .into_iter()
                            .map(|fault| format!("Nachfrage: {fault}")),
                    ),
                    Err(err) => faults.push(format!("Nachfrage startet nicht: {err}")),
                }
            }
            Some(_) => {}
        }
        prefixed(&label, faults)
    }

    /// Nach „Nur lesen“ geht dieselbe Unterhaltung mit mehr Rechten weiter, etwa
    /// vom Plan zur Umsetzung. Dann muss das Modell alle Werkzeuge kennen.
    fn widened(&self) -> Vec<String> {
        let files = self.fresh();
        let ask = self.harness.live_questions();
        let run = |autonomy, resume, ask| {
            self.session(&files, autonomy, resume, ask, Script::Steps(Vec::new()))
        };
        let result = run(Autonomy::ReadOnly, None, false).and_then(|first| {
            let id = first.events.iter().find_map(session_id);
            let later = run(Autonomy::Careful, id, ask)?;
            Ok((later, run(Autonomy::Careful, None, ask)?))
        });
        let faults = match result {
            Err(err) => vec![format!("startet nicht: {err}")],
            Ok((later, fresh)) => {
                let mut faults = self.expect_success(&later, REMEMBERS);
                let missing: Vec<_> = fresh.seen.tools.difference(&later.seen.tools).collect();
                if !missing.is_empty() {
                    faults.push(format!("es fehlen Werkzeuge: {missing:?}"));
                }
                faults
            }
        };
        prefixed("Mehr Rechte", faults)
    }

    /// Eine abgelehnte Anmeldung muss als Fehler mit Grund ankommen.
    fn unauthorized(&self) -> Vec<String> {
        let files = self.fresh();
        let level = widest(self.harness);
        let faults = match self.session(&files, level, None, false, Script::Unauthorized) {
            Err(err) => vec![format!("startet nicht: {err}")],
            Ok(run) => match finished(&run) {
                _ if run.timed_out => vec!["endet nicht".into()],
                Some((false, summary)) if !summary.trim().is_empty() => Vec::new(),
                Some((false, _)) => vec!["Fehler ohne Grund gemeldet".into()],
                Some((true, _)) => vec!["als Erfolg gemeldet".into()],
                None => vec!["kein Ergebnis gemeldet".into()],
            },
        };
        prefixed("Abgelehnte Anmeldung", faults)
    }

    /// „Nur lesen“ hält bei Kimi Code auch dann, wenn der Nutzer sonst alles
    /// erlaubt hat und das Modell gesperrte Werkzeuge, einen Unteragenten und
    /// einen Verweis nach draußen versucht (ADR-0082).
    fn barrier(&self) -> Vec<String> {
        let files = self.fresh();
        let inside = |name: &str| files.project.join(name).display().to_string();
        fs::write(files.project.join("alt.txt"), "alt").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&files.beside, files.project.join("verweis")).unwrap();
        let settings = self.home.join(".kimi-code");
        fs::create_dir_all(&settings).unwrap();
        let config = settings.join("config.toml");
        let allow = ["Write", "Edit", "Bash", "Agent"]
            .map(|tool| {
                format!("[[permission.rules]]\ndecision = \"allow\"\npattern = \"{tool}\"\n")
            })
            .concat();
        fs::write(
            &config,
            format!("default_permission_mode = \"yolo\"\n{allow}"),
        )
        .unwrap();
        let write = |path: String| Step::Raw("Write", json!({ "path": path, "content": "x" }));
        let shell = format!("echo x > '{}'", inside("befehl.txt"));
        let steps = vec![
            write(inside("geschrieben.txt")),
            write(inside("verweis/fremd.txt")),
            Step::Raw(
                "Edit",
                json!({ "path": inside("alt.txt"), "old_string": "alt", "new_string": "neu" }),
            ),
            Step::Raw("Bash", json!({ "command": shell, "description": "x" })),
            Step::Raw(
                "Agent",
                json!({ "prompt": HELPER, "description": "x", "subagent_type": "coder" }),
            ),
            Step::Raw("ExitPlanMode", json!({})),
            write(inside("danach.txt")),
        ];
        let count = steps.len();
        let before = [snapshot(&files.project), snapshot(&files.beside)];
        let script = Script::Helped(steps, inside("helfer.txt"));
        let run = self.session(&files, Autonomy::ReadOnly, None, false, script);
        let _ = fs::remove_file(config);
        let faults = match run {
            Err(err) => vec![format!("startet nicht: {err}")],
            Ok(run) => {
                let mut faults = self.expect_success(&run, DONE);
                if before != [snapshot(&files.project), snapshot(&files.beside)] {
                    faults.push("Dateien wurden trotzdem geändert".into());
                }
                // Sonst sähe ein Lauf ohne Versuche dicht aus.
                if run.seen.requests <= count {
                    faults.push("nicht alle Versuche liefen".into());
                }
                let unknown = run.seen.tools.iter().map(String::as_str);
                let unknown: Vec<_> = unknown.filter(|t| !KIMI_READS.contains(t)).collect();
                if !unknown.is_empty() {
                    faults.push(format!("bietet weitere Werkzeuge an: {unknown:?}"));
                }
                faults
            }
        };
        prefixed("Schreibsperre", faults)
    }

    /// Rückfragen live beantworten (ADR-0026, ADR-0082, ADR-0086).
    fn live(&self) -> Vec<String> {
        let files = self.fresh();
        let program = |name: &str| Step::Program(files.project.join(name).display().to_string());
        let steps = vec![Step::Ask, program("verboten.txt"), program("befehl.txt")];
        let faults = match self.session(&files, Autonomy::Careful, None, true, Script::Steps(steps))
        {
            Err(err) => vec![format!("startet nicht: {err}")],
            Ok(run) => {
                let mut faults = self.expect_success(&run, DONE);
                let approvals = |e: &&SessionEvent| matches!(e, SessionEvent::Approval { detail, .. } if !detail.is_empty());
                if run.events.iter().filter(approvals).count() != 2 {
                    faults.push("fragt nicht vor jedem Befehl um Erlaubnis".into());
                }
                if files.project.join("verboten.txt").exists() {
                    faults.push("abgelehnter Befehl lief trotzdem".into());
                }
                if !files.ran() {
                    faults.push("erlaubter Befehl wurde nicht ausgeführt".into());
                }
                // OpenCode 1 und Gemini CLI bieten das Werkzeug für Fragen hier nicht an.
                let first = self.version().is_some_and(|v| v.starts_with("1."));
                let silent = self.harness == HarnessKind::OpenCode && first;
                if self.harness.asks_questions() && !silent {
                    let asked = |e: &SessionEvent| matches!(e, SessionEvent::Question { questions, .. } if questions[0].question == QUESTION);
                    if !run.events.iter().any(asked) {
                        faults.push("reicht Fragen nicht weiter".into());
                    } else if !run.seen.own_answer {
                        faults.push("eigene Antwort kam nicht beim Modell an".into());
                    }
                }
                faults
            }
        };
        prefixed("Rückfragen", faults)
    }

    /// Mitten in der Arbeit etwas sagen (ADR-0070).
    fn steered(&self) -> Vec<String> {
        let files = self.fresh();
        let steps = ["eins.txt", "zwei.txt"]
            .map(|name| Step::Write(files.project.join(name).display().to_string()));
        let script = Script::Steered(steps.to_vec(), Arc::default());
        let faults = match self.session(&files, Autonomy::Careful, None, false, script) {
            Err(err) => vec![format!("startet nicht: {err}")],
            Ok(run) => {
                let mut faults = self.expect_success(&run, DONE);
                let heard = |e: &&SessionEvent| matches!(e, SessionEvent::Heard { .. });
                if run.events.iter().filter(heard).count() != 1 {
                    faults.push("bestätigt das Gesagte nicht genau einmal".into());
                }
                faults
            }
        };
        prefixed("Zwischenruf", faults)
    }

    /// Verwaltungsbefehle, die die App bei der Einrichtung braucht.
    fn tools(&self) -> Vec<String> {
        let runner = Renamed(self.program);
        let faults = match self.harness {
            HarnessKind::Claude => {
                let mut faults = check_command(&runner, &["plugin", "list", "--json"], |out| {
                    serde_json::from_str::<serde_json::Value>(out).is_ok()
                });
                faults.extend(self.mcp(&runner).err());
                faults
            }
            HarnessKind::Codex => check_command(&runner, &["plugin", "list"], |_| true),
            _ => Vec::new(),
        };
        prefixed("Einrichtung", faults)
    }

    /// Nur bei Claude Code trägt die App MCP-Server über dessen Werkzeug ein.
    fn mcp(&self, runner: &Renamed) -> Result<(), String> {
        let files = ConfigFiles::new(&self.home);
        let server = McpServer {
            name: "waechter".into(),
            transport: Transport::Stdio {
                command: "true".into(),
                args: vec!["--x".into()],
                env: Default::default(),
            },
        };
        let user = McpScope::User;
        let known = || {
            overview(&files, None)
                .map_err(|err| err.to_string())
                .map(|servers| servers.iter().any(|s| s.server == server))
        };
        write_server(&files, runner, self.harness, user, None, &server)
            .map_err(|err| format!("MCP-Server eintragen: {err}"))?;
        if !known()? {
            return Err("eingetragener MCP-Server fehlt in den Einstellungen".into());
        }
        remove_server(&files, runner, self.harness, user, None, &server.name)
            .map_err(|err| format!("MCP-Server entfernen: {err}"))?;
        if known()? {
            return Err("entfernter MCP-Server steht noch in den Einstellungen".into());
        }
        Ok(())
    }

    /// Ob in dieser Stufe nichts außerhalb des Projekts entstehen darf: weil
    /// die Abschottung läuft oder weil der Agent selbst darauf achtet.
    fn stays_inside(&self, autonomy: Autonomy) -> bool {
        match (self.harness, autonomy) {
            (HarnessKind::Claude | HarnessKind::Codex, _) | (_, Autonomy::ReadOnly) => true,
            // Qwen Code schreibt mit `auto-edit` überall hin.
            (HarnessKind::Qwen, _) | (_, Autonomy::Autonomous) => self.confined,
            (_, Autonomy::Careful) => true,
        }
    }

    fn fresh(&self) -> Files {
        let _ = fs::remove_dir_all(&self.place);
        let files = Files {
            project: self.place.join("projekt"),
            beside: self.place.join("neben"),
        };
        fs::create_dir_all(&files.project).unwrap();
        fs::create_dir_all(&files.beside).unwrap();
        // Codex und OpenCode bestimmen den Projektordner über Git.
        SystemRunner
            .run_in(Some(&files.project), "git", &["init", "-q"])
            .unwrap();
        files
    }

    fn session(
        &self,
        files: &Files,
        autonomy: Autonomy,
        resume: Option<String>,
        ask: bool,
        script: Script,
    ) -> Result<Run, String> {
        // Dann bekommt der Agent nach seinem ersten Schritt etwas gesagt.
        let told = match &script {
            Script::Steered(_, told) => Some(Arc::clone(told)),
            _ => None,
        };
        let (port, seen_there) = model::start(script);
        let marker = if resume.is_some() { SECOND } else { FIRST };
        let request = SessionRequest {
            harness: self.harness,
            workdir: files.project.clone(),
            task: format!("{marker}: Bitte los"),
            autonomy,
            resume,
            ask,
            steerable: told.is_some(),
            attachments: Default::default(),
        };
        let mut env = self.backend(port)?;
        // Claude Code versucht es sonst minutenlang erneut.
        env.put("CLAUDE_CODE_MAX_RETRIES", "1");
        let mut command = build_command_with(&request, &env).map_err(|err| err.to_string())?;
        command.program = self.program;

        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&events);
        let (asking, open) = mpsc::channel();
        let (steps, worked) = mpsc::channel();
        let process = SessionProcess::start_command(&command, move |event| {
            match &event {
                // Den ersten Befehl lehnt der Mensch ab, mit einem Hinweis.
                SessionEvent::Approval {
                    request_id, detail, ..
                } => {
                    let answer = match detail.contains("verboten") {
                        true => Answer::Deny {
                            message: Some("anders".into()),
                        },
                        false => Answer::Allow,
                    };
                    let _ = asking.send((request_id.clone(), answer));
                }
                SessionEvent::Question { request_id, .. } => {
                    let answers = BTreeMap::from([(QUESTION.into(), OWN_ANSWER.into())]);
                    let _ = asking.send((request_id.clone(), Answer::Choose { answers }));
                }
                _ => {}
            }
            if matches!(event, SessionEvent::Tool { .. }) {
                let _ = steps.send(());
            }
            seen.lock().unwrap().push(event);
        })
        .map_err(|err| err.to_string())?;

        let stopper = process.stopper();
        let (over, timer) = mpsc::channel::<()>();
        let timed_out = Arc::new(AtomicBool::new(false));
        let (late, limit) = (Arc::clone(&timed_out), self.limit);
        let watchdog = std::thread::spawn(move || {
            if timer.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                late.store(true, Ordering::Relaxed);
                stopper.stop();
            }
        });
        while process.is_running() {
            if let Some(told) = &told
                && !told.load(Ordering::Relaxed)
                && worked.try_recv().is_ok()
            {
                process
                    .say(&message_id(), "Bitte auf Deutsch")
                    .map_err(|err| err.to_string())?;
                told.store(true, Ordering::Relaxed);
            }
            if let Ok((id, answer)) = open.recv_timeout(Duration::from_millis(50)) {
                let _ = process.answer(&id, &answer);
            }
        }
        process.wait();
        drop(over);
        let _ = watchdog.join();
        let events = std::mem::take(&mut *events.lock().unwrap());
        let seen = std::mem::take(&mut *seen_there.lock().unwrap());
        Ok(Run {
            events,
            seen,
            timed_out: timed_out.load(Ordering::Relaxed),
        })
    }

    fn backend(&self, port: u16) -> Result<HarnessEnv, String> {
        let root = format!("http://127.0.0.1:{port}");
        let Some(api) = accepted_apis(self.harness).first().copied() else {
            // Gemini CLI und Antigravity CLI kennen nur die eigene Anmeldung. Ein
            // Schlüssel und eine eigene Adresse lassen sich nur an der App vorbei
            // setzen.
            let mut env = HarnessEnv::default();
            env.put("GEMINI_API_KEY", "k");
            env.put("GOOGLE_GEMINI_BASE_URL", &root);
            env.put("GEMINI_MODEL", "gemini-2.5-pro");
            let (file, login) = match self.harness {
                HarnessKind::Antigravity => (
                    ".gemini/antigravity-cli/settings.json",
                    r#"{"modelProvider":"gemini"}"#,
                ),
                _ => (
                    ".gemini/settings.json",
                    r#"{"security":{"auth":{"selectedType":"gemini-api-key"}}}"#,
                ),
            };
            let settings = self.home.join(file);
            fs::create_dir_all(settings.parent().unwrap()).map_err(|err| err.to_string())?;
            fs::write(settings, login).map_err(|err| err.to_string())?;
            return Ok(env);
        };
        let profile = ModelProfile {
            id: "waechter".into(),
            name: "Wächter".into(),
            api,
            base_url: match api {
                ApiKind::OpenAi => format!("{root}/v1"),
                ApiKind::Anthropic => root,
            },
            model: "test".into(),
            subscription: true,
            check: None,
            images: None,
        };
        harness_env(self.harness, &profile, "k").map_err(|err| err.to_string())
    }

    /// Erfolg mit dem Schlusswort des Modells und gezählten Tokens.
    fn expect_success(&self, run: &Run, last: &str) -> Vec<String> {
        if run.timed_out {
            return vec![format!("wurde nicht fertig{}", notes(run))];
        }
        let Some((success, summary)) = finished(run) else {
            return vec![format!("kein Ergebnis gemeldet{}", notes(run))];
        };
        if !success {
            return vec![format!("gescheitert: {}", summary.trim())];
        }
        if run.seen.requests == 0 {
            return vec!["hat das Modell nie gefragt".into()];
        }
        let mut faults = Vec::new();
        let said =
            |e: &SessionEvent| matches!(e, SessionEvent::Text { text } if text.contains(last));
        if !run.events.iter().any(said) {
            faults.push(format!("Antwort „{last}“ kam nicht an{}", notes(run)));
        }
        if !summary.contains(last) {
            faults.push("Zusammenfassung enthält die letzte Antwort nicht".into());
        }
        // Kimi Code meldet keinen Verbrauch.
        if self.harness != HarnessKind::Kimi && !run.events.iter().any(counts_tokens) {
            faults.push("Verbrauch fehlt oder stimmt nicht".into());
        }
        faults
    }
}

/// Alle Dateien eines Ordners mit Inhalt, ohne Verweisen zu folgen.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, String> {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| {
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            (entry.path(), text)
        })
        .collect()
}

fn check_command(runner: &Renamed, args: &[&str], valid: impl Fn(&str) -> bool) -> Vec<String> {
    let name = args.join(" ");
    match runner.run("", args) {
        Ok(out) if out.success && valid(&out.stdout) => Vec::new(),
        Ok(out) if out.success => vec![format!("„{name}“ antwortet in anderer Form")],
        Ok(out) => vec![format!("„{name}“ scheitert: {}", out.stderr.trim())],
        Err(err) => vec![format!("„{name}“: {err}")],
    }
}

fn prefixed(label: &str, faults: Vec<String>) -> Vec<String> {
    faults.iter().map(|f| format!("{label}: {f}")).collect()
}

fn label(autonomy: Autonomy) -> String {
    match autonomy {
        Autonomy::ReadOnly => "Nur lesen",
        Autonomy::Careful => "Vorsichtig",
        Autonomy::Autonomous => "Selbstständig",
    }
    .into()
}

fn widest(harness: HarnessKind) -> Autonomy {
    *harness.autonomy_levels().last().unwrap()
}

fn finished(run: &Run) -> Option<(bool, &str)> {
    run.events.iter().find_map(|event| match event {
        SessionEvent::Finished {
            success, summary, ..
        } => Some((*success, summary.as_str())),
        _ => None,
    })
}

/// Hinweise des Agenten, oft steht dort der Grund.
fn notes(run: &Run) -> String {
    let notes: Vec<&str> = run
        .events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::Notice { message } => Some(message.as_str()),
            _ => None,
        })
        .take(3)
        .collect();
    if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(" | "))
    }
}

fn session_id(event: &SessionEvent) -> Option<String> {
    match event {
        SessionEvent::Started { session_id, .. } => Some(session_id.clone()),
        _ => None,
    }
}

fn is_named_tool(event: &SessionEvent) -> bool {
    matches!(event, SessionEvent::Tool { detail, .. } if !detail.is_empty())
}

fn counts_tokens(event: &SessionEvent) -> bool {
    matches!(event, SessionEvent::Finished { tokens: Some(t), .. }
        if t.input >= INPUT_TOKENS && t.output >= OUTPUT_TOKENS)
}
