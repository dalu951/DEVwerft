//! Startet ein Harness als Kindprozess, liest stdout zeilenweise und meldet
//! jedes Ereignis sofort weiter. Ein Aufseher sorgt dafür, dass jeder Lauf ein
//! Ende findet und nichts übrig bleibt, was der Agent gestartet hat (ADR-0050).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tempfile::NamedTempFile;

use super::answer::{Answer, AnswerError};
use super::antigravity;
use super::command::{HarnessCommand, HarnessKind, steering_message, without_codex_sandbox};
use super::dialog::Reach;
use super::kimi;
use super::opencode;
use super::shim;
use super::stream::{OpenRequest, SessionEvent, StreamFormat, StreamParser, Tokens};
use super::unchecked;
use crate::models::HarnessEnv;
use crate::sandbox::{self, GRACE, Job, Tree};

type Sink = Arc<Mutex<Box<dyn FnMut(SessionEvent) + Send>>>;

const TICK: Duration = Duration::from_millis(50);
/// So lange darf ein Agent nach seinem Ergebnis noch schweigend weiterlaufen,
/// etwa für eigene Aufräumarbeiten.
const AFTER_RESULT: Duration = Duration::from_secs(30);
/// So lange darf ein Agent brauchen, bis er sich zum ersten Mal meldet. Manche
/// laden beim ersten Start noch etwas nach.
const GREETING: Duration = Duration::from_secs(60);
/// So lang darf eine Zeile werden. Mit ACP steht darin manchmal eine ganze Datei,
/// und eine abgeschnittene Freigabe bekäme nie eine Antwort.
const MAX_LINE: usize = 4 * 1024 * 1024;
const MAX_ACP_LINE: usize = 64 * 1024 * 1024;

type Pipe = Arc<Mutex<Option<ChildStdin>>>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SayError {
    #[error("Dieser Agent nimmt während der Arbeit keine Nachrichten an.")]
    Deaf,
    #[error("Der Agent ist schon fertig.")]
    Finished,
}

/// Legt Vorgaben, die der Agent nur aus einer Datei liest, für diesen Lauf ab.
/// Hat jemand selbst eine solche Datei eingestellt, gilt weiter diese.
fn with_defaults(mut env: HarnessEnv) -> std::io::Result<(HarnessEnv, Option<NamedTempFile>)> {
    let Some((name, content)) = env.defaults.take() else {
        return Ok((env, None));
    };
    if std::env::var_os(&name).is_some() {
        return Ok((env, None));
    }
    let mut file = tempfile::Builder::new()
        .prefix("devwerft-vorgaben-")
        .suffix(".json")
        .tempfile()?;
    file.write_all(content.as_bytes())?;
    env.put(&name, &file.path().display().to_string());
    Ok((env, Some(file)))
}

/// Klonbarer Griff auf einen laufenden Agenten, damit `say` und `answer`
/// außerhalb globaler Sitzungs-Sperren in stdin schreiben können.
#[derive(Clone)]
pub struct SessionHandle {
    control: Arc<Control>,
    /// Offen, solange der Agent im Steuer-Modus auf Antworten wartet.
    stdin: Pipe,
    /// Gesagtes, das der Agent noch nicht gelesen hat.
    unheard: Arc<Mutex<HashSet<String>>>,
    /// Der Agent bestätigt Nachrichten, die er während der Arbeit liest.
    steerable: bool,
    parser: Arc<Mutex<StreamParser>>,
    /// Offene Freigaben und Fragen nach Anfrage-ID.
    open: Arc<Mutex<HashMap<String, OpenRequest>>>,
    sink: Sink,
}

pub struct SessionProcess {
    reader: Option<JoinHandle<()>>,
    handle: SessionHandle,
}

/// Was Aufseher, Leser und [`StopHandle`] voneinander wissen.
struct Control {
    stop: AtomicBool,
    running: AtomicBool,
    /// Das Ergebnis ist da, seit dieser letzten Ausgabe ist Ruhe.
    done: Mutex<Option<Instant>>,
    /// Ein Ergebnis ist da, aber der Agent hat noch nicht alles gelesen. Bis
    /// dahin fängt er dafür noch einmal an.
    encore: Mutex<Option<Instant>>,
    /// Seit wann der Agent uns eine Begrüßung schuldet.
    greeting: Mutex<Option<Instant>>,
    /// Das Gespräch kommt nicht zustande, der Agent soll gehen.
    abandoned: AtomicBool,
    /// Der Auftrag kann noch auf dem Weg ohne Rückfragen laufen.
    fallback: AtomicBool,
}

