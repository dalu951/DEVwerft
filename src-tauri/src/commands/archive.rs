//! Bereich „Verlauf“ (ADR-0066): suchen, Papierkorb, Aufräumregel, Sitzungen
//! aus dem Terminal und Übergabe an einen anderen Agenten.

use std::path::{Path, PathBuf};
use std::time::Duration;

use devwerft_core::diagnostics;
use devwerft_core::harness::HarnessKind;
use devwerft_core::history::handoff::{Language, State as ProjectState, flow_brief, session_brief};
use devwerft_core::history::{
    Amount, Amounts, Archive, FlowStore, HistoryStore, Item, ItemRef, Kind, SessionSummary,
    UsageLedger, adopt, is_valid_id,
};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::flow::{Flows, flows_dir};
use super::history::{history_dir, now, usage_file};
use super::sessions::Sessions;

/// So oft greift die Aufräumregel, solange die App läuft.
const TIDY_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Mehr Einträge auf einmal zeigt die Oberfläche nicht.
const MAX_PAGE: usize = 1_000;

pub fn archive(app: &AppHandle) -> Result<Archive, String> {
    let path = app.path();
    let text = |e: tauri::Error| e.to_string();
    Ok(Archive::new(
        &path.app_data_dir().map_err(text)?,
        // Nur ein Zwischenstand, deshalb nicht bei den Daten.
        &path.app_cache_dir().map_err(text)?.join("verlauf.sqlite"),
        &path.app_config_dir().map_err(text)?.join("verlauf.json"),
    ))
}

/// Verlaufs-IDs von allem, was gerade läuft.
fn live(app: &AppHandle) -> Vec<String> {
    let mut ids = app.state::<Sessions>().live_ids();
    ids.extend(app.state::<Flows>().live_ids());
    ids
}

/// Alle Sitzungen und Abläufe aller Projekte.
pub fn everything(app: &AppHandle) -> Result<Vec<Item>, String> {
    archive(app)?
        .list(None, None, &live(app))
        .map_err(|e| e.to_string())
}

/// Hält die Suche bereit und wendet die Aufräumregel an, falls der Nutzer eine
/// gewählt hat. Sie verschiebt nur in den Papierkorb.
pub fn start_keeper(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            let handle = app.clone();
            let done = blocking(move || {
                let archive = archive(&handle)?;
                archive.tidy(now(), &live(&handle)).map_err(text)?;
                super::checkpoints::sweep(&handle, &archive);
                archive.refresh().map_err(text)
            });
            if let Err(err) = done.await {
                diagnostics::fault("Verlauf nicht aufgeräumt", err);
            }
            tokio::time::sleep(TIDY_EVERY).await;
        }
    });
}

fn text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

#[derive(serde::Serialize)]
pub struct Page {
    items: Vec<Item>,
    /// Wie viele es insgesamt sind.
    total: usize,
}

/// Sitzungen und Abläufe, neueste zuerst. Ohne `project` aus allen Projekten.
#[tauri::command]
pub async fn archive_list(
    app: AppHandle,
    project: Option<PathBuf>,
    limit: usize,
) -> Result<Page, String> {
    blocking(move || {
        let mut items = archive(&app)?
            .list(None, project.as_deref(), &live(&app))
            .map_err(text)?;
        let total = items.len();
        items.truncate(limit.min(MAX_PAGE));
        Ok::<_, String>(Page { items, total })
    })
    .await
}

#[tauri::command]
pub async fn archive_search(
    app: AppHandle,
    query: String,
    project: Option<PathBuf>,
) -> Result<Vec<Item>, String> {
    blocking(move || {
        archive(&app)?
            .search(&query, project.as_deref(), &live(&app))
            .map_err(text)
    })
    .await
}

/// Legt einen Eintrag in den Papierkorb.
#[tauri::command]
pub async fn archive_discard(app: AppHandle, item: ItemRef) -> Result<(), String> {
    if live(&app).contains(&item.id) {
        return Err("Hier arbeitet gerade ein Agent. Halte ihn zuerst an.".into());
    }
    super::resume::cancel(&app, &item.id);
    blocking(move || archive(&app)?.discard(&item).map_err(text)).await
}

#[tauri::command]
pub async fn archive_trash(app: AppHandle) -> Result<Page, String> {
    blocking(move || {
        let mut items = archive(&app)?.trash().map_err(text)?;
        let total = items.len();
        items.truncate(MAX_PAGE);
        Ok::<_, String>(Page { items, total })
    })
    .await
}

#[tauri::command]
pub async fn archive_restore(app: AppHandle, item: ItemRef) -> Result<(), String> {
    blocking(move || archive(&app)?.restore(&item).map_err(text)).await
}

