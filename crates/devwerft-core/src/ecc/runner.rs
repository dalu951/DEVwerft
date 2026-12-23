//! Abstraktion für externe Programme. Es wird nie eine Shell gestartet:
//! Programm und Argumente gehen getrennt an das Betriebssystem.

use std::path::Path;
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
    /// Das Programm wurde nach Ablauf der Zeitgrenze beendet.
    #[error("Zeitlimit erreicht: {0}")]
    TimedOut(String),
}

/// Führt ein Programm mit festen Argumenten aus.
pub trait CommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError>;

    /// Wie [`CommandRunner::run`], aber im Ordner `dir` (z. B. für ECC-Ziele,
    /// die im Projekt liegen). Ohne eigene Umsetzung wird `dir` ignoriert.
    fn run_in(
        &self,
        dir: Option<&Path>,
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        let _ = dir;
        self.run(program, args)
    }

    /// Wie [`CommandRunner::run_in`], mit zusätzlichen Umgebungsvariablen.
    /// Ohne eigene Umsetzung wird `env` ignoriert.
    fn run_env(
        &self,
        dir: Option<&Path>,
        env: &[(&str, &str)],
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        let _ = env;
        self.run_in(dir, program, args)
    }
}

/// Echte Ausführung über das Betriebssystem.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        self.run_in(None, program, args)
    }

    fn run_in(
        &self,
        dir: Option<&Path>,
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        self.run_env(dir, &[], program, args)
    }

    fn run_env(
        &self,
        dir: Option<&Path>,
        env: &[(&str, &str)],
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        let mut command = Command::new(platform_program(program));
        command.args(args);
        command.envs(env.iter().copied());
        if let Some(dir) = dir {
            command.current_dir(dir);
        }
        let output = command.output().map_err(|err| {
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
    if cfg!(windows) && matches!(program, "ecc" | "npm" | "codex") {
        format!("{program}.cmd")
    } else {
        program.to_string()
    }
}
