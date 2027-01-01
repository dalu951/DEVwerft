//! Repo-Pflege (ADR-0009): Abhängigkeiten, CI-Konfiguration und weitere
//! Pflegeaufgaben. Alles läuft lokal mit den Werkzeugen des jeweiligen Ökosystems.

pub mod autopilot;
mod bom;
mod changelog;
mod ci;
mod deps;
mod ecosystem;
mod guide;
pub mod health;
pub(crate) mod leaks;
mod licenses;
mod lockfiles;
mod npm;
mod packages;
pub(crate) mod publish;
mod release;
mod requirements;
mod security;
mod tool;
mod triage;
pub mod watch;

pub(crate) use bom::bill_beside;
pub use bom::{Bom, bill_of_materials};
pub use changelog::release_notes;
pub use ci::{CiFile, CiSystem, ForgeFlavor, dependency_ci, security_ci};
pub use deps::{
    DepsError, Outdated, Skipped, UpdateKind, UpdateOutcome, Updated, check_outdated,
    commit_updates, commit_updates_within, is_pinned, update_all,
};
pub use ecosystem::{Ecosystem, Project, detect_projects};
pub use guide::{MissingInGuide, check_guides};
pub use leaks::{
    Guided, Leak, LeakError, LeakStore, Leaks, Origin, Place, Provider, Settled, Verdict,
};
pub use licenses::{
    LicenseGroup, LicenseTexts, Licenses, PackageLicense, Shelves, check_licenses, license_texts,
};
pub use lockfiles::{LockScan, LockedPackage, Unchecked, UncheckedReason, scan_packages};
pub(crate) use lockfiles::{Start, graph};
pub(crate) use npm::npm;
pub use packages::{
    Cooldown, CooldownStore, Held, HoldReason, Inspector, PackageGate, RaiseError, Scope, Step,
    Want, can_raise, close_holes, explain_all, locked_version, manifests_naming, raise, relock,
    steps,
};
pub(crate) use packages::{LOCKS, Snapshot, compatible, prerelease, snapshot};
pub use publish::{GitAuth, GitPush, SystemGit, push_release};
pub(crate) use publish::{git_command, git_command_for};
pub use release::{
    Bump, ChangeEntry, ChangeGroup, Prepared, RELEASE_AFTER_COMMITS, ReleaseError, ReleaseOutcome,
    ReleasePlan, Version, create_release, latest_release_tag, plan_release,
};
pub use security::mask_secrets;
pub(crate) use security::version_key;
pub use security::{
    SecretFinding, Severity, Vulnerability, find_secrets, find_vulnerabilities,
    scan_text as scan_secrets,
};
pub(crate) use tool::run_apart;
pub use tool::{Apart, DirRunner, SystemDirRunner};
pub use triage::{TriageItem, account_for_remote, parse_remote, suggest_labels, triage};