/// Zwischenergebnis eines Laufs, der für eine späte Nachricht weitergeht.
#[derive(Default)]
struct Held {
    event: Option<SessionEvent>,
    tokens: Option<Tokens>,
    cost: Option<f64>,
}

impl Held {
    /// Legt ein Ergebnis zurück. Kosten zählt der Agent selbst fort, Tokens
    /// meldet er je Durchgang.
    fn keep(&mut self, event: SessionEvent) {
        if let SessionEvent::Finished {
            cost_usd, tokens, ..
        } = &event
        {
            self.cost = cost_usd.or(self.cost);
            if let Some(tokens) = tokens {
                let sum = self.tokens.get_or_insert_default();
                sum.input += tokens.input;
                sum.output += tokens.output;
            }
        }
        self.event = Some(event);
    }

    /// Ergänzt `event` um den Verbrauch der Durchgänge davor.
    fn total(&mut self, event: SessionEvent) -> SessionEvent {
        self.keep(event);
        let mut event = self.event.take().expect("gerade abgelegt");
        if let SessionEvent::Finished {
            cost_usd, tokens, ..
        } = &mut event
        {
            *cost_usd = self.cost;
            *tokens = self.tokens;
        }
        event
    }
}

impl SessionProcess {
    /// Startet `program` mit `args` in `workdir`. `on_event` wird aus einem
    /// eigenen Thread aufgerufen, zuletzt immer mit [`SessionEvent::Finished`].
    pub fn start<F>(
        program: &str,
        args: &[String],
        workdir: &Path,
        on_event: F,
    ) -> std::io::Result<Self>
    where
        F: FnMut(SessionEvent) + Send + 'static,
    {
        Self::start_with_env(program, args, workdir, &HarnessEnv::default(), on_event)
    }

    /// Wie [`SessionProcess::start`], setzt aber zusätzlich Umgebungsvariablen
    /// (z. B. ein eigenes Modell-Backend, siehe [`crate::models`]).
    pub fn start_with_env<F>(
        program: &str,
        args: &[String],
        workdir: &Path,
        env: &HarnessEnv,
        on_event: F,
    ) -> std::io::Result<Self>
    where
        F: FnMut(SessionEvent) + Send + 'static,
    {
        let program = shim::resolve(program);
        let job = Job {
            program: &program.name,
            args: &program.args(args.iter().cloned()),
            workdir,
            harness: None,
            read_only: false,
            fenced: false,
            reads: &[],
        };
        let parser = StreamParser::new(StreamFormat::Claude);
        Self::spawn(&job, env, parser, None, false, None, on_event)
            .map_err(|err| shim::explain(err, &program))
    }

