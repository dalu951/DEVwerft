//! Vertrauensprüfung (ADR-0051): zeigt, was Agenten in einem Projekt von selbst
//! ausführen könnten, und merkt sich die Freigabe.

use std::path::PathBuf;

use devwerft_core::trust::{self, Detail, Report, Seen, Trust};
use tauri::{AppHandle, Manager};

use super::blocking;

fn store(app: &AppHandle) -> Result<Trust, String> {
    let path = app.path();
    let config = path.app_config_dir().map_err(|e| e.to_string())?;
    let home = path.home_dir().map_err(|e| e.to_string())?;
    let copies = super::parallel::file(&config);
    Ok(Trust::new(config.join("trust.json"), home).with_copies(copies))
}

/// Schaltet die Prüfung beim Start der App ein, bevor ein Agent laufen kann.
pub fn activate(app: &AppHandle) -> Result<(), String> {
    trust::configure(store(app)?);
    Ok(())
}

#[tauri::command]
pub async fn trust_report(app: AppHandle, project: PathBuf) -> Result<Report, String> {
    let store = store(&app)?;
    blocking(move || Ok::<_, String>(store.report(&project))).await
}

#[tauri::command]
pub async fn trust_detail(
    app: AppHandle,
    project: PathBuf,
    path: String,
) -> Result<Detail, String> {
    let store = store(&app)?;
    blocking(move || store.detail(&project, &path)).await
}

/// `seen` ist genau das, was die Oberfläche gezeigt hat.
#[tauri::command]
pub async fn trust_approve(
    app: AppHandle,
    project: PathBuf,
    seen: Vec<Seen>,
) -> Result<Report, String> {
    let store = store(&app)?;
    let report = blocking(move || store.approve(&project, &seen)).await?;
    super::inbox::poke(&app);
    Ok(report)
}
