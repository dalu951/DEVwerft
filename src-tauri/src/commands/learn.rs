//! Befehle für die Lernschleife (ADR-0021): Erkenntnisse der Agenten zeigen,
//! als Regeln in die `AGENTS.md` übernehmen, verwerfen oder für alle Projekte
//! freigeben. Das Lernen selbst läuft im Hintergrund über ECC.

use std::path::PathBuf;

use devwerft_core::ecc::{SystemRunner, locate_package_root};
use devwerft_core::learn::{
    AdoptedRule, Dismissed, Insight, Learning, LearningSwitch, adopt_rule, adopted_rules, data_dir,
    read_rules_file, remove_rule, rule_id_for, update_rule,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::blocking;

/// Alles für die Ansicht „Gelernt“ eines Projekts.
#[derive(Debug, Serialize)]
pub struct LearningOverview {
    /// Lernt im Hintergrund mit.
    pub enabled: bool,
    /// Warum keine Erkenntnisse gelesen werden konnten.
    pub problem: Option<String>,
    /// Neue Vorschläge (ohne übernommene und verworfene).
    pub insights: Vec<Insight>,
    /// Regeln in der `AGENTS.md`.
    pub rules: Vec<AdoptedRule>,
}

fn switch(app: &AppHandle) -> Result<LearningSwitch, String> {
    let home = app.path().home_dir().ok();
    data_dir(|key| std::env::var(key).ok(), home.as_deref())
        .map(LearningSwitch::new)
        .ok_or_else(|| "Kein Benutzerordner gefunden.".to_string())
}

fn dismissed(app: &AppHandle) -> Result<Dismissed, String> {
    app.path()
        .app_config_dir()
        .map(|dir| Dismissed::new(dir.join("learning.json")))
        .map_err(|err| err.to_string())
}

fn with_learning<T>(app: &AppHandle, work: impl FnOnce(&Learning<'_, SystemRunner>) -> T) -> T {
    let runner = SystemRunner;
    let home = app.path().home_dir().ok();
    let root = locate_package_root(&runner);
    let script = Learning::<SystemRunner>::locate_script(root.as_deref(), home.as_deref());
    work(&Learning::new(&runner, script))
}

#[tauri::command]
pub async fn learning_overview(
    app: AppHandle,
    project: PathBuf,
) -> Result<LearningOverview, String> {
    let switch = switch(&app)?;
    let dismissed = dismissed(&app)?;
    blocking(move || {
        let rules = adopted_rules(&project)?;
        let hidden = dismissed.list(&project)?;
        let (insights, problem) = match with_learning(&app, |l| l.insights(&project)) {
            Ok(list) => (list, None),
            Err(err) => (Vec::new(), Some(err.to_string())),
        };
        let insights = insights
            .into_iter()
            .filter(|i| !hidden.contains(&i.id) && !rules.iter().any(|r| r.id == i.id))
            .collect();
        Ok::<_, std::io::Error>(LearningOverview {
            enabled: switch.enabled(),
            problem,
            insights,
            rules,
        })
    })
    .await
}

#[tauri::command]
pub async fn learning_set_enabled(app: AppHandle, enabled: bool) -> Result<(), String> {
    let switch = switch(&app)?;
    blocking(move || switch.set_enabled(enabled)).await
}

/// Übernimmt eine Erkenntnis (oder eine eigene Regel ohne `id`).
#[tauri::command]
pub async fn learning_adopt(
    project: PathBuf,
    id: Option<String>,
    text: String,
) -> Result<AdoptedRule, String> {
    blocking(move || {
        let id = match id {
            Some(id) => id,
            None => rule_id_for(&project, &text)?,
        };
        adopt_rule(&project, &id, &text)?;
        adopted_rules(&project)?
            .into_iter()
            .find(|rule| rule.id == id)
            .ok_or_else(|| std::io::Error::other("Die Regel wurde nicht gespeichert."))
    })
    .await
}

#[tauri::command]
pub async fn learning_update_rule(
    project: PathBuf,
    id: String,
    text: String,
) -> Result<AdoptedRule, String> {
    blocking(move || update_rule(&project, &id, &text)).await
}

#[tauri::command]
pub async fn learning_raw_file(project: PathBuf) -> Result<String, String> {
    blocking(move || read_rules_file(&project)).await
}

#[tauri::command]
pub async fn learning_remove_rule(project: PathBuf, id: String) -> Result<(), String> {
    blocking(move || remove_rule(&project, &id)).await
}

#[tauri::command]
pub async fn learning_dismiss(app: AppHandle, project: PathBuf, id: String) -> Result<(), String> {
    let dismissed = dismissed(&app)?;
    blocking(move || dismissed.dismiss(&project, &id)).await
}

/// Gibt eine Erkenntnis für alle Projekte frei.
#[tauri::command]
pub async fn learning_share(app: AppHandle, project: PathBuf, id: String) -> Result<(), String> {
    blocking(move || with_learning(&app, |l| l.promote(&project, &id))).await
}
