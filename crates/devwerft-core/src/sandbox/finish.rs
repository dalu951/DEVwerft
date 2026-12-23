//! Wartet auf ein gestartetes Programm, ohne je hängen zu bleiben: mit
//! Zeitgrenze, abbrechbar und samt allem, was es selbst gestartet hat.

use std::io::{self, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::storage::read_capped;

const MAX_OUTPUT: usize = 1024 * 1024;
const TICK: Duration = Duration::from_millis(20);

/// Warum ein Programm nicht von selbst geendet hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    Cancelled,
    TimedOut,
}

#[derive(Debug)]
pub struct Finished {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub stopped: Option<Stopped>,
}

/// Beendet das Programm samt allem, was es gestartet hat.
fn stop(child: &mut Child) {
    #[cfg(unix)]
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stderr(Stdio::null())
        .status();
    #[cfg(windows)]
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
}

/// Startet `command` (von [`super::command`], führt also seine eigene
/// Prozessgruppe) und wartet auf das Ende.
pub fn finish(
    mut command: Command,
    input: Option<Vec<u8>>,
    limit: Duration,
    cancel: &AtomicBool,
) -> io::Result<Finished> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // Wer nicht liest, darf uns nicht aufhalten.
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let stdout = child.stdout.take().expect("stdout ist umgeleitet");
    let stderr = child.stderr.take().expect("stderr ist umgeleitet");
    let out = std::thread::spawn(move || read_capped(stdout, MAX_OUTPUT));
    let err = std::thread::spawn(move || read_capped(stderr, MAX_OUTPUT));
    let started = Instant::now();
    let mut stopped = None;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if stopped.is_none() {
            if cancel.load(Ordering::Relaxed) {
                stopped = Some(Stopped::Cancelled);
            } else if started.elapsed() > limit {
                stopped = Some(Stopped::TimedOut);
            }
            if stopped.is_some() {
                stop(&mut child);
            }
        }
        std::thread::sleep(TICK);
    };
    // Übrig gebliebene Kindprozesse würden die Ausgabe offen halten.
    #[cfg(unix)]
    stop(&mut child);
    Ok(Finished {
        success: status.success() && stopped.is_none(),
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
        stopped,
    })
}
