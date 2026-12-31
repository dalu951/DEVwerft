//! Pseudo-Terminal über `portable-pty`: echte Shells mit Farben, Eingabe und
//! Größenänderung, unter Linux, macOS und Windows.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Was im Terminal starten soll.
#[derive(Debug, Clone)]
pub struct Spawn {
    /// Zugangsschlüssel des Produkts (ADR-0129), sonst leer.
    pub env: Vec<(String, String)>,
    /// `None` startet die Standard-Shell des Benutzers.
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub cols: u16,
    pub rows: u16,
}

/// Ein laufendes Terminal. Beim Verwerfen wird der Prozess beendet.
pub struct Terminal {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    exit: Arc<Mutex<Option<i32>>>,
}

impl Terminal {
    /// Startet den Prozess. `on_output` bekommt die rohen Bytes,
    /// `on_exit` einmal den Exit-Code, sobald die Ausgabe zu Ende ist.
    pub fn spawn<O, E>(spec: &Spawn, mut on_output: O, on_exit: E) -> std::io::Result<Self>
    where
        O: FnMut(&[u8]) + Send + 'static,
        E: FnOnce(i32) + Send + 'static,
    {
        let pty = native_pty_system()
            .openpty(size(spec.cols, spec.rows))
            .map_err(io)?;
        let mut command = match &spec.program {
            Some(program) => {
                let mut c = CommandBuilder::new(program);
                c.args(&spec.args);
                c
            }
            None => CommandBuilder::new_default_prog(),
        };
        for (name, value) in crate::process::without_package() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            }
        }
        command.cwd(&spec.cwd);
        for (name, value) in &spec.env {
            command.env(name, value);
        }
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("FORCE_COLOR", "1");
        // Im Terminal kann jederzeit eines unserer Werkzeuge laufen.
        let busy = crate::process::in_use();
        let child = pty.slave.spawn_command(command).map_err(io)?;
        // Die Gegenseite gehört jetzt dem Kind; sonst endet das Lesen nie.
        drop(pty.slave);
        let mut reader = pty.master.try_clone_reader().map_err(io)?;
        let writer = pty.master.take_writer().map_err(io)?;
        let child: Arc<Mutex<Box<dyn Child + Send + Sync>>> = Arc::new(Mutex::new(child));
        let exit = Arc::new(Mutex::new(None));

        let waiter = Arc::clone(&child);
        let status = Arc::clone(&exit);
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => on_output(&buf[..n]),
                }
            }
            let code = loop {
                let polled = waiter.lock().ok().and_then(|mut c| c.try_wait().ok());
                match polled {
                    Some(Some(s)) => break s.exit_code() as i32,
                    Some(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
                    None => break -1,
                }
            };
            if let Ok(mut slot) = status.lock() {
                *slot = Some(code);
            }
            drop(busy);
            on_exit(code);
        });

        Ok(Self {
            master: Mutex::new(pty.master),
            writer: Mutex::new(writer),
            child,
            exit,
        })
    }

    /// Schickt Eingabe (Tastendrücke, eingefügten Text) an den Prozess.
    pub fn write(&self, data: &[u8]) -> std::io::Result<()> {
        let mut writer = self.writer.lock().map_err(|_| poisoned())?;
        writer.write_all(data)?;
        writer.flush()
    }

    pub fn resize(&self, cols: u16, rows: u16) -> std::io::Result<()> {
        self.master
            .lock()
            .map_err(|_| poisoned())?
            .resize(size(cols, rows))
            .map_err(io)
    }

    pub fn is_running(&self) -> bool {
        self.exit.lock().map(|e| e.is_none()).unwrap_or(false)
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit.lock().ok().and_then(|e| *e)
    }

    /// Beendet den Prozess samt allem, was er gestartet hat (z. B. `npm`
    /// startet `vite`).
    pub fn stop(&self) {
        let Ok(mut child) = self.child.lock() else {
            return;
        };
        #[cfg(unix)]
        if let Some(pid) = child
            .process_id()
            .filter(|&p| p > 0 && p <= i32::MAX as u32)
        {
            let pgid = pid as libc::pid_t;
            // Im PTY ist das Kind Sitzungsführer: seine Gruppen-ID ist die PID.
            // SAFETY: killpg sendet nur ein Signal an eine validierte positive PGID.
            unsafe {
                libc::killpg(pgid, libc::SIGTERM);
            }
            drop(child);
            let started = std::time::Instant::now();
            while self.is_running() && started.elapsed() < std::time::Duration::from_secs(2) {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            if self.is_running()
                && let Ok(mut child) = self.child.lock()
                && child.try_wait().ok().flatten().is_none()
            {
                // SAFETY: PGID stammt von einem noch nicht geernteten Kindprozess.
                unsafe {
                    libc::killpg(pgid, libc::SIGKILL);
                }
            }
            return;
        }
        // Sonst liefe unter Windows weiter, was z. B. `npm` gestartet hat.
        #[cfg(windows)]
        if let Some(pid) = child.process_id() {
            crate::sandbox::kill_tree(pid);
        }
        let _ = child.kill();
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.is_running() {
            self.stop();
        }
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.max(2),
        rows: rows.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn io(err: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(err.to_string())
}

fn poisoned() -> std::io::Error {
    std::io::Error::other("Terminal ist blockiert")
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    fn collect(spec: Spawn) -> (Terminal, Arc<Mutex<String>>, mpsc::Receiver<i32>) {
        let out = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&out);
        let (tx, rx) = mpsc::channel();
        let term = Terminal::spawn(
            &spec,
            move |b| sink.lock().unwrap().push_str(&String::from_utf8_lossy(b)),
            move |code| {
                let _ = tx.send(code);
            },
        )
        .unwrap();
        (term, out, rx)
    }

    fn spec(program: &str, args: &[&str]) -> Spawn {
        Spawn {
            env: Vec::new(),
            program: Some(program.into()),
            args: args.iter().map(|s| s.to_string()).collect(),
            cwd: std::env::temp_dir(),
            cols: 80,
            rows: 24,
        }
    }

    #[test]
    fn runs_a_command_and_reports_the_exit_code() {
        let (term, out, rx) = collect(spec("sh", &["-c", "printf 'hallo %s' \"$TERM\"; exit 3"]));
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), 3);
        assert!(out.lock().unwrap().contains("hallo xterm-256color"));
        assert!(!term.is_running());
        assert_eq!(term.exit_code(), Some(3));
    }

    #[test]
    fn takes_input_and_size() {
        let (term, out, rx) = collect(spec(
            "sh",
            &["-c", "read line; echo \"got:$line\"; stty size"],
        ));
        term.resize(100, 30).unwrap();
        term.write(b"ping\r").unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), 0);
        let text = out.lock().unwrap().clone();
        assert!(text.contains("got:ping"), "{text}");
        assert!(text.contains("30 100"), "{text}");
    }

    #[test]
    fn das_produkt_bekommt_seine_schluessel() {
        let mut spec = spec("sh", &["-c", "printf \"[$A_KEY]\""]);
        spec.env = vec![("A_KEY".into(), "geheim".into())];
        let (_term, out, rx) = collect(spec);
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(out.lock().unwrap().contains("[geheim]"));
    }

    #[test]
    fn stop_ends_child_processes_too() {
        let (term, _out, rx) = collect(spec("sh", &["-c", "sleep 30 & sleep 30; wait"]));
        assert!(term.is_running());
        term.stop();
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!term.is_running());
    }

    #[test]
    fn missing_program_is_an_error() {
        let spawn = Terminal::spawn(&spec("gibt-es-nicht-devwerft", &[]), |_| {}, |_| {});
        assert!(spawn.is_err());
    }
}
