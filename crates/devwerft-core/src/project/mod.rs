//! Projekt-Anlage (ADR-0011): neue Projekte als „App oder Website“ oder als
//! „Spiel“ mit der Vorlage Claude Code Game Studios, ECC läuft immer darunter.
//! Dazu die Projektliste und die Startseite je Projekt (ADR-0016).

mod blocks;
mod create;
mod guide;
mod occupancy;
mod overview;
mod prereq;
mod registry;
mod templates;

pub(crate) use blocks::SERVER_FILES;
pub use blocks::{Block, add_block, node_is_enough};
pub use create::{
    CreateError, CreatedProject, NewProject, ProjectKind, Template, create_project, project_kind,
    validate_name,
};
pub use occupancy::{Occupancy, Occupant, Use};
pub use overview::{
    GitSummary, Hint, HintArea, Overview, RELEASE_AFTER_COMMITS, RoadmapSummary, STALE_BRANCH_DAYS,
    overview,
};
pub use prereq::{
    Host, InstallCommand, InstallError, InstallPlan, Os, Prerequisite, Tool, check_prerequisites,
    distro_ids, install_plan, run_install,
};
pub use registry::{
    ProjectEntry, ProjectList, ProjectRegistry, ProjectView, Projects, RegistryError, belongs_to,
};
pub use templates::{StarterInfo, StarterTemplate, package_slug, starter_infos, write_starter};
