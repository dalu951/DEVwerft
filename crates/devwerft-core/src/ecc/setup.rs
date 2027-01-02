//! Automatische Einrichtung: Devwerft sorgt selbst dafür, dass ECC für ein
//! Harness installiert und gesund ist, bevor eine Sitzung startet (ADR-0008).
//! Alles läuft über `npm` und die offiziellen `ecc`-Befehle (ADR-0003).

use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use super::manager::{EccManager, EccState, EccStatus, Health, NodeState};
use super::runner::{CommandOutput, CommandRunner, RunError};
use crate::harness::{HarnessKind, SetupChannel, SetupScope};
use crate::toolbox::{Tool, ToolboxError, explain_missing, package_folder};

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
    /// Das Harness wird je Projekt eingerichtet; das passiert beim ersten
    /// Start im jeweiligen Projektordner.
    PerProject,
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
                reason: ToolboxError::missing(Tool::Node.program()),
            };
        }
        NodeState::TooOld { version } => {
            return Readiness::Blocked {
                reason: format!(
                    "Node.js {version} ist zu alt. Unter „Einrichtung“ installiert DEVwerft dir ein neues."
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
            self.run_step(&step, &Plan::adapter(target), hooks)?;
        }
        Ok(self.check(target))
    }

    /// Prüft die Einrichtung für ein Harness. Harnesses, die je Projekt
    /// eingerichtet werden, brauchen `workdir`; ohne Ordner meldet die
    /// Prüfung [`Readiness::PerProject`].
    pub fn check_harness(&self, harness: HarnessKind, workdir: Option<&Path>) -> Readiness {
        let dir = match (harness.setup_scope(), workdir) {
            (SetupScope::Project, None) => {
                let status = EccManager::new(self.runner).status();
                return match readiness(&status, harness.ecc_target()) {
                    blocked @ Readiness::Blocked { .. } => blocked,
                    _ => Readiness::PerProject,
                };
            }
            (SetupScope::Project, Some(dir)) => Some(dir),
            (SetupScope::Home, _) => None,
        };
        let status = EccManager::new(self.runner).status_in(dir);
        if harness == HarnessKind::Codex {
            return self.codex_readiness(&status);
        }
        let found = readiness(&status, harness.ecc_target());
        if harness == HarnessKind::Claude
            && matches!(found, Readiness::NeedsSetup { .. })
            && !has_target(&status, harness.ecc_target())
        {
            match self.claude_plugin_ready() {
                Some(true) => return Readiness::Ready,
                Some(false) => {}
                None => {
                    return Readiness::Blocked {
                        reason: "Claude Code gibt gerade keine Auskunft über seine Plugins. Prüfe im Terminal, ob „claude plugin list“ läuft, und versuche es dann noch einmal.".into(),
                    };
                }
            }
        }
        found
    }

    /// Wer ECC selbst als Plugin in Claude Code hat, soll es nicht ein zweites
    /// Mal in den Benutzerordner bekommen. `ecc doctor` sieht Plugins nicht.
    /// `None`: Es ließ sich nicht feststellen, dann wird nichts eingerichtet.
    fn claude_plugin_ready(&self) -> Option<bool> {
        match self.runner.run("claude", &["plugin", "list", "--json"]) {
            Ok(out) if out.success => Some(claude_plugin_enabled(&out.stdout)),
            // Ältere Versionen kennen den Befehl oder `--json` noch nicht.
            Ok(out) if out.stderr.to_lowercase().contains("unknown") => Some(false),
            Err(RunError::NotFound(_)) => Some(false),
            _ => None,
        }
    }

    /// Richtet ECC für das Harness ein (bei Codex und Kimi Code über die
    /// geführte Installation von ECC 2.2) und prüft danach erneut.
    pub fn prepare_harness(
        &self,
        harness: HarnessKind,
        workdir: Option<&Path>,
        hooks: bool,
    ) -> Result<Readiness, SetupError> {
        let Readiness::NeedsSetup { steps } = self.check_harness(harness, workdir) else {
            return Ok(self.check_harness(harness, workdir));
        };
        let plan = Plan {
            target: harness.ecc_target(),
            guided: harness.setup_channel() == SetupChannel::Guided,
            dir: match harness.setup_scope() {
                SetupScope::Project => workdir,
                SetupScope::Home => None,
            },
        };
        // Was DEVwerft selbst ins Projekt legt, fragt danach nicht nach (ADR-0051).
        crate::trust::keep_paths(
            plan.dir,
            super::skills::target_prefixes(plan.target),
            || {
                steps
                    .iter()
                    .try_for_each(|step| self.run_step(step, &plan, hooks))
            },
        )?;
        Ok(self.check_harness(harness, workdir))
    }

    /// Codex verwaltet ECC als eigenes Plugin; `ecc doctor` sieht es nicht.
    fn codex_readiness(&self, status: &EccStatus) -> Readiness {
        match readiness(status, "codex") {
            Readiness::Blocked { reason } => return Readiness::Blocked { reason },
            Readiness::NeedsSetup { steps } if steps.contains(&SetupStep::InstallPackage) => {
                return Readiness::NeedsSetup { steps };
            }
            _ => {}
        }
        let enabled = self
            .runner
            .run("codex", &["plugin", "list"])
            .ok()
            .filter(|out| out.success)
            .is_some_and(|out| codex_plugin_enabled(&out.stdout));
        if enabled {
            Readiness::Ready
        } else {
            Readiness::NeedsSetup {
                steps: vec![SetupStep::InstallTarget],
            }
        }
    }

    fn run_step(&self, step: &SetupStep, plan: &Plan<'_>, hooks: bool) -> Result<(), SetupError> {
        let target = plan.target;
        let hook_flag = if hooks {
            "--enable-hooks"
        } else {
            "--no-hooks"
        };
        let (label, program, mut args): (&str, &str, Vec<&str>) = match step {
            SetupStep::InstallPackage => (
                "Installation der Agenten-Grundausstattung",
                "npm",
                vec!["install", "-g", "ecc-universal"],
            ),
            // Geführt: ECC 2.2 kümmert sich selbst um Plugin bzw. Projektordner.
            // Bei Codex ist es auch die Reparatur.
            SetupStep::InstallTarget | SetupStep::Repair if plan.guided => {
                let mut args = vec!["install", "--guided", "--harness", target];
                if target == "kimi" {
                    args.extend(["--profile", DEFAULT_PROFILE]);
                }
                args.extend(["--yes", "--json"]);
                ("Einrichtung des Agenten", "ecc", args)
            }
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
        let dir = match step {
            SetupStep::InstallPackage => None,
            _ => plan.dir,
        };
        let run = |args: &[&str]| {
            self.runner
                .run_in(dir, program, args)
                .map_err(|err| SetupError {
                    step: label.into(),
                    message: explain_missing(&err),
                })
        };
        let mut output = run(&args)?;
        // Der Ordner von npm gehört oft dem System, dann hilft unser eigener.
        if *step == SetupStep::InstallPackage
            && !output.success
            && [&output.stdout, &output.stderr]
                .iter()
                .any(|text| text.contains("EACCES") || text.contains("EPERM"))
            && let Some(folder) = package_folder()
        {
            let folder = folder.display().to_string();
            args.extend(["--prefix", &folder]);
            output = run(&args)?;
        }
        if !output.success {
            let cause = (*step == SetupStep::InstallPackage)
                .then(|| {
                    let text = format!("{}\n{}", output.stdout, output.stderr);
                    let place = package_folder().unwrap_or_else(|| "npm".into());
                    ToolboxError::npm_cause(&text, &place)
                })
                .flatten();
            return Err(SetupError {
                step: label.into(),
                message: cause.map_or_else(|| failure_text(&output), |cause| cause.to_string()),
            });
        }
        if plan.guided
            && let Some(message) = guided_failure(&output.stdout)
        {
            return Err(SetupError {
                step: label.into(),
                message,
            });
        }
        Ok(())
    }
}

/// Wie und wo ein Ziel eingerichtet wird.
struct Plan<'p> {
    target: &'p str,
    guided: bool,
    dir: Option<&'p Path>,
}