    /// Startet einen mit [`crate::harness::build_command_with`] gebauten
    /// Befehl und liest die Ausgabe im Format des jeweiligen Harness.
    pub fn start_command<F>(command: &HarnessCommand, mut on_event: F) -> std::io::Result<Self>
    where
        F: FnMut(SessionEvent) + Send + 'static,
    {
        // Vor allem anderen: Schon das Abfragen der Einstellungen lädt bei
        // OpenCode die Plugins des Projekts (ADR-0051).
        crate::trust::check(&command.workdir).map_err(std::io::Error::other)?;
        if command.harness == HarnessKind::Antigravity
            && antigravity::never_asks(command)
            && let Some(quiet) = &command.fallback
        {
            on_event(SessionEvent::Notice {
                message:
                    "In den Einstellungen von Antigravity CLI ist festgelegt, dass es Befehle \
                          ohne Rückfrage ausführt. Deshalb arbeitet der Agent hier ohne Rückfragen \
                          und lässt aus, was er nicht darf."
                        .into(),
            });
            return Self::start_command(quiet, on_event);
        }
        let program = shim::resolve(command.program);
        let mut policies = None;
        let mut fenced = false;
        let mut order = command.acp.clone();
        let mut app_server = command.codex.clone();
        let (args, env) = match command.harness {
            HarnessKind::OpenCode => {
                let launch = opencode::prepare(command, &program)?;
                policies = launch.policies;
                (launch.args, launch.env)
            }
            HarnessKind::Kimi => {
                let (env, prepared) = kimi::prepare(command, &program)?;
                order = prepared;
                (command.args.clone(), env)
            }
            HarnessKind::Antigravity => (antigravity::prepare(command), command.env.clone()),
            HarnessKind::Codex if sandbox::replaces_own_sandbox(&command.workdir) => {
                if let Some(order) = &mut app_server {
                    order.sandbox = "danger-full-access";
                }
                (without_codex_sandbox(&command.args), command.env.clone())
            }
            _ => match unchecked::replacement(command) {
                Some(guard) => {
                    fenced = guard.fenced;
                    if !fenced && !guard.asks {
                        on_event(SessionEvent::Notice {
                            message: "Der Agent bearbeitet nur Dateien: Mit deinem eigenen Modell \
                                      braucht er für Befehle den vollen Schutz, und der ist hier \
                                      nicht aktiv."
                                .into(),
                        });
                    }
                    (guard.args, command.env.clone())
                }
                None => (command.args.clone(), command.env.clone()),
            },
        };
        let (env, defaults) = with_defaults(env)?;
        // Aufgelöst, denn unter macOS ist der Ordner für Temporäres ein Verweis.
        let reads: Vec<_> = policies
            .iter()
            .chain(&defaults)
            .map(|file| file.path())
            .chain(command.reads.iter().map(PathBuf::as_path))
            .filter_map(|path| dunce::canonicalize(path).ok())
            .collect();
        let job = Job {
            program: &program.name,
            args: &program.args(args),
            workdir: &command.workdir,
            harness: Some(command.harness),
            read_only: command.read_only,
            fenced,
            reads: &reads,
        };
        let dialog = order
            .map(StreamParser::acp)
            .or_else(|| app_server.map(StreamParser::codex));
        let (parser, first_input) = match dialog {
            Some(mut parser) => {
                let hello = parser.take_replies().join("\n");
                (parser, Some(hello))
            }
            None => (
                StreamParser::new(command.harness.stream_format()),
                command.stdin.clone(),
            ),
        };
        Self::spawn(
            &job,
            &env,
            parser,
            first_input.as_deref(),
            command.args.iter().any(|a| a == "--replay-user-messages"),
            command.fallback.as_deref().cloned(),
            move |event| {
                // Die Datei verschwindet erst mit dem Lauf.
                let _keep = (&policies, &defaults);
                on_event(event);
            },
        )
        .map_err(|err| shim::explain(err, &program))
    }

