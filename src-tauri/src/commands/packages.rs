//! Wartefrist für neue Paketversionen (ADR-0052).

use std::path::Path;

use chrono::Utc;
use devwerft_core::care::{Cooldown, CooldownStore, Inspector};
use devwerft_core::forge::UreqClient;
use tauri::{AppHandle, Manager};

use super::blocking;

fn store(app: &AppHandle) -> Result<CooldownStore, String> {
    app.path()
        .app_config_dir()
        .map(|dir| CooldownStore::new(dir.join("wartefrist.json")))
        .map_err(|err| err.to_string())
}

pub fn cooldown(app: &AppHandle) -> Cooldown {
    store(app).map(|store| store.load()).unwrap_or_default()
}

/// Prüft Aktualisierungen des Projekts unter `root`.
pub fn inspector<'a>(cooldown: Cooldown, http: &'a UreqClient, root: &Path) -> Inspector<'a> {
    Inspector::new(http, cooldown, Utc::now()).with_registries_of(root)
}

#[tauri::command]
pub async fn cooldown_get(app: AppHandle) -> Result<Cooldown, String> {
    let store = store(&app)?;
    blocking(move || Ok::<_, String>(store.load())).await
}

#[tauri::command]
pub async fn cooldown_save(app: AppHandle, cooldown: Cooldown) -> Result<(), String> {
    let store = store(&app)?;
    blocking(move || store.save(cooldown)).await
}
