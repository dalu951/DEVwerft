//! Repo-Pflege (ADR-0009): Abhängigkeiten, CI-Konfiguration und weitere
//! Pflegeaufgaben. Alles läuft lokal mit den Werkzeugen des jeweiligen Ökosystems.

mod ci;
mod deps;
mod ecosystem;
mod security;
mod tool;

pub use ci::{CiFile, CiSystem, ForgeFlavor, dependency_ci, security_ci};
pub use deps::{DepsError, Outdated, UpdateKind, UpdateOutcome, check_outdated, update_all};
pub use ecosystem::{Ecosystem, Project, detect_projects};
pub use security::{
    LockedPackage, SecretFinding, Severity, Vulnerability, find_secrets, find_vulnerabilities,
    locked_packages,
};
pub use tool::{DirRunner, SystemDirRunner};
