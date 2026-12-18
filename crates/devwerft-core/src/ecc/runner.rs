//! Abstraktion für externe Programme. Es wird nie eine Shell gestartet:
//! Programm und Argumente gehen getrennt an das Betriebssystem.

use std::process::Command;

/// Ergebnis eines beendeten Programms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Fehler beim Starten eines Programms.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    #[error("Programm nicht gefunden: {0}")]
    NotFound(String),
    #[error("Programm konnte nicht gestartet werden: {0}")]
    Io(String),
}

/// Führt ein Programm mit festen Argumenten aus.
pub trait CommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError>;
}

/// Echte Ausführung über das Betriebssystem.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let output = Command::new(platform_program(program))
            .args(args)
            .output()
            .map_err(|err| {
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
}

/// npm legt globale Befehle unter Windows als `.cmd`-Datei an, die `Command`
/// ohne Endung nicht findet.
fn platform_program(program: &str) -> String {
    if cfg!(windows) && matches!(program, "ecc" | "npm") {
        format!("{program}.cmd")
    } else {
        program.to_string()
    }
}
