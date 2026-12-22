//! Befehle der Projekt-Anlage (ADR-0011).

use std::path::{Path, PathBuf};

use devwerft_core::care::SystemDirRunner;
use devwerft_core::ecc::SystemRunner;
use devwerft_core::project::{
    CreatedProject, Host, InstallPlan, NewProject, Prerequisite, StarterInfo, Template, Tool,
    check_prerequisites, create_project, install_plan, run_install, starter_infos,
};
use serde::Serialize;

use super::blocking;

fn check() -> Vec<Prerequisite> {
    check_prerequisites(&SystemRunner, &Host::current(), Path::exists)
}

fn missing(list: &[Prerequisite]) -> Vec<Tool> {
    list.iter().filter(|p| !p.found).map(|p| p.tool).collect()
}

#[derive(Debug, Serialize)]
pub struct PrerequisiteReport {
    pub items: Vec<Prerequisite>,
    pub plan: InstallPlan,
}

fn report() -> PrerequisiteReport {
    let items = check();
    let plan = install_plan(&SystemRunner, &Host::current(), &missing(&items));
    PrerequisiteReport { items, plan }
}

#[tauri::command]
pub async fn project_prerequisites() -> Result<PrerequisiteReport, String> {
    blocking(|| Ok::<_, String>(report())).await
}

/// Installiert, was fehlt, und prüft danach erneut.
#[tauri::command]
pub async fn project_install_prerequisites() -> Result<PrerequisiteReport, String> {
    blocking(|| {
        let before = report();
        run_install(&SystemRunner, &before.plan).map_err(|e| e.to_string())?;
        Ok::<_, String>(report())
    })
    .await
}

#[tauri::command]
pub async fn project_create(request: NewProject) -> Result<CreatedProject, String> {
    blocking(move || {
        let git = check()
            .into_iter()
            .find(|p| p.tool == Tool::Git)
            .and_then(|p| p.program);
        create_project(
            &request,
            &SystemDirRunner,
            git.as_deref(),
            &Template::game_studios(),
        )
    })
    .await
}

/// Standardort für neue Projekte: `~/Projekte`, sonst der Benutzerordner.
#[tauri::command]
pub fn project_default_parent() -> Option<String> {
    let home = Host::current().home?;
    let projects: PathBuf = home.join("Projekte");
    Some(
        if projects.is_dir() { projects } else { home }
            .display()
            .to_string(),
    )
}

#[tauri::command]
pub fn project_starters() -> Vec<StarterInfo> {
    starter_infos()
}
