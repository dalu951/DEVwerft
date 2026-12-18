use devwerft_core::ecc::{
    RemovalPlan, SkillBrowser, SkillError, SkillOverview, SystemRunner, locate_package_root,
};

use super::blocking;

/// Führt eine Skill-Aktion außerhalb des UI-Threads aus.
async fn with_browser<T, F>(action: F) -> Result<T, String>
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
        action(&browser)
    })
    .await
}

#[tauri::command]
pub async fn skills_overview(target: String) -> Result<SkillOverview, String> {
    with_browser(move |b| b.overview(&target)).await
}

#[tauri::command]
pub async fn skills_install(target: String, skill: String) -> Result<(), String> {
    with_browser(move |b| b.install(&target, &skill)).await
}

#[tauri::command]
pub async fn skills_removal_plan(target: String, skill: String) -> Result<RemovalPlan, String> {
    with_browser(move |b| b.removal_plan(&target, &skill)).await
}

#[tauri::command]
pub async fn skills_remove(target: String, skill: String) -> Result<RemovalPlan, String> {
    with_browser(move |b| b.remove(&target, &skill)).await
}