    fn spawn<F>(
        job: &Job<'_>,
        env: &HarnessEnv,
        parser: StreamParser,
        first_input: Option<&str>,
        steerable: bool,
        fallback: Option<HarnessCommand>,
        on_event: F,
    ) -> std::io::Result<Self>
    where
        F: FnMut(SessionEvent) + Send + 'static,
    {
        let reach = sandbox::Reach {
            model: env.endpoint.as_deref(),
            serves: false,
        };
        let mut command = sandbox::command_reaching(job, reach)?;
        for name in &env.remove {
            command.env_remove(name);
        }
        command.envs(env.set.iter().map(|(k, v)| (k, v)));
        command
            .stdin(if first_input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let guesses_cost = env.guesses_cost();
        let (mut child, tree) = sandbox::spawn(&mut command)?;
        let stdin: Pipe = Arc::new(Mutex::new(child.stdin.take()));
        if let Some(line) = first_input {
            write_aside(&stdin, line.to_string());
        }
        let parser = Arc::new(Mutex::new(parser));
        let open: Arc<Mutex<HashMap<String, OpenRequest>>> = Arc::default();
        let sink: Sink = Arc::new(Mutex::new(Box::new(on_event)));
        let stdout = child.stdout.take().expect("stdout ist umgeleitet");
        let stderr = child.stderr.take().expect("stderr ist umgeleitet");
        let control = Arc::new(Control {
            stop: AtomicBool::new(false),
            running: AtomicBool::new(true),
            done: Mutex::new(None),
            encore: Mutex::new(None),
            greeting: Mutex::new(fallback.as_ref().map(|_| Instant::now())),
            abandoned: AtomicBool::new(false),
            fallback: AtomicBool::new(fallback.is_some()),
        });

        let stderr_reader =
            std::thread::spawn(move || crate::storage::read_capped(stderr, 2 * 1024 * 1024));

        let watched = Arc::clone(&control);
        let supervisor_pipe = Arc::clone(&stdin);
        let supervisor =
            std::thread::spawn(move || supervise(child, &tree, &watched, &supervisor_pipe));
        let unheard: Arc<Mutex<HashSet<String>>> = Arc::default();
        let said = Arc::clone(&unheard);
        let progress = Arc::clone(&control);
        let (pipe, requests, out) = (Arc::clone(&stdin), Arc::clone(&open), Arc::clone(&sink));
        let reading = Arc::clone(&parser);
        let reader = std::thread::spawn(move || {
            let held = RefCell::new(Held::default());
            let on_event = |mut event: SessionEvent| {
                match &event {
                    SessionEvent::Heard { id } if !lock(&said).remove(id) => return,
                    // Der nächste Durchgang hat begonnen.
                    SessionEvent::Started { .. } if held.borrow().event.is_some() => {
                        lock(&progress.encore).take();
                        lock(&progress.done).take();
                    }
                    _ => {}
                }
                if matches!(event, SessionEvent::Finished { .. }) {
                    // Unter derselben Sperre wie `say`: Danach nimmt der Lauf
                    // nichts mehr an, davor Gesagtes liest der Agent noch.
                    let said = lock(&said);
                    if !said.is_empty()
                        && progress.running.load(Ordering::Relaxed)
                        && !progress.stop.load(Ordering::Relaxed)
                    {
                        held.borrow_mut().keep(event);
                        *lock(&progress.encore) = Some(Instant::now());
                        return;
                    }
                    event = held.borrow_mut().total(event);
                    // Lauf fertig: stdin schließen, damit der Agent endet,
                    // und offene Anfragen verwerfen.
                    if let Ok(mut pipe) = pipe.try_lock() {
                        pipe.take();
                    }
                    lock(&requests).clear();
                    lock(&progress.done).get_or_insert_with(Instant::now);
                }
                if let SessionEvent::Answered { request_id, .. } = &event
                    && lock(&requests).remove(request_id).is_none()
                {
                    // Schon von Devwerft beantwortet: nicht doppelt melden.
                    return;
                }
                (lock(&out))(event);
            };
            let longest = match lock(&reading).reach() {
                Some(_) => MAX_ACP_LINE,
                None => MAX_LINE,
            };
            let mut finished = false;
            // Bis der Auftrag beim Agenten ist, bleibt offen, welcher Weg gilt.
            let mut fallback = fallback;
            let mut withheld = Vec::new();
            let mut buffered = BufReader::new(stdout);
            while let Some(line) = read_line_capped(&mut buffered, longest) {
                if let Some(quiet_since) = lock(&progress.done).as_mut() {
                    *quiet_since = Instant::now();
                }
                let (mut events, asked, replies, reach) = {
                    let mut parser = lock(&reading);
                    let events = parser.line(&line);
                    let (asked, replies) = (parser.take_requests(), parser.take_replies());
                    (events, asked, replies, parser.reach())
                };
                for request in asked {
                    lock(&requests).insert(request.request_id.clone(), request);
                }
                if !replies.is_empty() {
                    write_aside(&pipe, replies.join("\n"));
                }
                if fallback.is_some() {
                    if reach != Some(Reach::Silent) {
                        lock(&progress.greeting).take();
                    }
                    withheld.append(&mut events);
                    if matches!(reach, Some(Reach::Working | Reach::LockedOut)) {
                        fallback = None;
                        progress.fallback.store(false, Ordering::Relaxed);
                        events = std::mem::take(&mut withheld);
                    } else if withheld.iter().any(is_end) {
                        progress.abandoned.store(true, Ordering::Relaxed);
                        if let Ok(mut pipe) = pipe.try_lock() {
                            pipe.take();
                        }
                    }
                }
                for mut event in events {
                    if guesses_cost && let SessionEvent::Finished { cost_usd, .. } = &mut event {
                        *cost_usd = None;
                    }
                    on_event(event);
                    finished = lock(&progress.done).is_some() && held.borrow().event.is_none();
                }
            }
            let status = supervisor.join().ok().flatten();
            let stderr_text = stderr_reader.join().unwrap_or_default();
            let stopped = progress.stop.load(Ordering::Relaxed);
            let died = !status.is_some_and(|s| s.success()) && stderr_text.trim().is_empty();
            if !finished && !stopped && died {
                sandbox::outlast();
            }
            if stopped {
                progress.fallback.store(false, Ordering::Relaxed);
            }
            if let Some(command) = fallback.filter(|_| !stopped) {
                let code = status.and_then(|s| s.code());
                let reason = withheld.into_iter().find(is_end).or_else(|| {
                    let mut last = lock(&reading).finish(false, code, &stderr_text);
                    last.pop()
                });
                Self::without_questions(&command, reason, &progress, &out);
                progress.fallback.store(false, Ordering::Relaxed);
                return;
            }
            if !finished {
                let exit_ok = status.is_some_and(|s| s.success());
                let code = status.and_then(|s| s.code());
                let early = held.borrow_mut().event.take();
                match early.filter(|_| !stopped && !lock(&said).is_empty()) {
                    // Der Auftrag war fertig, nur das Nachgereichte blieb liegen.
                    Some(SessionEvent::Finished {
                        success,
                        summary,
                        session_id,
                        ..
                    }) => on_event(SessionEvent::Finished {
                        success,
                        summary,
                        session_id,
                        cost_usd: None,
                        tokens: None,
                    }),
                    _ => {
                        let last = lock(&reading).finish(exit_ok, code, &stderr_text);
                        for event in last {
                            on_event(event);
                        }
                    }
                }
            }
        });

        Ok(Self {
            reader: Some(reader),
            handle: SessionHandle {
                control,
                stdin,
                unheard,
                steerable,
                parser,
                open,
                sink,
            },
        })
    }

    /// Startet den Auftrag auf dem bisherigen Weg, weil das Gespräch mit dem
    /// Agenten nicht zustande kam, und wartet auf sein Ende (ADR-0086).
    fn without_questions(
        command: &HarnessCommand,
        reason: Option<SessionEvent>,
        control: &Control,
        out: &Sink,
    ) {
        if let Some(SessionEvent::Finished { summary, .. }) = reason {
            crate::diagnostics::private_fault("Rückfragen nicht möglich", summary);
        }
        let message = match command.harness {
            HarnessKind::Gemini => "Gemini CLI kann gerade nicht nachfragen und lässt deshalb \
                                    Baudateien wie „package.json“ aus. Starte einmal „gemini“ im \
                                    Terminal und wähle dort deine Anmeldung."
                .into(),
            other => format!(
                "{} kann gerade nicht nachfragen. Der Agent arbeitet ohne Rückfragen und lässt \
                 aus, was er nicht darf.",
                other.label()
            ),
        };
        (lock(out))(SessionEvent::Notice { message });
        let sink = Arc::clone(out);
        match Self::start_command(command, move |event| (lock(&sink))(event)) {
            Ok(process) => process.wait_or_stop(&control.stop),
            Err(err) => (lock(out))(SessionEvent::Finished {
                success: false,
                summary: format!("Der Agent konnte nicht gestartet werden: {err}"),
                session_id: None,
                cost_usd: None,
                tokens: None,
            }),
        }
    }

    /// Klonbarer Griff, um außerhalb globaler Sperren an diesen Prozess zu schreiben.
    pub fn handle(&self) -> SessionHandle {
        self.handle.clone()
    }

    /// Sagt dem Agenten etwas, während er arbeitet (ADR-0070). Er liest es
    /// nach dem nächsten Arbeitsschritt, dann kommt [`SessionEvent::Heard`] mit
    /// `id` (eine UUID). Endet der Lauf vorher, bleibt die Meldung aus.
    pub fn say(&self, id: &str, text: &str) -> Result<(), SayError> {
        self.handle.say(id, text)
    }

    /// Beantwortet eine offene Freigabe oder Frage (ADR-0026). Die erste
    /// Antwort gilt; eine zweite (z. B. gleichzeitig vom Handy) bekommt
    /// [`AnswerError::NotOpen`]. Meldet [`SessionEvent::Answered`].
    pub fn answer(&self, request_id: &str, answer: &Answer) -> Result<(), AnswerError> {
        self.handle.answer(request_id, answer)
    }

    /// Offene Anfragen dieser Sitzung (IDs).
    pub fn open_requests(&self) -> Vec<String> {
        self.handle.open_requests()
    }

    /// Ein Griff zum Anhalten, der unabhängig vom Prozess-Objekt weitergegeben
    /// werden kann (z. B. an einen anderen Thread).
    pub fn stopper(&self) -> StopHandle {
        self.handle.stopper()
    }

    /// Bittet den Agenten, aufzuhören. Tut er das nicht, wird er samt allem
    /// beendet, was er gestartet hat.
    pub fn stop(&self) {
        self.handle.stop();
    }

    /// Wartet, bis der Prozess beendet und alle Ereignisse gemeldet sind.
    pub fn wait(mut self) {
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }

    /// Wie [`SessionProcess::wait`], hält aber an, sobald `cancel` gesetzt ist.
    pub fn wait_or_stop(self, cancel: &AtomicBool) {
        while self.reader.as_ref().is_some_and(|r| !r.is_finished()) {
            if cancel.load(Ordering::Relaxed) {
                self.stop();
                break;
            }
            std::thread::sleep(TICK);
        }
        self.wait();
    }

    pub fn is_running(&self) -> bool {
        self.handle.is_running()
    }
}

impl SessionHandle {
    /// Sagt dem Agenten etwas, während er arbeitet (ADR-0070).
    pub fn say(&self, id: &str, text: &str) -> Result<(), SayError> {
        if !self.steerable {
            return Err(SayError::Deaf);
        }
        let mut unheard = lock(&self.unheard);
        let mut stdin = lock(&self.stdin);
        let pipe = stdin.as_mut().ok_or(SayError::Finished)?;
        writeln!(pipe, "{}", steering_message(id, text))
            .and_then(|_| pipe.flush())
            .map_err(|_| SayError::Finished)?;
        unheard.insert(id.to_string());
        Ok(())
    }

