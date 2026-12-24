//! Hinweis auf beiseitegelegte, beschädigte Dateien (ADR-0105).

use std::path::PathBuf;

use devwerft_core::damaged::{self, Damaged};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::projects::registry;

/// Überall, wo die App ihren Stand ablegt, auch neben Git in den Projekten.
fn places(app: &AppHandle) -> Result<Vec<PathBuf>, String> {
    let path = app.path();
    let data = path.app_data_dir().map_err(|e| e.to_string())?;
    let mut dirs = vec![
        path.app_config_dir().map_err(|e| e.to_string())?,
        data.join("ideas"),
        data,
    ];
    let known = registry(app)?.load().map_err(|e| e.to_string())?;
    dirs.extend(
        known
            .projects
            .iter()
            .flat_map(|project| damaged::in_project(&project.path)),
    );
    Ok(dirs)
}

/// Was seit der letzten Bestätigung beschädigt war.
#[tauri::command]
pub async fn damaged_list(app: AppHandle) -> Result<Vec<Damaged>, String> {
    blocking(move || Ok::<_, String>(damaged::list(&places(&app)?))).await
}

/// Der Mensch hat den Hinweis auf `copies` gelesen.
#[tauri::command]
pub async fn damaged_confirm(app: AppHandle, copies: Vec<PathBuf>) -> Result<(), String> {
    blocking(move || damaged::confirm(&places(&app)?, &copies).map_err(|e| e.to_string())).await
}