/// Entfernt endgültig aus dem Papierkorb. Nur nach Rückfrage in der Oberfläche.
#[tauri::command]
pub async fn archive_purge(app: AppHandle, items: Option<Vec<ItemRef>>) -> Result<usize, String> {
    blocking(move || {
        let archive = archive(&app)?;
        // Vorher merken: Danach nennt sie niemand mehr.
        let sets = archive.trashed_attachments();
        let sessions = archive.trashed_sessions();
        let removed = archive.purge(items.as_deref()).map_err(text)?;
        match sets {
            Ok(sets) => super::attachments::forget(&app, sets),
            // Den Rest holt das Aufräumen beim nächsten Start.
            Err(err) => diagnostics::fault("Anhänge nicht gelöscht", err),
        }
        match sessions {
            Ok(sessions) => super::checkpoints::forget(&app, &archive, sessions),
            Err(err) => diagnostics::fault("Stände nicht gelöscht", err),
        }
        Ok::<_, String>(removed)
    })
    .await
}

#[derive(serde::Serialize)]
pub struct Settings {
    after_days: Option<u32>,
    amounts: Amounts,
}

#[tauri::command]
pub async fn archive_settings(app: AppHandle) -> Result<Settings, String> {
    blocking(move || {
        let archive = archive(&app)?;
        Ok::<_, String>(Settings {
            after_days: archive.rule().map_err(text)?.after_days,
            amounts: archive.amounts().map_err(text)?,
        })
    })
    .await
}

/// Wie viel eine Frist jetzt in den Papierkorb legen würde.
#[tauri::command]
pub async fn archive_due(app: AppHandle, after_days: u32) -> Result<Amount, String> {
    blocking(move || {
        let (_, amount) = archive(&app)?
            .due(after_days, now(), &live(&app))
            .map_err(text)?;
        Ok::<_, String>(amount)
    })
    .await
}

/// Speichert die Regel und wendet sie gleich an. Liefert, wie viele Einträge in
/// den Papierkorb gekommen sind.
#[tauri::command]
pub async fn archive_set_rule(app: AppHandle, after_days: Option<u32>) -> Result<u64, String> {
    blocking(move || {
        let archive = archive(&app)?;
        archive.set_rule(after_days).map_err(text)?;
        archive.tidy(now(), &live(&app)).map_err(text)
    })
    .await
}

#[derive(serde::Serialize)]
pub struct Handoff {
    project: PathBuf,
    /// Der bisherige Agent.
    from: HarnessKind,
    brief: String,
}

/// Kurzfassung für einen anderen Agenten. Der Mensch prüft sie vor dem Start.
#[tauri::command]
pub async fn archive_handoff(
    app: AppHandle,
    item: ItemRef,
    language: Language,
) -> Result<Handoff, String> {
    blocking(move || {
        let state = |project: &Path, since| ProjectState::of(project, since);
        match item.kind {
            Kind::Session => {
                let record = HistoryStore::new(&history_dir(&app)?)
                    .load(&item.id)
                    .map_err(text)?;
                let state = state(&record.project, record.started_at);
                Ok::<_, String>(Handoff {
                    brief: session_brief(&record, state.as_ref(), language),
                    from: record.harness,
                    project: record.project,
                })
            }
            Kind::Flow => {
                let record = FlowStore::new(&flows_dir(&app)?)
                    .load(&item.id)
                    .map_err(text)?;
                let state = state(&record.project, record.started_at);
                Ok(Handoff {
                    brief: flow_brief(&record, state.as_ref(), language),
                    from: record.harness,
                    project: record.project,
                })
            }
        }
    })
    .await
}

/// Unterhaltungen aus dem Terminal, die noch nicht zum Verlauf gehören.
#[tauri::command]
pub async fn terminal_offers(
    app: AppHandle,
    project: PathBuf,
) -> Result<Vec<adopt::Offer>, String> {
    blocking(move || {
        let home = app.path().home_dir().map_err(text)?;
        let ledger = UsageLedger::new(&usage_file(&app)?);
        adopt::offers(&home, &project, &archive(&app)?, &ledger).map_err(text)
    })
    .await
}

/// Übernimmt eine Unterhaltung als Kopie in den Verlauf.
#[tauri::command]
pub async fn terminal_adopt(
    app: AppHandle,
    project: PathBuf,
    harness: HarnessKind,
    id: String,
    history_id: String,
) -> Result<SessionSummary, String> {
    blocking(move || {
        let store = HistoryStore::new(&history_dir(&app)?);
        if !is_valid_id(&history_id) || store.load(&history_id).is_ok() {
            return Err("Ungültige Sitzungs-ID.".to_string());
        }
        let home = app.path().home_dir().map_err(text)?;
        let record =
            adopt::adopt(&home, &project, harness, &id, &history_id, now()).map_err(text)?;
        store.save(&record).map_err(text)?;
        Ok(record.summary())
    })
    .await
}
