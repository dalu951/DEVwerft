//! Programme in einem bestimmten Ordner ausführen. Wie beim ECC-Runner wird nie
//! eine Shell gestartet: Programm und Argumente gehen getrennt an das System.

use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::ecc::{CommandOutput, RunError};
use crate::process::HeldOutput;
use crate::sandbox::{self, Job, Stopped};

/// So lange darf ein Paketwerkzeug höchstens rechnen und laden.
const LIMIT: Duration = Duration::from_secs(10 * 60);

/// Wo und womit ein Werkzeug abgeschottet läuft.
pub struct Apart<'a> {
    pub dir: &'a Path,
    /// Darf zusätzlich gelesen werden, etwa der Rest einer Projektkopie.
    pub reads: &'a Path,
    pub env: &'a [(String, String)],
}

pub trait DirRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError>;

    /// Wie `run_in`, aber abgeschottet: für Werkzeuge, die dabei Code aus dem
    /// Projekt oder aus Paketen ausführen können. Die Vorgabe genügt für
    /// Attrappen, echte Ausführer müssen sie ersetzen.
    fn run_apart(
        &self,
        place: &Apart<'_>,
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        self.run_in(place.dir, program, args)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemDirRunner;

impl DirRunner for SystemDirRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let found = crate::harness::resolve(program);
        let mut command = crate::process::command(&found.name);
        command
            .args(found.args(args.iter().map(|a| a.to_string())))
            .current_dir(dir);
        finish(program, command.held_output())
    }

    fn run_apart(
        &self,
        place: &Apart<'_>,
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        run_apart(place, program, args, &AtomicBool::new(false))
    }
}

/// Der abgeschottete Start für alle echten Ausführer.
pub(crate) fn run_apart(
    place: &Apart<'_>,
    program: &str,
    args: &[&str],
    cancel: &AtomicBool,
) -> Result<CommandOutput, RunError> {
    let found = crate::harness::resolve(program);
    let reads: [PathBuf; 1] = [place.reads.to_path_buf()];
    let mut command = sandbox::command(&Job {
        program: &found.name,
        args: &found.args(args.iter().map(|a| a.to_string())),
        workdir: place.dir,
        harness: None,
        read_only: false,
        fenced: false,
        reads: &reads,
    })
    .map_err(|err| start_error(program, &err))?;
    command.envs(place.env.iter().map(|(name, value)| (name, value)));
    let done =
        sandbox::finish(command, None, LIMIT, cancel).map_err(|err| start_error(program, &err))?;
    match done.stopped {
        Some(Stopped::TimedOut) => Err(RunError::TimedOut(format!(
            "nach {} Minuten nicht fertig",
            LIMIT.as_secs() / 60
        ))),
        Some(Stopped::Cancelled) => Err(RunError::Io("Angehalten.".into())),
        None => Ok(CommandOutput {
            success: done.success,
            stdout: done.stdout,
            stderr: done.stderr,
        }),
    }
}

fn start_error(program: &str, err: &std::io::Error) -> RunError {
    if err.kind() == std::io::ErrorKind::NotFound {
        RunError::NotFound(program.to_string())
    } else {
        RunError::Io(err.to_string())
    }
}

fn finish(program: &str, output: std::io::Result<Output>) -> Result<CommandOutput, RunError> {
    let output = output.map_err(|err| start_error(program, &err))?;
    Ok(CommandOutput {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}
