//! Schutz der Agenten (ADR-0043): Stand dieses Rechners und Einstellungen je
//! Projekt.

use std::path::PathBuf;

use devwerft_core::sandbox::{self, Level, ProjectSandbox, Sandbox};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::blocking;

fn places(app: &AppHandle) -> Result<Sandbox, String> {
    let path = app.path();
    let text = |err: tauri::Error| err.to_string();
    Ok(Sandbox {
        home: path.home_dir().map_err(text)?,
        settings: path.app_config_dir().map_err(text)?.join("sandbox.json"),
        cache: path.app_data_dir().map_err(text)?.join("agenten-cache"),
    })
}

/// Schaltet den Schutz beim Start der App ein, bevor ein Agent laufen kann.
pub fn activate(app: &AppHandle) -> Result<(), String> {
    sandbox::configure(places(app)?);
    // Die Prüfung startet kurz ein Programm und muss das Fenster nicht aufhalten.
    std::thread::spawn(sandbox::detect);
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct SandboxStatus {
    pub level: Level,
    /// Einstellungen des Projekts, falls eines gewählt ist.
    pub project: Option<ProjectSandbox>,
}

#[tauri::command]
pub async fn sandbox_status(
    app: AppHandle,
    project: Option<PathBuf>,
) -> Result<SandboxStatus, String> {
    let store = places(&app)?.store();
    blocking(move || {
        Ok::<_, String>(SandboxStatus {
            level: sandbox::detect(),
            project: project.map(|p| store.get(&p)),
        })
    })
    .await
}

#[tauri::command]
pub async fn sandbox_save(
    app: AppHandle,
    project: PathBuf,
    settings: ProjectSandbox,
) -> Result<ProjectSandbox, String> {
    let store = places(&app)?.store();
    blocking(move || store.save(&project, &settings)).await
}
