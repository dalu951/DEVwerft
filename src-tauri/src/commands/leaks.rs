//! Verratene Schlüssel finden und abhaken (ADR-0142). Die Schlüssel selbst
//! verlassen den Kern nie.

use std::path::PathBuf;

use devwerft_core::care::{LeakStore, Leaks, Verdict};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::care::now;

pub fn store(app: &AppHandle) -> Result<LeakStore, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(LeakStore::new(&dir.join("verratene-schluessel.json")))
}

/// Durchsucht die Dateien und alle noch nicht gelesenen Commits.
#[tauri::command]
pub async fn leaks_scan(app: AppHandle, project: PathBuf) -> Result<Leaks, String> {
    let store = store(&app)?;
    blocking(move || store.scan(&project)).await
}

/// Hält fest, dass der alte Schlüssel gesperrt oder der Fund harmlos ist. Ohne
/// `verdict` ist er wieder offen.
#[tauri::command]
pub async fn leaks_settle(
    app: AppHandle,
    project: PathBuf,
    id: String,
    verdict: Option<Verdict>,
) -> Result<Leaks, String> {
    let store = store(&app)?;
    blocking(move || store.settle(&project, &id, verdict, now())).await
}
