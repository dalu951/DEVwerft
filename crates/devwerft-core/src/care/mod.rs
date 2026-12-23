//! Repo-Pflege (ADR-0009): Abhängigkeiten, CI-Konfiguration und weitere
//! Pflegeaufgaben. Alles läuft lokal mit den Werkzeugen des jeweiligen Ökosystems.

pub mod autopilot;
mod ci;
mod deps;
mod ecosystem;
mod lockfiles;
mod packages;
pub(crate) mod publish;
mod release;
mod security;
mod tool;
mod triage;
pub mod watch;

pub use ci::{CiFile, CiSystem, ForgeFlavor, dependency_ci, security_ci};
pub use deps::{
    DepsError, Outdated, UpdateKind, UpdateOutcome, Updated, check_outdated, commit_updates,
    update_all,
};
pub use ecosystem::{Ecosystem, Project, detect_projects};
pub use lockfiles::{LockScan, LockedPackage, Unchecked, UncheckedReason, scan_packages};
pub use packages::{
    Cooldown, CooldownStore, Held, HoldReason, Inspector, PackageGate, explain_all,
};
pub(crate) use publish::git_command;
pub use publish::{GitAuth, GitPush, SystemGit, push_release};
pub use release::{
    Bump, ChangeEntry, ChangeGroup, ReleaseError, ReleaseOutcome, ReleasePlan, Version,
    create_release, latest_release_tag, plan_release, release_notes,
};
pub(crate) use security::mask_secrets;
pub use security::{
    SecretFinding, Severity, Vulnerability, find_secrets, find_vulnerabilities,
    scan_text as scan_secrets,
};
pub use tool::{DirRunner, SystemDirRunner};
pub use triage::{TriageItem, account_for_remote, parse_remote, suggest_labels, triage};
