//! Befehle der Roadmap. Die Roadmap liegt im Repository unter `.devwerft/`.

use std::path::PathBuf;

use chrono::Local;
use devwerft_core::roadmap::{
    Evidence, EvidenceKind, NextTask, Roadmap, next_tasks, store, task_blocked, task_finished,
    task_started,
};

use super::blocking;

/// Lädt die Roadmap des Repositorys (`null`, wenn es noch keine gibt).
#[tauri::command]
pub async fn roadmap_load(repo: String) -> Result<Option<Roadmap>, String> {
    blocking(move || store::load(&PathBuf::from(repo))).await
}

/// Die nächsten bearbeitbaren Aufgaben (Schnittstelle für den geführten Ablauf).
#[tauri::command]
pub async fn roadmap_next_tasks(
    repo: String,
    limit: Option<usize>,
) -> Result<Vec<NextTask>, String> {
    blocking(move || {
        let roadmap = store::load(&PathBuf::from(repo))?;
        Ok::<_, devwerft_core::roadmap::RoadmapError>(
            roadmap
                .map(|r| next_tasks(&r, limit.unwrap_or(3)))
                .unwrap_or_default(),
        )
    })
    .await
}

#[tauri::command]
pub async fn roadmap_task_started(
    repo: String,
    task: String,
    branch: Option<String>,
) -> Result<(), String> {
    let today = Local::now().date_naive();
    blocking(move || {
        store::update(&PathBuf::from(repo), |r| {
            task_started(r, &task, branch, today)
        })
    })
    .await
}

#[tauri::command]
pub async fn roadmap_task_finished(
    repo: String,
    task: String,
    kind: EvidenceKind,
    reference: String,
    note: Option<String>,
) -> Result<(), String> {
    let today = Local::now().date_naive();
    let evidence = Evidence {
        kind,
        reference,
        note: note.unwrap_or_default(),
    };
    blocking(move || {
        store::update(&PathBuf::from(repo), |r| {
            task_finished(r, &task, evidence, today)
        })
    })
    .await
}

#[tauri::command]
pub async fn roadmap_task_blocked(
    repo: String,
    task: String,
    reason: String,
) -> Result<(), String> {
    let today = Local::now().date_naive();
    blocking(move || {
        store::update(&PathBuf::from(repo), |r| {
            task_blocked(r, &task, &reason, today)
        })
    })
    .await
}
