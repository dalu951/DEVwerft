//! Startet ein Harness als Kindprozess, liest stdout zeilenweise und meldet
//! jedes Ereignis sofort weiter. Unter Unix läuft der Prozess in einer eigenen
//! Prozessgruppe, damit Abbrechen auch die Befehle beendet, die der Agent
//! gestartet hat.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use super::answer::{Answer, AnswerError, control_response};
use super::command::{HarnessCommand, HarnessKind, without_codex_sandbox};
use super::opencode;
use super::stream::{OpenRequest, SessionEvent, StreamFormat, StreamParser};
use crate::models::HarnessEnv;
use crate::sandbox::{self, Job};

type Sink = Arc<Mutex<Box<dyn FnMut(SessionEvent) + Send>>>;

pub struct SessionProcess {
    child: Arc<Mutex<Child>>,
    pid: u32,
    reader: Option<JoinHandle<()>>,
    /// Offen, solange der Agent im Steuer-Modus auf Antworten wartet.
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    /// Offene Freigaben und Fragen nach Anfrage-ID.
    open: Arc<Mutex<HashMap<String, OpenRequest>>>,
    sink: Sink,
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
        let job = Job {
            program: &resolve_program(program),
            args,
            workdir,
            harness: None,
            read_only: false,
            reads: &[],
        };
        Self::spawn(&job, env, StreamFormat::Claude, None, on_event)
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
        let program = resolve_program(command.program);
        let mut policies = None;
        let (args, env) = match command.harness {
            HarnessKind::OpenCode => {
                let launch = opencode::prepare(command, &program)?;
                policies = launch.policies;
                (launch.args, launch.env)
            }
            HarnessKind::Codex if sandbox::replaces_own_sandbox(&command.workdir) => {
                (without_codex_sandbox(&command.args), command.env.clone())
            }
            _ => (command.args.clone(), command.env.clone()),
        };
        // Aufgelöst, denn unter macOS ist der Ordner für Temporäres ein Verweis.
        let reads: Vec<_> = policies
            .iter()
            .filter_map(|file| file.path().canonicalize().ok())
            .collect();
        let job = Job {
            program: &program,
            args: &args,
            workdir: &command.workdir,
            harness: Some(command.harness),
            read_only: command.read_only,
            reads: &reads,
        };
        Self::spawn(
            &job,
            &env,
            command.harness.stream_format(),
            command.stdin.as_deref(),
            move |event| {
                // Die Datei verschwindet erst mit dem Lauf.
                let _keep = &policies;
                on_event(event);
            },
        )
    }

    fn spawn<F>(
        job: &Job<'_>,
        env: &HarnessEnv,
        format: StreamFormat,
        first_input: Option<&str>,
        on_event: F,
    ) -> std::io::Result<Self>
    where
        F: FnMut(SessionEvent) + Send + 'static,
    {
        let mut command = sandbox::command(job)?;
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
        let mut child = command.spawn()?;
        let pid = child.id();
        let mut stdin = child.stdin.take();
        if let (Some(pipe), Some(line)) = (stdin.as_mut(), first_input)
            && let Err(err) = writeln!(pipe, "{line}").and_then(|_| pipe.flush())
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        let stdin = Arc::new(Mutex::new(stdin));
        let open: Arc<Mutex<HashMap<String, OpenRequest>>> = Arc::default();
        let sink: Sink = Arc::new(Mutex::new(Box::new(on_event)));
        let stdout = child.stdout.take().expect("stdout ist umgeleitet");
        let stderr = child.stderr.take().expect("stderr ist umgeleitet");
        let child = Arc::new(Mutex::new(child));

        let stderr_reader =
            std::thread::spawn(move || crate::storage::read_capped(stderr, 2 * 1024 * 1024));

        let waiter = Arc::clone(&child);
        let (pipe, requests, out) = (Arc::clone(&stdin), Arc::clone(&open), Arc::clone(&sink));
        let reader = std::thread::spawn(move || {
            let on_event = |event: SessionEvent| {
                if matches!(event, SessionEvent::Finished { .. }) {
                    // Lauf fertig: stdin schließen, damit der Agent endet,
                    // und offene Anfragen verwerfen.
                    lock(&pipe).take();
                    lock(&requests).clear();
                }
                if let SessionEvent::Answered { request_id, .. } = &event
                    && lock(&requests).remove(request_id).is_none()
                {
                    // Schon von Devwerft beantwortet: nicht doppelt melden.
                    return;
                }
                (lock(&out))(event);
            };
            let mut parser = StreamParser::new(format);
            let mut finished = false;
            let mut buffered = BufReader::new(stdout);
            while let Some(line) = read_line_capped(&mut buffered, 4 * 1024 * 1024) {
                let events = parser.line(&line);
                {
                    let mut open = lock(&requests);
                    for request in parser.take_requests() {
                        open.insert(request.request_id.clone(), request);
                    }
                }
                for event in events {
                    finished |= matches!(event, SessionEvent::Finished { .. });
                    on_event(event);
                }
            }
            let status = waiter
                .lock()
                .map(|mut c| c.wait())
                .ok()
                .and_then(Result::ok);
            let stderr_text = stderr_reader.join().unwrap_or_default();
            if !finished {
                let exit_ok = status.is_some_and(|s| s.success());
                let code = status.and_then(|s| s.code());
                for event in parser.finish(exit_ok, code, &stderr_text) {
                    on_event(event);
                }
            }
        });

        Ok(Self {
            child,
            pid,
            reader: Some(reader),
            stdin,
            open,
            sink,
        })
    }

    /// Beantwortet eine offene Freigabe oder Frage (ADR-0026). Die erste
    /// Antwort gilt; eine zweite (z. B. gleichzeitig vom Handy) bekommt
    /// [`AnswerError::NotOpen`]. Meldet [`SessionEvent::Answered`].
    pub fn answer(&self, request_id: &str, answer: &Answer) -> Result<(), AnswerError> {
        let summary = {
            let mut open = lock(&self.open);
            let request = open.get(request_id).ok_or(AnswerError::NotOpen)?;
            let (line, summary) = control_response(request, answer)?;
            let mut stdin = lock(&self.stdin);
            let pipe = stdin.as_mut().ok_or(AnswerError::Closed)?;
            writeln!(pipe, "{line}")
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

    /// Ein Griff zum Anhalten, der unabhängig vom Prozess-Objekt weitergegeben
    /// werden kann (z. B. an einen anderen Thread).
    pub fn stopper(&self) -> StopHandle {
        StopHandle {
            child: Arc::clone(&self.child),
            pid: self.pid,
        }
    }

    /// Bittet den Agenten, aufzuhören, und beendet seine Prozessgruppe.
    pub fn stop(&self) {
        self.stopper().stop();
    }

    /// Wartet, bis der Prozess beendet und alle Ereignisse gemeldet sind.
    pub fn wait(mut self) {
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }

    pub fn is_running(&self) -> bool {
        self.child
            .lock()
            .ok()
            .and_then(|mut c| c.try_wait().ok())
            .is_some_and(|status| status.is_none())
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hält einen laufenden Agenten an, siehe [`SessionProcess::stopper`].
#[derive(Clone)]
pub struct StopHandle {
    #[cfg_attr(unix, allow(dead_code))]
    child: Arc<Mutex<Child>>,
    pid: u32,
}

impl StopHandle {
    pub fn stop(&self) {
        #[cfg(unix)]
        {
            // SIGTERM an die ganze Gruppe: der Agent beendet seine Befehle sauber.
            let _ = std::process::Command::new("kill")
                .args(["-TERM", "--", &format!("-{}", self.pid)])
                .status();
        }
        #[cfg(not(unix))]
        {
            if let Ok(mut child) = self.child.lock() {
                let _ = child.kill();
            }
        }
    }
}

/// npm legt CLIs unter Windows als `.cmd` an, die `Command` ohne Endung nicht
/// findet. Native Installationen (`.exe`) werden direkt gefunden.
fn resolve_program(program: &str) -> String {
    if cfg!(windows) && !on_path(&format!("{program}.exe")) {
        format!("{program}.cmd")
    } else {
        program.to_string()
    }
}

fn on_path(file: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(file).is_file()))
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
