//! ECC-Manager: erkennt Node.js und ECC und liest den Doctor-Bericht von
//! `ecc-universal`. Devwerft baut ECC nicht nach (ADR-0003), sondern wertet nur
//! die offiziellen Werkzeuge aus. Der Skill-Browser installiert und entfernt
//! Skills ebenfalls nur über `ecc-universal` (ADR-0007).

mod manager;
mod report;
mod runner;
mod setup;
mod skills;

pub use manager::{EccManager, EccState, EccStatus, Health, NodeState, TargetStatus};
pub use report::{DoctorIssue, DoctorReport};
pub use runner::{CommandOutput, CommandRunner, RunError, SystemRunner};
pub use setup::{DEFAULT_PROFILE, Readiness, Setup, SetupError, SetupStep, readiness};
pub use skills::{
    HOME_TARGETS, PROJECT_TARGETS, RemovalPlan, Skill, SkillBrowser, SkillDetail, SkillError,
    SkillOverview, locate_package_root, target_prefixes,
};
