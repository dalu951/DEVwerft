//! Automatische Einrichtung: Devwerft sorgt selbst dafür, dass ECC für ein
//! Harness installiert und gesund ist, bevor eine Sitzung startet (ADR-0008).
//! Alles läuft über `npm` und die offiziellen `ecc`-Befehle (ADR-0003).

use serde::Serialize;

use super::manager::{EccManager, EccState, EccStatus, Health, NodeState};
use super::runner::{CommandOutput, CommandRunner, RunError};

/// Profil für neue Installationen: das ECC-Standardprofil für Entwicklung.
pub const DEFAULT_PROFILE: &str = "developer";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "kebab-case")]
pub enum SetupStep {
    /// `npm install -g ecc-universal`
    InstallPackage,
    /// `ecc install --target <harness> --profile developer`
    InstallTarget,
    /// `ecc repair --target <harness>`
    Repair,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Readiness {
    Ready,
    /// Devwerft kann das selbst beheben.
    NeedsSetup {
        steps: Vec<SetupStep>,
    },
    /// Braucht den Menschen, z. B. fehlendes Node.js.
    Blocked {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[error("{step} ist fehlgeschlagen: {message}")]
pub struct SetupError {
    pub step: String,
    pub message: String,
}

/// Leitet aus dem ECC-Zustand ab, was für `target` noch fehlt.
pub fn readiness(status: &EccStatus, target: &str) -> Readiness {
    match &status.node {
        NodeState::Missing => {
            return Readiness::Blocked {
                reason: "Node.js fehlt. Installiere Node.js 18 oder neuer von nodejs.org.".into(),
            };
        }
        NodeState::TooOld { version } => {
            return Readiness::Blocked {
                reason: format!(
                    "Node.js {version} ist zu alt. Installiere Version 18 oder neuer von nodejs.org."
                ),
            };
        }
        NodeState::Ok { .. } => {}
    }
    match &status.ecc {
        EccState::Unknown | EccState::NotInstalled | EccState::Unreadable { .. } => {
            Readiness::NeedsSetup {
                steps: vec![SetupStep::InstallPackage, SetupStep::InstallTarget],
            }
        }
        EccState::Installed { targets, .. } => match targets.iter().find(|t| t.target == target) {
            None => Readiness::NeedsSetup {
                steps: vec![SetupStep::InstallTarget],
            },
            Some(t) if t.health == Health::Errors => Readiness::NeedsSetup {
                steps: vec![SetupStep::Repair],
            },
            Some(_) => Readiness::Ready,
        },
    }
}

pub struct Setup<'a, R: CommandRunner> {
    runner: &'a R,
}

impl<'a, R: CommandRunner> Setup<'a, R> {
    pub fn new(runner: &'a R) -> Self {
        Self { runner }
    }

    pub fn check(&self, target: &str) -> Readiness {
        readiness(&EccManager::new(self.runner).status(), target)
    }

    /// Führt die nötigen Schritte aus und prüft danach erneut. `hooks` ist die
    /// ausdrückliche Zustimmung zu ECCs automatischen Prüfungen.
    pub fn prepare(&self, target: &str, hooks: bool) -> Result<Readiness, SetupError> {
        let Readiness::NeedsSetup { steps } = self.check(target) else {
            return Ok(self.check(target));
        };
        for step in steps {
            self.run_step(&step, target, hooks)?;
        }
        Ok(self.check(target))
    }

    fn run_step(&self, step: &SetupStep, target: &str, hooks: bool) -> Result<(), SetupError> {
        let hook_flag = if hooks {
            "--enable-hooks"
        } else {
            "--no-hooks"
        };
        let (label, program, args): (&str, &str, Vec<&str>) = match step {
            SetupStep::InstallPackage => (
                "Installation der Agenten-Grundausstattung",
                "npm",
                vec!["install", "-g", "ecc-universal"],
            ),
            SetupStep::InstallTarget => (
                "Einrichtung des Agenten",
                "ecc",
                vec![
                    "install",
                    "--target",
                    target,
                    "--profile",
                    DEFAULT_PROFILE,
                    hook_flag,
                    "--json",
                ],
            ),
            SetupStep::Repair => (
                "Reparatur des Agenten",
                "ecc",
                vec!["repair", "--target", target, "--json"],
            ),
        };
        let output = self.runner.run(program, &args).map_err(|err| SetupError {
            step: label.into(),
            message: match err {
                RunError::NotFound(p) => format!("Programm nicht gefunden: {p}"),
                RunError::Io(m) => m,
            },
        })?;
        if output.success {
            Ok(())
        } else {
            Err(SetupError {
                step: label.into(),
                message: failure_text(&output),
            })
        }
    }
}

fn failure_text(output: &CommandOutput) -> String {
    let text = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    if text.contains("EACCES") {
        return "Keine Schreibrechte für globale npm-Pakete. Richte ein npm-Präfix im Benutzerordner ein (npm config set prefix ~/.npm-global) oder nutze nvm.".into();
    }
    let lines: Vec<&str> = text.lines().rev().take(6).collect();
    let tail: Vec<&str> = lines.into_iter().rev().collect();
    if tail.is_empty() {
        "Ohne Meldung abgebrochen.".into()
    } else {
        tail.join("\n")
    }
}
