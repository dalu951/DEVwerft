//! Repo-Pflege (ADR-0009): Abhängigkeiten, CI-Konfiguration und weitere
//! Pflegeaufgaben. Alles läuft lokal mit den Werkzeugen des jeweiligen Ökosystems.

mod ci;
mod deps;
mod ecosystem;
mod tool;

pub use ci::{CiFile, ForgeFlavor, dependency_ci};
pub use deps::{DepsError, Outdated, UpdateKind, UpdateOutcome, check_outdated, update_all};
pub use ecosystem::{Ecosystem, Project, detect_projects};
pub use tool::{DirRunner, SystemDirRunner};
