//! Zustandsermittlung: Node.js-Version, ECC-Installation und Gesundheit je Harness.

use std::path::Path;

use serde::Serialize;

use super::report::{DoctorIssue, DoctorReport, DoctorResult};
use super::runner::{CommandOutput, CommandRunner};

/// ECC 2.2 setzt Node.js 18 oder neuer voraus.
const MIN_NODE_MAJOR: u32 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Health {
    Healthy,
    NeedsSetup,
    Warnings,
    Errors,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum NodeState {
    Missing,
    TooOld { version: String },
    Ok { version: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum EccState {
    /// Nicht geprüft, weil Node.js fehlt oder zu alt ist.
    Unknown,
    NotInstalled,
    Installed {
        version: String,
        targets: Vec<TargetStatus>,
    },
    /// `ecc` lief, aber die Ausgabe war nicht lesbar.
    Unreadable {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TargetStatus {
    pub target: String,
    pub adapter_id: String,
    pub health: Health,
    pub issues: Vec<DoctorIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EccStatus {
    pub node: NodeState,
    pub ecc: EccState,
    pub health: Health,
}

pub struct EccManager<'a, R: CommandRunner> {
    runner: &'a R,
}

impl<'a, R: CommandRunner> EccManager<'a, R> {
    pub fn new(runner: &'a R) -> Self {
        Self { runner }
    }

    /// Ermittelt den Gesamtzustand. Gibt nie einen Fehler zurück: jedes Problem
    /// wird als Zustand abgebildet, den die Oberfläche anzeigen kann.
    pub fn status(&self) -> EccStatus {
        self.status_in(None)
    }

    /// Wie [`EccManager::status`], sieht aber zusätzlich die ECC-Ziele, die im
    /// Projektordner `dir` liegen (z. B. Kimi Code, Antigravity CLI).
    pub fn status_in(&self, dir: Option<&Path>) -> EccStatus {
        let node = self.node_state();
        if !matches!(node, NodeState::Ok { .. }) {
            return EccStatus {
                node,
                ecc: EccState::Unknown,
                health: Health::Blocked,
            };
        }
        let ecc = self.ecc_state(dir);
        let health = overall_health(&ecc);
        EccStatus { node, ecc, health }
    }

    fn node_state(&self) -> NodeState {
        let Ok(output) = self.runner.run("node", &["--version"]) else {
            return NodeState::Missing;
        };
        match parse_node_version(&output.stdout) {
            Some((version, major)) if major >= MIN_NODE_MAJOR => NodeState::Ok { version },
            Some((version, _)) => NodeState::TooOld { version },
            None => NodeState::Missing,
        }
    }

    fn ecc_state(&self, dir: Option<&Path>) -> EccState {
        match self.runner.run_in(dir, "ecc", &["doctor", "--json"]) {
            Err(_) => EccState::NotInstalled,
            Ok(output) => interpret_doctor(&output),
        }
    }
}

fn parse_node_version(raw: &str) -> Option<(String, u32)> {
    let version = raw.trim().trim_start_matches('v');
    let major = version.split('.').next()?.parse().ok()?;
    Some((version.to_string(), major))
}

/// `ecc doctor` meldet Befunde auch über den Exit-Code, liefert aber trotzdem
/// JSON. Maßgeblich ist daher die Ausgabe, nicht der Exit-Code.
fn interpret_doctor(output: &CommandOutput) -> EccState {
    match DoctorReport::parse(&output.stdout) {
        Ok(report) => EccState::Installed {
            version: report.package_version.unwrap_or_default(),
            targets: report.results.iter().map(target_status).collect(),
        },
        Err(err) => EccState::Unreadable {
            reason: err.to_string(),
        },
    }
}

fn target_status(result: &DoctorResult) -> TargetStatus {
    TargetStatus {
        target: result.adapter.target.clone(),
        adapter_id: result.adapter.id.clone(),
        health: target_health(result),
        issues: result.issues.clone(),
    }
}

fn target_health(result: &DoctorResult) -> Health {
    let has = |severity: &str| result.issues.iter().any(|i| i.severity == severity);
    if has("error") || result.status == "error" {
        Health::Errors
    } else if has("warning") || result.status == "warning" {
        Health::Warnings
    } else {
        Health::Healthy
    }
}

fn overall_health(ecc: &EccState) -> Health {
    match ecc {
        EccState::Unknown => Health::Blocked,
        EccState::NotInstalled => Health::NeedsSetup,
        EccState::Unreadable { .. } => Health::Errors,
        EccState::Installed { targets, .. } if targets.is_empty() => Health::NeedsSetup,
        EccState::Installed { targets, .. } => targets
            .iter()
            .map(|t| t.health)
            .max()
            .unwrap_or(Health::Healthy),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_node_version;

    #[test]
    fn node_versionen_werden_gelesen() {
        assert_eq!(
            parse_node_version("v22.23.5\n"),
            Some(("22.23.5".into(), 22))
        );
        assert_eq!(parse_node_version("18.0.0"), Some(("18.0.0".into(), 18)));
        assert_eq!(parse_node_version(""), None);
        assert_eq!(parse_node_version("vabc"), None);
    }
}