    /// Beantwortet eine offene Freigabe oder Frage (ADR-0026).
    pub fn answer(&self, request_id: &str, answer: &Answer) -> Result<(), AnswerError> {
        let summary = {
            let mut open = lock(&self.open);
            let request = open.get(request_id).ok_or(AnswerError::NotOpen)?;
            let (lines, summary) = lock(&self.parser).answer(request, answer)?;
            let mut stdin = lock(&self.stdin);
            let pipe = stdin.as_mut().ok_or(AnswerError::Closed)?;
            writeln!(pipe, "{}", lines.join("\n"))
                .and_then(|_| pipe.flush())
                .map_err(|_| AnswerError::Closed)?;
            open.remove(request_id);
            summary
        };
        (lock(&self.sink))(SessionEvent::Answered {
            request_id: request_id.to_string(),
            summary,
        });
        Ok(())
    }

    /// Offene Anfragen dieser Sitzung (IDs).
    pub fn open_requests(&self) -> Vec<String> {
        lock(&self.open).keys().cloned().collect()
    }

    /// Ein Griff zum Anhalten.
    pub fn stopper(&self) -> StopHandle {
        StopHandle {
            control: Arc::clone(&self.control),
        }
    }

    /// Bittet den Agenten, aufzuhören.
    pub fn stop(&self) {
        self.stopper().stop();
    }

