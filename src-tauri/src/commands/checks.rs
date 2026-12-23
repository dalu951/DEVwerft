//! Zeitlimit für Prüfungen (ADR-0050) und der Ausführer, der es durchsetzt.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use devwerft_core::flow::{CheckLimit, CheckLimitStore};
use devwerft_core::journey::PatientRunner;
use tauri::{AppHandle, Manager};

use super::blocking;

fn store(app: &AppHandle) -> Result<CheckLimitStore, String> {
    app.path()
        .app_config_dir()
        .map(|dir| CheckLimitStore::new(dir.join("pruefungen.json")))
        .map_err(|err| err.to_string())
}

pub fn limit(app: &AppHandle) -> Duration {
    store(app)
        .map(|store| store.load())
        .unwrap_or_default()
        .duration()
}

/// Führt die Prüfungen eines bestehenden Projekts aus: abgeschottet, mit
/// Zeitlimit und anhaltbar.
pub fn runner(app: &AppHandle, cancel: &Arc<AtomicBool>) -> PatientRunner {
    PatientRunner::new(Arc::clone(cancel), limit(app))
}

#[tauri::command]
pub async fn check_limit_get(app: AppHandle) -> Result<CheckLimit, String> {
    let store = store(&app)?;
    blocking(move || Ok::<_, String>(store.load())).await
}

#[tauri::command]
pub async fn check_limit_save(app: AppHandle, limit: CheckLimit) -> Result<(), String> {
    let store = store(&app)?;
    blocking(move || store.save(limit)).await
}
