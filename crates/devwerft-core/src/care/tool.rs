//! Programme in einem bestimmten Ordner ausführen. Wie beim ECC-Runner wird nie
//! eine Shell gestartet: Programm und Argumente gehen getrennt an das System.

use std::path::Path;
use std::process::{Command, Output};

use crate::ecc::{CommandOutput, RunError};

pub trait DirRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemDirRunner;

impl DirRunner for SystemDirRunner {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let found = crate::harness::resolve(program);
        let mut command = Command::new(&found.name);
        command
            .args(found.args(args.iter().map(|a| a.to_string())))
            .current_dir(dir);
        finish(program, command.output())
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
