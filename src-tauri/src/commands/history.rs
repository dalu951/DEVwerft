//! Sitzungsverlauf und Verbrauch (ADR-0018). Beides liegt nur lokal im
//! Datenordner der App.

use std::path::{Path, PathBuf};

use devwerft_core::harness::{HarnessKind, Tokens};
use devwerft_core::history::{
    HistoryStore, SessionRecord, SessionSummary, UsageEntry, UsageLedger, UsageSummary,
};
use tauri::{AppHandle, Manager, State};

use super::blocking;
use super::sessions::Sessions;

pub fn history_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("history"))
        .map_err(|err| err.to_string())
}

pub fn usage_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("usage.jsonl"))
        .map_err(|err| err.to_string())
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Hält einen abgeschlossenen Agentenlauf im Verbrauch fest. Fehler beim
/// Schreiben dürfen die Arbeit nicht stören und werden nur geloggt.
pub fn record_usage(
    ledger: &Path,
    project: &Path,
    harness: HarnessKind,
    model: Option<String>,
    cost_usd: Option<f64>,
    tokens: Option<Tokens>,
) {
    let entry = UsageEntry {
        at: now(),
        project: project.to_path_buf(),
        harness,
        model,
        cost_usd,
        tokens,
    };
    if let Err(err) = UsageLedger::new(ledger).record(&entry) {
        eprintln!("Verbrauch nicht gespeichert: {err}");
    }
}

#[tauri::command]
pub async fn history_list(
    app: AppHandle,
    project: PathBuf,
    sessions: State<'_, Sessions>,
) -> Result<Vec<SessionSummary>, String> {
    let dir = history_dir(&app)?;
    let live = sessions.live_ids();
    blocking(move || Ok::<_, String>(HistoryStore::new(&dir).list(&project, &live))).await
}

#[tauri::command]
pub async fn history_get(app: AppHandle, id: String) -> Result<SessionRecord, String> {
    let dir = history_dir(&app)?;
    blocking(move || HistoryStore::new(&dir).load(&id)).await
}

#[tauri::command]
pub async fn history_delete(
    app: AppHandle,
    id: String,
    sessions: State<'_, Sessions>,
) -> Result<(), String> {
    if sessions.live_ids().contains(&id) {
        return Err("Die Sitzung läuft noch. Halte sie zuerst an.".into());
    }
    let dir = history_dir(&app)?;
    blocking(move || HistoryStore::new(&dir).delete(&id)).await
}

/// Verbrauch ab `since` (Unix-Sekunden), optional nur für ein Projekt.
#[tauri::command]
pub async fn usage_summary(
    app: AppHandle,
    since: Option<i64>,
    project: Option<PathBuf>,
) -> Result<UsageSummary, String> {
    let file = usage_file(&app)?;
    blocking(move || Ok::<_, String>(UsageLedger::new(&file).summary(since, project.as_deref())))
        .await
}
