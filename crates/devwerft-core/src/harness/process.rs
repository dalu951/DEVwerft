//! Startet ein Harness als Kindprozess, liest stdout zeilenweise und meldet
//! jedes Ereignis sofort weiter. Unter Unix läuft der Prozess in einer eigenen
//! Prozessgruppe, damit Abbrechen auch die Befehle beendet, die der Agent
//! gestartet hat.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use super::command::HarnessCommand;
use super::stream::{SessionEvent, StreamFormat, StreamParser};
use crate::models::HarnessEnv;

pub struct SessionProcess {
    child: Arc<Mutex<Child>>,
    pid: u32,
    reader: Option<JoinHandle<()>>,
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
        Self::spawn(program, args, workdir, env, StreamFormat::Claude, on_event)
    }

    /// Startet einen mit [`crate::harness::build_command_with`] gebauten
    /// Befehl und liest die Ausgabe im Format des jeweiligen Harness.
    pub fn start_command<F>(command: &HarnessCommand, on_event: F) -> std::io::Result<Self>
    where
        F: FnMut(SessionEvent) + Send + 'static,
    {
        Self::spawn(
            command.program,
            &command.args,
            &command.workdir,
            &command.env,
            command.harness.stream_format(),
            on_event,
        )
    }

    fn spawn<F>(
        program: &str,
        args: &[String],
        workdir: &Path,
        env: &HarnessEnv,
        format: StreamFormat,
        mut on_event: F,
    ) -> std::io::Result<Self>
    where
        F: FnMut(SessionEvent) + Send + 'static,
    {
        let mut command = Command::new(resolve_program(program));
        for name in &env.remove {
            command.env_remove(name);
        }
        command.envs(env.set.iter().map(|(k, v)| (k, v)));
        command
            .args(args)
            .current_dir(workdir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn()?;
        let pid = child.id();
        let stdout = child.stdout.take().expect("stdout ist umgeleitet");
        let mut stderr = child.stderr.take().expect("stderr ist umgeleitet");
        let child = Arc::new(Mutex::new(child));

        let stderr_reader = std::thread::spawn(move || {
            let mut text = String::new();
            let _ = stderr.read_to_string(&mut text);
            text
        });

        let waiter = Arc::clone(&child);
        let reader = std::thread::spawn(move || {
            let mut parser = StreamParser::new(format);
            let mut finished = false;
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                for event in parser.line(&line) {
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
        })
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
            let _ = Command::new("kill")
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
