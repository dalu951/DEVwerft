//! Projekt-Anlage (ADR-0011): neue Projekte als „App oder Website“ oder als
//! „Spiel“ mit der Vorlage Claude Code Game Studios, ECC läuft immer darunter.

mod create;
mod prereq;

pub use create::{
    CreateError, CreatedProject, NewProject, ProjectKind, Template, create_project, project_kind,
    validate_name,
};
pub use prereq::{
    Host, InstallCommand, InstallError, InstallPlan, Os, Prerequisite, Tool, check_prerequisites,
    distro_ids, install_plan, run_install,
};
