use std::path::PathBuf;

use devwerft_core::ecc::{
    RemovalPlan, SkillBrowser, SkillDetail, SkillError, SkillOverview, SystemRunner,
    locate_package_root, target_prefixes,
};
use devwerft_core::trust;

use super::blocking;

/// Führt eine Skill-Aktion außerhalb des UI-Threads aus.
async fn with_browser<T, F>(project_dir: Option<PathBuf>, action: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&SkillBrowser<'_, SystemRunner>) -> Result<T, SkillError> + Send + 'static,
{
    blocking(move || {
        let runner = SystemRunner;
        let mut browser = SkillBrowser::new(&runner);
        if let Some(root) = locate_package_root(&runner) {
            browser = browser.with_package_root(root);
        }
        if let Some(dir) = project_dir {
            browser = browser.with_workdir(dir);
        }
        action(&browser)
    })
    .await
}

#[tauri::command]
pub async fn skills_overview(
    target: String,
    project_dir: Option<PathBuf>,
) -> Result<SkillOverview, String> {
    with_browser(project_dir, move |b| b.overview(&target)).await
}

#[tauri::command]
pub async fn skills_detail(
    target: String,
    skill: String,
    project_dir: Option<PathBuf>,
) -> Result<SkillDetail, String> {
    with_browser(project_dir, move |b| b.detail(&target, &skill)).await
}

#[tauri::command]
pub async fn skills_install(
    target: String,
    skill: String,
    project_dir: Option<PathBuf>,
) -> Result<(), String> {
    let dir = project_dir.clone();
    with_browser(project_dir, move |b| {
        let allowed = target_prefixes(&target);
        trust::keep_paths(dir.as_deref(), allowed, || b.install(&target, &skill))
    })
    .await
}

#[tauri::command]
pub async fn skills_removal_plan(
    target: String,
    skill: String,
    project_dir: Option<PathBuf>,
) -> Result<RemovalPlan, String> {
    with_browser(project_dir, move |b| b.removal_plan(&target, &skill)).await
}

#[tauri::command]
pub async fn skills_remove(
    target: String,
    skill: String,
    project_dir: Option<PathBuf>,
) -> Result<RemovalPlan, String> {
    let dir = project_dir.clone();
    with_browser(project_dir, move |b| {
        let allowed = target_prefixes(&target);
        trust::keep_paths(dir.as_deref(), allowed, || b.remove(&target, &skill))
    })
    .await
}