    pub fn is_running(&self) -> bool {
        self.control.running.load(Ordering::Relaxed)
            || self.control.fallback.load(Ordering::Relaxed)
    }
}

fn is_end(event: &SessionEvent) -> bool {
    matches!(event, SessionEvent::Finished { .. })
}

/// Schreibt in einem eigenen Thread: Mit Bildern ist eine Zeile viele MB lang,
/// und der Agent darf schon antworten, bevor er sie ganz gelesen hat. Endet er
/// vorher, meldet das der Leser. Mehr als eine solche Zeile ist nie unterwegs,
/// denn der Agent äußert sich erst danach wieder.
fn write_aside(pipe: &Pipe, line: String) {
    let pipe = Arc::clone(pipe);
    std::thread::spawn(move || {
        if let Some(pipe) = lock(&pipe).as_mut() {
            let _ = writeln!(pipe, "{line}").and_then(|_| pipe.flush());
        }
    });
}

/// Wartet auf das Ende des Agenten und hilft nach, wenn es ausbleibt.
fn supervise(
    mut child: Child,
    tree: &Tree,
    control: &Control,
    stdin: &Mutex<Option<ChildStdin>>,
) -> Option<ExitStatus> {
    let mut asked: Option<Instant> = None;
    let mut killed = false;
    let mut status = None;
    loop {
        match child.try_wait() {
            Ok(None) => {}
            Ok(Some(exit)) => {
                status = Some(exit);
                break;
            }
            Err(_) => break,
        }
        // Fängt der Agent nicht noch einmal an, hat er das Gesagte übersehen.
        if lock(&control.encore).is_some_and(|since| since.elapsed() > AFTER_RESULT) {
            lock(&control.encore).take();
            if let Ok(mut pipe) = stdin.try_lock() {
                pipe.take();
            } else {
                // Pipe hängt gerade in einem blockierenden Schreibvorgang:
                // den Prozess trotzdem beenden, damit sich der Schreiber löst.
                control.abandoned.store(true, Ordering::Relaxed);
            }
            lock(&control.done).get_or_insert_with(Instant::now);
        }
        let finished = lock(&control.done).is_some_and(|quiet| quiet.elapsed() > AFTER_RESULT);
        if lock(&control.greeting).is_some_and(|since| since.elapsed() > GREETING) {
            control.abandoned.store(true, Ordering::Relaxed);
        }
        let unwanted =
            control.stop.load(Ordering::Relaxed) || control.abandoned.load(Ordering::Relaxed);
        if asked.is_none() && (finished || unwanted) {
            tree.ask();
            asked = Some(Instant::now());
        }
        if !killed && asked.is_some_and(|since| since.elapsed() > GRACE) {
            tree.kill();
            killed = true;
        }
        std::thread::sleep(TICK);
    }
    // Wer angehalten wurde, darf noch aufräumen: Mit bubblewrap endet zuerst
    // die Hülle und dann erst der Agent.
    if let Some(since) = asked {
        while since.elapsed() < GRACE && !tree.is_empty() {
            std::thread::sleep(TICK);
        }
    }
    tree.kill();
    control.running.store(false, Ordering::Relaxed);
    status
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hält einen laufenden Agenten an, siehe [`SessionProcess::stopper`].
#[derive(Clone)]
pub struct StopHandle {
    control: Arc<Control>,
}

impl StopHandle {
    pub fn stop(&self) {
        self.control.stop.store(true, Ordering::Relaxed);
    }
}

/// Liest genau eine Zeile bis `\n` oder EOF, speichert aber höchstens
/// `max_bytes` Bytes. Der Rest einer überlangen Zeile wird verworfen, damit
/// die Pipe nicht blockiert und der Speicher begrenzt bleibt.
fn read_line_capped(reader: &mut impl BufRead, max_bytes: usize) -> Option<String> {
    let mut kept = Vec::new();
    let mut any = false;
    loop {
        let buf = match reader.fill_buf() {
            Ok([]) => break,
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        any = true;
        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            if kept.len() < max_bytes {
                let take = (max_bytes - kept.len()).min(pos);
                kept.extend_from_slice(&buf[..take]);
            }
            reader.consume(pos + 1);
            break;
        }
        let len = buf.len();
        if kept.len() < max_bytes {
            let take = (max_bytes - kept.len()).min(len);
            kept.extend_from_slice(&buf[..take]);
        }
        reader.consume(len);
    }
    if !any {
        return None;
    }
    if kept.last() == Some(&b'\r') {
        kept.pop();
    }
    Some(String::from_utf8_lossy(&kept).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn read_line_capped_begrenzt_zeilen_und_liest_folgezeile() {
        let data = format!("{}\nok\r\n", "x".repeat(100));
        let mut reader = BufReader::new(Cursor::new(data.into_bytes()));
        let first = read_line_capped(&mut reader, 16).unwrap();
        assert_eq!(first.len(), 16);
        assert_eq!(read_line_capped(&mut reader, 16).unwrap(), "ok");
        assert!(read_line_capped(&mut reader, 16).is_none());
    }
}
