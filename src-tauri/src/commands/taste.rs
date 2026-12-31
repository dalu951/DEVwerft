//! Vorlieben für neue Produkte (ADR-0146): zeigen, merken, ändern. Die Regeln
//! stehen in `devwerft_core::journey::taste`.

use std::path::PathBuf;

use devwerft_core::design::DesignChoice;
use devwerft_core::journey::{Liking, Suggestion, TasteError, TasteStore, Topic, dress};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::journey::earlier;

pub fn store(app: &AppHandle) -> Result<TasteStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| TasteStore::new(&dir.join("vorlieben.json")))
        .map_err(|e| e.to_string())
}

#[derive(Debug, Serialize)]
pub struct TasteView {
    likings: Vec<Liking>,
    /// Was sich wiederholt und noch nicht beantwortet ist.
    suggestion: Option<Suggestion>,
}

#[tauri::command]
pub async fn taste_get(app: AppHandle, project: Option<PathBuf>) -> Result<TasteView, String> {
    blocking(move || {
        let store = store(&app)?;
        Ok::<_, String>(TasteView {
            suggestion: store
                .suggestion(&earlier(&app), project.as_deref())
                .map_err(|e| e.to_string())?,
            likings: store.list().map_err(|e| e.to_string())?,
        })
    })
    .await
}

/// Ändert die Liste und liefert die neue.
async fn change(
    app: AppHandle,
    work: impl FnOnce(&TasteStore) -> Result<(), TasteError> + Send + 'static,
) -> Result<Vec<Liking>, String> {
    blocking(move || {
        let store = store(&app)?;
        work(&store)
            .and_then(|()| store.list())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn taste_add(app: AppHandle, text: String) -> Result<Vec<Liking>, String> {
    change(app, move |store| store.add(&text)).await
}

#[tauri::command]
pub async fn taste_edit(app: AppHandle, id: String, text: String) -> Result<Vec<Liking>, String> {
    change(app, move |store| store.edit(&id, &text)).await
}

#[tauri::command]
pub async fn taste_remove(app: AppHandle, id: String) -> Result<Vec<Liking>, String> {
    change(app, move |store| store.remove(&id)).await
}

#[tauri::command]
pub async fn taste_decline(app: AppHandle, topic: Topic) -> Result<Vec<Liking>, String> {
    change(app, move |store| store.decline(topic)).await
}

/// Das gewählte Aussehen samt der Vorlieben, die dazu etwas sagen.
#[tauri::command]
pub async fn taste_dress(
    app: AppHandle,
    choice: DesignChoice,
    ids: Vec<String>,
) -> Result<DesignChoice, String> {
    blocking(move || {
        let likings = store(&app)?.chosen(&ids).map_err(|e| e.to_string())?;
        let topics: Vec<Topic> = likings.iter().filter_map(|l| l.topic).collect();
        Ok::<_, String>(dress(choice, &topics))
    })
    .await
}
