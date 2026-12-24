//! Erklärt eine Auswahlfrage auf Klick in einfachen Worten (ADR-0107). Das
//! übernimmt der Agent, der sie gestellt hat, nur lesend.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use devwerft_core::explain::{Choice, Explanation, explain};
use devwerft_core::flow::HarnessAgent;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::logins::Watch;
use devwerft_core::project::Use;
use devwerft_core::trust;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::history::{meter, rule};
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
    static NEXT: AtomicU64 = AtomicU64::new(0);
    blocking(move || {
        let harness = match (harness, record) {
            (Some(harness), _) => harness,
            (None, Some(id)) => {
                super::sessions::load(&app, &id)
                    .map_err(|e| e.to_string())?
                    .harness
            }
            (None, None) => return Err("Zu dieser Frage ist kein Agent bekannt.".to_string()),
        };
        trust::check(&project).map_err(|e| e.to_string())?;
        // Wer gefragt hat, ist schon eingerichtet.
        already_ready(harness, &project)?;
        let meter = meter(&app, &project, harness, "explain", rule(over_budget));
        meter.allow().map_err(|stop| stop.to_string())?;
        let env = super::models::session_env(&app, harness, &project, Watch::Present)?;
        let agents = app.state::<Arc<Agents>>().inner().clone();
        let key = format!("explain-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let _claim = agents.claim(key, "explain", &project, &choice.question, Use::Reads)?;
        let mut agent = HarnessAgent::new(
            harness,
            Autonomy::ReadOnly,
            project,
            Arc::new(AtomicBool::new(false)),
            meter,
        )
        .with_env(env);
        explain(&mut agent, &choice, &language).map_err(|e| e.to_string())
    })
    .await
}
