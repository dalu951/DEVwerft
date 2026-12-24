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
    let places = places(app)?;
    // Die Prüfung startet kurz ein Programm und muss das Fenster nicht aufhalten.
    std::thread::spawn(move || {
        sandbox::detect();
        prepare(&places);
    });
    Ok(())
}

/// Unter Windows bekommt das Konto der Agenten Zugang zu neuen Werkzeugen, bevor
/// der erste Auftrag darauf warten müsste.
fn prepare(places: &Sandbox) {
    #[cfg(windows)]
    if let Err(err) = places.prepare() {
        devwerft_core::diagnostics::fault("Werkzeuge der Agenten nicht freigegeben", err);
    }
    #[cfg(not(windows))]
    let _ = places;
}

#[derive(Debug, Serialize)]
pub struct SandboxStatus {
    pub level: Level,
    /// Einstellungen des Projekts, falls eines gewählt ist.
    pub project: Option<ProjectSandbox>,
    /// Ob sich das Netz auf erlaubte Ziele beschränken lässt.
    pub net: bool,
    /// Zuletzt abgelehnte Ziele des Projekts.
    pub blocked: Vec<String>,
    /// Der Schutz braucht hier eine Einrichtung (Windows).
    pub setup: bool,
}

#[tauri::command]
pub async fn sandbox_status(
    app: AppHandle,
    project: Option<PathBuf>,
) -> Result<SandboxStatus, String> {
    let places = places(&app)?;
    blocking(move || Ok::<_, String>(status(&places, project))).await
}

fn status(places: &Sandbox, project: Option<PathBuf>) -> SandboxStatus {
    let level = sandbox::detect();
    SandboxStatus {
        level,
        net: sandbox::filters_net(level),
        blocked: project
            .as_deref()
            .map(|p| places.blocked(p))
            .unwrap_or_default(),
        project: project.map(|p| places.store().get(&p)),
        setup: cfg!(windows),
    }
}

/// Richtet den Schutz ein (`on`) oder entfernt ihn wieder. Windows fragt dabei
/// nach Administratorrechten.
#[tauri::command]
pub async fn sandbox_setup(
    app: AppHandle,
    project: Option<PathBuf>,
    on: bool,
) -> Result<SandboxStatus, String> {
    let places = places(&app)?;
    let folder = app.path().app_config_dir().map_err(|e| e.to_string())?;
    blocking(move || {
        change(&folder, on)?;
        if sandbox::recheck() == Level::Limited && on {
            return Err(
                "Der Schutz ist eingerichtet, aber Windows startet damit kein Programm. Oft \
                 verbietet das eine Vorgabe der Firma oder ein Schutzprogramm."
                    .to_string(),
            );
        }
        prepare(&places);
        Ok(status(&places, project))
    })
    .await
}

#[cfg(windows)]
fn change(folder: &std::path::Path, on: bool) -> Result<(), String> {
    let done = if on {
        sandbox::setup(folder)
    } else {
        sandbox::remove(folder)
    };
    done.map_err(|e| e.to_string())
}

#[cfg(not(windows))]
fn change(_folder: &std::path::Path, _on: bool) -> Result<(), String> {
    Err("Auf diesem System braucht der Schutz keine Einrichtung.".into())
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
