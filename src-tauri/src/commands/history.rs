//! Sitzungsverlauf und Verbrauch (ADR-0018). Beides liegt nur lokal im
//! Datenordner der App.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use devwerft_core::diagnostics;
use devwerft_core::git::Repo;
use devwerft_core::harness::HarnessKind;
use devwerft_core::history::{
    Books, BudgetBlock, BudgetConfig, BudgetRule, BudgetStop, BudgetStore, HistoryStore, Kind,
    Meter, SessionRecord, SessionStatus, SessionSummary, Summary, UsageLedger, UsageSummary,
};
use tauri::{AppHandle, Manager, State};

use super::archive::archive;
use super::blocking;
use super::sessions::Sessions;

/// So viele Einträge zeigt „Sitzungen“.
const RECENT: usize = 10;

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

/// Budget und Verbrauch der App, von allen Läufen geteilt (ADR-0049).
pub fn books(app: &AppHandle) -> Result<Arc<Books>, String> {
    Ok(Books::new(&budget_file(app)?, &usage_file(app)?))
}

/// Das Projekt, zu dem ein Ordner zählt: Arbeitskopien (ADR-0019) gehören zum
/// Hauptprojekt. Sonst bleibt es beim Ordner selbst, denn unter ihm steht das
/// Projekt in der Liste und im Budget.
pub fn project_of(dir: &Path) -> PathBuf {
    Repo::open(dir)
        .and_then(|repo| Ok((repo.info()?.root, repo.main_root()?)))
        .ok()
        .filter(|(own, main)| own != main)
        .map_or_else(|| dir.to_path_buf(), |(_, main)| main)
}

/// `true`, wenn der Mensch dem Start trotz aufgebrauchtem Budget zugestimmt hat.
pub fn rule(over_budget: Option<bool>) -> BudgetRule {
    if over_budget == Some(true) {
        BudgetRule::Approved
    } else {
        BudgetRule::Strict
    }
}

/// Der Zähler, den jeder Agentenlauf braucht. Er prüft das Budget vor dem Start
/// und schreibt den Verbrauch auf.
pub fn meter(
    app: &AppHandle,
    dir: &Path,
    harness: HarnessKind,
    kind: &'static str,
    rule: BudgetRule,
) -> Meter {
    let model = super::models::model_name(app, harness);
    app.state::<Arc<Books>>()
        .meter(&project_of(dir), harness, model, kind, rule)
}

/// Fehler, wenn ein Monatsbudget (gesamt oder für dieses Projekt) aufgebraucht
/// ist. Arbeit ohne Aufsicht fragt schon vor ihrer Vorbereitung.
pub fn within_budget(app: &AppHandle, dir: &Path) -> Result<(), String> {
    app.state::<Arc<Books>>()
        .check(&project_of(dir))
        .map_err(|stop| stop.to_string())
}

/// Welche Grenze erreicht ist, damit die Oberfläche vor dem Start nachfragen
/// kann. Ohne `project` zählt nur das Budget für alles.
#[tauri::command]
pub async fn usage_budget_check(
    app: AppHandle,
    project: Option<PathBuf>,
) -> Result<Option<BudgetBlock>, String> {
    blocking(move || {
        let project = project.map(|p| project_of(&p)).unwrap_or_default();
        match app.state::<Arc<Books>>().check(&project) {
            Ok(()) => Ok(None),
            Err(BudgetStop::Exceeded(block)) => Ok(Some(block)),
            Err(stop) => Err(stop.to_string()),
        }
    })
    .await
}

/// Sitzungen eines Projekts für die kurzen Listen, neueste zuerst.
pub fn sessions_of(
    app: &AppHandle,
    project: &Path,
    live: &[String],
) -> Result<Vec<SessionSummary>, String> {
    let list = archive(app)?
        .list(Some(Kind::Session), Some(project), live)
        .map(|items| {
            items
                .into_iter()
                .filter_map(|item| match item.summary {
                    Summary::Session(s) => Some(s),
                    Summary::Flow(_) => None,
                })
                .collect()
        });
    let list = match list {
        Ok(list) => list,
        Err(err) => {
            diagnostics::fault("Verzeichnis des Verlaufs nicht nutzbar", err);
            HistoryStore::new(&history_dir(app)?).list(project, live)
        }
    };
    Ok(recent(list, |s| s.status))
}

#[tauri::command]
pub async fn history_list(
    app: AppHandle,
    project: PathBuf,
    sessions: State<'_, Sessions>,
) -> Result<Vec<SessionSummary>, String> {
    let live = sessions.live_ids();
    blocking(move || sessions_of(&app, &project, &live)).await
}

/// Die Listen in „Sitzungen“ zeigen nur die letzten Einträge und alles, was
/// läuft. Der ganze Verlauf steht im Bereich „Verlauf“.
pub fn recent<T>(list: Vec<T>, status: impl Fn(&T) -> SessionStatus) -> Vec<T> {
    let mut place = 0;
    list.into_iter()
        .filter(|item| {
            place += 1;
            place <= RECENT || status(item) == SessionStatus::Running
        })
        .collect()
}

#[tauri::command]
pub async fn history_get(app: AppHandle, id: String) -> Result<SessionRecord, String> {
    let dir = history_dir(&app)?;
    blocking(move || HistoryStore::new(&dir).load(&id)).await
}

/// Verbrauch ab `since` und vor `until` (Unix-Sekunden), optional nur für ein Projekt.
#[tauri::command]
pub async fn usage_summary(
    app: AppHandle,
    since: Option<i64>,
    until: Option<i64>,
    project: Option<PathBuf>,
) -> Result<UsageSummary, String> {
    let file = usage_file(&app)?;
    blocking(move || {
        let ledger = UsageLedger::new(&file);
        match until {
            Some(until) => ledger.between(since, until, project.as_deref()),
            None => Ok(ledger.summary(since, project.as_deref())),
        }
        .map_err(|e| e.to_string())
    })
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
    blocking(move || BudgetStore::new(&file).save(&config)).await?;
    super::inbox::poke(&app);
    Ok(())
}

#[tauri::command]
pub async fn usage_export_csv(
    app: AppHandle,
    since: Option<i64>,
    until: Option<i64>,
    project: Option<PathBuf>,
) -> Result<String, String> {
    let file = usage_file(&app)?;
    blocking(move || {
        Ok::<_, String>(UsageLedger::new(&file).export_csv(since, until, project.as_deref()))
    })
    .await
}
