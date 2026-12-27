//! Erklärt eine Auswahlfrage auf Klick in einfachen Worten (ADR-0107). Das
//! übernimmt der Agent, der sie gestellt hat, nur lesend.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use devwerft_core::explain::{Choice, Explanation, Kept, explain};
use devwerft_core::flow::HarnessAgent;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::BudgetRule;
use devwerft_core::logins::Watch;
use devwerft_core::project::Use;
use devwerft_core::trust;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::history::{meter, rule};
use super::link::SessionFeed;
use super::projects::Agents;
use super::sessions::already_ready;

/// `harness` nennt den Agenten hinter der Frage. Der Posteingang kennt nur die
/// Unterhaltung `record`.
#[tauri::command]
pub async fn explain_choice(
    app: AppHandle,
    project: PathBuf,
    harness: Option<HarnessKind>,
    record: Option<String>,
    choice: Choice,
    language: String,
    over_budget: Option<bool>,
) -> Result<Explanation, String> {
    blocking(move || {
        let harness = harness.map_or_else(|| asker(&app, record), Ok)?;
        run(&app, project, harness, choice, &language, rule(over_budget))
    })
    .await
}

/// Eine offene Frage aus einer Sitzung, vom Handy aus. Dort kann niemand einem
/// aufgebrauchten Budget zustimmen.
pub(super) fn request_from_afar(
    app: &AppHandle,
    session: u64,
    request: &str,
    nr: usize,
    language: &str,
) -> Result<Explanation, String> {
    let feed = app.state::<Arc<SessionFeed>>();
    let (project, record, choice) = feed.question(session, request, nr)?;
    let harness = asker(app, record)?;
    run(app, project, harness, choice, language, rule(None))
}

/// Eine Frage zum Bild von „Mein Produkt“, vom Handy aus.
pub(super) fn picture_from_afar(
    app: &AppHandle,
    project: PathBuf,
    seen: &str,
    nr: usize,
    language: &str,
) -> Result<Explanation, String> {
    let (harness, choice) = super::journey::question_from_afar(app, &project, seen, nr)?;
    run(app, project, harness, choice, language, rule(None))
}

/// Der Agent hinter der Unterhaltung `record`.
fn asker(app: &AppHandle, record: Option<String>) -> Result<HarnessKind, String> {
    let id = record.ok_or("Zu dieser Frage ist kein Agent bekannt.")?;
    let record = super::sessions::load(app, &id).map_err(|e| e.to_string())?;
    Ok(record.harness)
}

fn run(
    app: &AppHandle,
    project: PathBuf,
    harness: HarnessKind,
    choice: Choice,
    language: &str,
    rule: BudgetRule,
) -> Result<Explanation, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let kept = app.state::<Kept>();
    kept.get_or(&project, &choice, language, || {
        trust::check(&project).map_err(|e| e.to_string())?;
        // Wer gefragt hat, ist schon eingerichtet.
        already_ready(harness, &project)?;
        let meter = meter(app, &project, harness, "explain", rule);
        meter.allow().map_err(|stop| stop.to_string())?;
        let env = super::models::session_env(app, harness, &project, Watch::Present)?;
        let agents = app.state::<Arc<Agents>>().inner().clone();
        let key = format!("explain-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let _claim = agents.claim(key, "explain", &project, &choice.question, Use::Reads)?;
        let mut agent = HarnessAgent::new(
            harness,
            Autonomy::ReadOnly,
            project.clone(),
            Arc::new(AtomicBool::new(false)),
            meter,
        )
        .with_env(env);
        explain(&mut agent, &choice, language).map_err(|e| e.to_string())
    })
}
