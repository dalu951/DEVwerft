//! Wartet auf ein gestartetes Programm, ohne je hängen zu bleiben: mit
//! Zeitgrenze, abbrechbar und samt allem, was es selbst gestartet hat.

use std::io::{self, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::tree;
use crate::storage::read_ends;

const MAX_OUTPUT: usize = 1024 * 1024;
const TICK: Duration = Duration::from_millis(20);
/// So lange darf ein Programm nach einer Bitte noch aufräumen.
pub(crate) const GRACE: Duration = Duration::from_secs(5);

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

/// Startet `command` (von [`super::command`], führt also seine eigene
/// Prozessgruppe) und wartet auf das Ende. Was danach noch läuft, wird beendet.
pub fn finish(
    command: Command,
    input: Option<Vec<u8>>,
    limit: Duration,
    cancel: &AtomicBool,
) -> io::Result<Finished> {
    run(command, input, Some(limit), cancel, MAX_OUTPUT, false)
}

/// Wie [`finish`], für eigene Aufrufe wie `git push`: ohne Zeitgrenze, und wer
/// angehalten wird, darf seine Sperrdateien noch wegräumen.
pub(crate) fn finish_gently(
    command: Command,
    input: Option<Vec<u8>>,
    cancel: &AtomicBool,
) -> io::Result<Finished> {
    run(command, input, None, cancel, usize::MAX, true)
}

fn run(
    mut command: Command,
    input: Option<Vec<u8>>,
    limit: Option<Duration>,
    cancel: &AtomicBool,
    max_output: usize,
    gentle: bool,
) -> io::Result<Finished> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (mut child, tree) = if gentle {
        tree::spawn_own(&mut command)?
    } else {
        tree::spawn(&mut command)?
    };
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // Wer nicht liest, darf uns nicht aufhalten.
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let stdout = child.stdout.take().expect("stdout ist umgeleitet");
    let stderr = child.stderr.take().expect("stderr ist umgeleitet");
    let out = std::thread::spawn(move || read_ends(stdout, max_output));
    let err = std::thread::spawn(move || read_ends(stderr, max_output));
    let started = Instant::now();
    let mut stopped = None;
    let mut asked: Option<Instant> = None;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if stopped.is_none() {
            if cancel.load(Ordering::Relaxed) {
                stopped = Some(Stopped::Cancelled);
            } else if limit.is_some_and(|limit| started.elapsed() > limit) {
                stopped = Some(Stopped::TimedOut);
            }
            if stopped.is_some() && gentle {
                // Ohne eigene Prozessgruppe, daher nur das Programm selbst.
                // Seine Helfer, etwa für die Übertragung, enden danach.
                tree.remember();
                ask(&child);
                asked = Some(Instant::now());
            } else if stopped.is_some() {
                tree.kill();
            }
        }
        if asked.is_some_and(|since| since.elapsed() > GRACE) {
            tree.kill();
            asked = None;
        }
        std::thread::sleep(TICK);
    };
    // Übrig gebliebene Kindprozesse würden die Ausgabe offen halten. Eigene
    // Aufrufe hinterlassen dagegen gewollt Helfer (z. B. für die Anmeldung).
    if !gentle || stopped.is_some() {
        tree.kill();
    }
    Ok(Finished {
        success: status.success() && stopped.is_none(),
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
        stopped,
    })
}

#[cfg(unix)]
fn ask(child: &std::process::Child) {
    // SAFETY: Das Kind ist noch nicht abgeholt, seine Nummer also gültig.
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
}

/// Windows kennt keine Bitte; nach der Wartezeit wird beendet.
#[cfg(not(unix))]
fn ask(_child: &std::process::Child) {}
