use devwerft_core::ecc::{
    EccManager, EccStatus, RemovalPlan, SkillBrowser, SkillError, SkillOverview, SystemRunner,
    locate_package_root,
};

/// Liefert den ECC-Zustand an die Oberfläche. Die externen Aufrufe blockieren,
/// deshalb laufen sie außerhalb des UI-Threads.
#[tauri::command]
async fn ecc_status() -> Result<EccStatus, String> {
    tauri::async_runtime::spawn_blocking(|| EccManager::new(&SystemRunner).status())
        .await
        .map_err(|err| format!("ECC-Prüfung abgebrochen: {err}"))
}

/// Führt eine Skill-Aktion außerhalb des UI-Threads aus.
async fn with_browser<T, F>(action: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&SkillBrowser<'_, SystemRunner>) -> Result<T, SkillError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let runner = SystemRunner;
        let mut browser = SkillBrowser::new(&runner);
        if let Some(root) = locate_package_root(&runner) {
            browser = browser.with_package_root(root);
        }
        action(&browser).map_err(|err| err.to_string())
    })
    .await
    .map_err(|err| format!("Skill-Aktion abgebrochen: {err}"))?
}

#[tauri::command]
async fn skills_overview(target: String) -> Result<SkillOverview, String> {
    with_browser(move |b| b.overview(&target)).await
}

#[tauri::command]
async fn skills_install(target: String, skill: String) -> Result<(), String> {
    with_browser(move |b| b.install(&target, &skill)).await
}

#[tauri::command]
async fn skills_removal_plan(target: String, skill: String) -> Result<RemovalPlan, String> {
    with_browser(move |b| b.removal_plan(&target, &skill)).await
}

#[tauri::command]
async fn skills_remove(target: String, skill: String) -> Result<RemovalPlan, String> {
    with_browser(move |b| b.remove(&target, &skill)).await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            ecc_status,
            skills_overview,
            skills_install,
            skills_removal_plan,
            skills_remove
        ])
        .run(tauri::generate_context!())
        .expect("Devwerft konnte nicht gestartet werden");
}
