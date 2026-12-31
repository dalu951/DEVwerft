//! Automationen aus Wiederholungen (ADR-0159): schaut im Hintergrund in den
//! Verlauf und bietet höchstens einmal in der Woche eine Automation an. Was sich
//! ähnelt und was abgelehnt ist, weiß `devwerft_core::automation::suggest`.

use std::path::PathBuf;
use std::time::Duration;

use devwerft_core::automation::Moment;
use devwerft_core::automation::suggest::{Suggestion, Suggestions};
use devwerft_core::diagnostics;
use tauri::{AppHandle, Manager};

use super::blocking;

/// Der Start der App geht vor.
const FIRST: Duration = Duration::from_secs(15);
const EVERY: Duration = Duration::from_secs(60 * 60);

fn store(app: &AppHandle) -> Result<Suggestions, String> {
    app.path()
        .app_data_dir()
        .map(|dir| Suggestions::new(&dir.join("automation-vorschlaege.json")))
        .map_err(|e| e.to_string())
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST);
        loop {
            match look(&app) {
                Ok(true) => super::inbox::poke(&app),
                Ok(false) => {}
                Err(err) => diagnostics::fault("Verlauf nicht nach Wiederholungen durchsucht", err),
            }
            std::thread::sleep(EVERY);
        }
    });
}

fn look(app: &AppHandle) -> Result<bool, String> {
    if !super::inbox::watches_repeats(app)? {
        return Ok(false);
    }
    let projects: Vec<PathBuf> = super::projects::registry(app)?
        .load()
        .map_err(|e| e.to_string())?
        .projects
        .into_iter()
        .map(|p| p.path)
        .collect();
    let automations = super::automation::all(app)?;
    store(app)?
        .look(
            &super::archive::archive(app)?,
            &projects,
            &automations,
            Moment::now(),
        )
        .map_err(|e| e.to_string())
}

/// Der offene Vorschlag, für welches Projekt auch immer.
pub fn open(app: &AppHandle) -> Result<Option<Suggestion>, String> {
    if !super::inbox::watches_repeats(app)? {
        return Ok(None);
    }
    store(app)?
        .open(
            &super::archive::archive(app)?,
            &super::automation::all(app)?,
        )
        .map_err(|e| e.to_string())
}

/// Der Vorschlag für dieses Projekt.
#[tauri::command]
pub async fn automation_suggestion(
    app: AppHandle,
    project: PathBuf,
) -> Result<Option<Suggestion>, String> {
    blocking(move || Ok::<_, String>(open(&app)?.filter(|s| s.project == project))).await
}

/// Abgelehnt oder übernommen: kommt nicht wieder.
#[tauri::command]
pub async fn automation_suggestion_settle(app: AppHandle, id: String) -> Result<(), String> {
    blocking(move || {
        store(&app)?.settle(&id).map_err(|e| e.to_string())?;
        super::inbox::poke(&app);
        Ok::<_, String>(())
    })
    .await
}
