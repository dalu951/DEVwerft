//! Sitzungsverlauf und Verbrauch (ADR-0018). Beides liegt nur lokal im
//! Datenordner der App.

use std::path::{Path, PathBuf};

use chrono::Datelike;
use devwerft_core::harness::{HarnessKind, Tokens};
use devwerft_core::history::{
    BudgetConfig, BudgetLevel, BudgetStore, HistoryStore, SessionRecord, SessionSummary,
    UsageEntry, UsageLedger, UsageSummary, evaluate_budget,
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

fn budget_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("budget.json"))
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
    kind: Option<&str>,
) {
    let entry = UsageEntry {
        at: now(),
        project: project.to_path_buf(),
        harness,
        model,
        cost_usd,
        tokens,
        kind: kind.map(String::from),
    };
    if let Err(err) = UsageLedger::new(ledger).record(&entry) {
        eprintln!("Verbrauch nicht gespeichert: {err}");
    }
}

/// Fehler, wenn das eingestellte Monatsbudget (gesamt oder für dieses Projekt)
/// aufgebraucht ist. Arbeit ohne Aufsicht hält sich strikt daran.
pub fn within_budget(app: &AppHandle, project: &Path) -> Result<(), String> {
    let config = BudgetStore::new(&budget_file(app)?)
        .load()
        .map_err(|e| e.to_string())?;
    let today = chrono::Local::now();
    let month = today
        .date_naive()
        .with_day(1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|t| t.and_local_timezone(chrono::Local).earliest())
        .map(|t| t.timestamp());
    let ledger = UsageLedger::new(&usage_file(app)?);
    let used_up = |limit: Option<f64>, scope: Option<&Path>| {
        limit
            .and_then(|limit| {
                let spent = ledger.summary(month, scope).total.cost_usd;
                evaluate_budget(spent, limit, config.warn_percent)
            })
            .filter(|status| status.level == BudgetLevel::Exceeded)
    };
    let own = config
        .per_project_usd
        .get(project.to_string_lossy().as_ref())
        .copied();
    match used_up(config.monthly_usd, None).or_else(|| used_up(own, Some(project))) {
        Some(status) => Err(format!(
            "{:.2} $ / {:.2} $",
            status.spent_usd, status.limit_usd
        )),
        None => Ok(()),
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

#[tauri::command]
pub async fn usage_budget_get(app: AppHandle) -> Result<BudgetConfig, String> {
    let file = budget_file(&app)?;
    blocking(move || BudgetStore::new(&file).load()).await
}

#[tauri::command]
pub async fn usage_budget_save(app: AppHandle, config: BudgetConfig) -> Result<(), String> {
    let file = budget_file(&app)?;
    blocking(move || BudgetStore::new(&file).save(&config)).await
}

#[tauri::command]
pub async fn usage_export_csv(
    app: AppHandle,
    since: Option<i64>,
    project: Option<PathBuf>,
) -> Result<String, String> {
    let file = usage_file(&app)?;
    blocking(move || Ok::<_, String>(UsageLedger::new(&file).export_csv(since, project.as_deref())))
        .await
}