impl<'p> Plan<'p> {
    fn adapter(target: &'p str) -> Self {
        Self {
            target,
            guided: false,
            dir: None,
        }
    }
}

fn has_target(status: &EccStatus, target: &str) -> bool {
    matches!(&status.ecc, EccState::Installed { targets, .. }
        if targets.iter().any(|t| t.target == target))
}

/// `claude plugin list --json`: nur für alle Projekte geltende Plugins zählen.
fn claude_plugin_enabled(json: &str) -> bool {
    let Ok(Value::Array(plugins)) = serde_json::from_str(json.trim()) else {
        return false;
    };
    plugins.iter().any(|p| {
        let is = |key: &str, wanted: &str| p[key].as_str() == Some(wanted);
        p["id"].as_str().is_some_and(|id| id.starts_with("ecc@"))
            && p["enabled"] == Value::Bool(true)
            && !is("scope", "project")
            && !is("scope", "local")
    })
}

/// `codex plugin list`: eine Zeile `ecc@… installed, enabled …`.
fn codex_plugin_enabled(list: &str) -> bool {
    list.lines().any(|line| {
        let line = line.trim();
        line.starts_with("ecc@")
            && line.contains("installed")
            && line.contains("enabled")
            && !line.contains("disabled")
    })
}

/// Die geführte Installation meldet Teilerfolge im JSON statt im Exit-Code.
fn guided_failure(stdout: &str) -> Option<String> {
    let value: Value = serde_json::from_str(stdout.trim()).ok()?;
    let result = value.get("result")?;
    match result.get("status").and_then(Value::as_str) {
        Some("complete") | None => None,
        Some(_) => Some(
            result
                .pointer("/failure/message")
                .and_then(Value::as_str)
                .unwrap_or("Die Einrichtung wurde nicht abgeschlossen.")
                .to_string(),
        ),
    }
}

fn failure_text(output: &CommandOutput) -> String {
    let text = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    let lines: Vec<&str> = text.lines().rev().take(6).collect();
    let tail: Vec<&str> = lines.into_iter().rev().collect();
    if tail.is_empty() {
        "Ohne Meldung abgebrochen.".into()
    } else {
        tail.join("\n")
    }
}
