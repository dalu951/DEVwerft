//! Programme in einem bestimmten Ordner ausführen. Wie beim ECC-Runner wird nie
//! eine Shell gestartet: Programm und Argumente gehen getrennt an das System.

use std::path::Path;
use std::process::{Command, Output};

use crate::ecc::{CommandOutput, RunError};
use crate::sandbox::{self, Job};

pub trait DirRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemDirRunner;

impl DirRunner for SystemDirRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let mut command = Command::new(platform_program(program));
        command.args(args).current_dir(dir);
        finish(program, command.output())
    }
}

/// Wie [`SystemDirRunner`], aber abgeschottet (ADR-0043). Für alles, was Code
/// aus dem Projekt ausführt, den ein Agent geschrieben haben kann.
#[derive(Debug, Default, Clone, Copy)]
pub struct SandboxedDirRunner;

impl DirRunner for SandboxedDirRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let command = sandbox::command(&Job {
            program: &platform_program(program),
            args: &args,
            workdir: dir,
            harness: None,
            read_only: false,
            reads: &[],
        });
        finish(program, command.and_then(|mut c| c.output()))
    }
}

fn finish(program: &str, output: std::io::Result<Output>) -> Result<CommandOutput, RunError> {
    let output = output.map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            RunError::NotFound(program.to_string())
        } else {
            RunError::Io(err.to_string())
        }
    })?;
    Ok(CommandOutput {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Node-Werkzeuge liegen unter Windows als `.cmd`-Datei vor.
fn platform_program(program: &str) -> String {
    if cfg!(windows) && matches!(program, "npm" | "pnpm" | "yarn") {
        format!("{program}.cmd")
    } else {
        program.to_string()
    }
}
