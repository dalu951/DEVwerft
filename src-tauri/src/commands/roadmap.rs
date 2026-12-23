//! Befehle der Roadmap. Die Roadmap liegt im Repository unter `.devwerft/`.

use std::path::PathBuf;

use chrono::{Local, NaiveDate};
use devwerft_core::forge::{PoliteClient, PrState, client_for};
use devwerft_core::roadmap::{
    Applied, Change, Draft, Evidence, EvidenceKind, NextTask, OpenPr, PlanRequest, Refresh,
    Roadmap, RoadmapError, TemplateImport, accept_draft, apply_agent_changes, check, discard_draft,
    edit, export_template_html, export_template_json, has_draft, import_template, load_draft,
    maintenance_brief, next_task_id, next_tasks, planning_brief, refresh, ripple_brief, schedule,
    store, task_blocked, task_finished, task_started,
};
use serde::Serialize;
use tauri::AppHandle;

use super::blocking;
use super::care::remote_account;
use super::forge::accounts_file;

fn today() -> NaiveDate {
    Local::now().date_naive()
}

/// Lädt die Roadmap des Repositorys (`null`, wenn es noch keine gibt).
#[tauri::command]
pub async fn roadmap_load(repo: String) -> Result<Option<Roadmap>, String> {
    blocking(move || store::load(&PathBuf::from(repo))).await
}

#[derive(Debug, Serialize)]
pub struct RefreshOut {
    #[serde(flatten)]
    pub refresh: Refresh,
    /// So viele offene PRs des Dienstes flossen in den Abgleich ein
    /// (`null`, wenn der Dienst nicht gefragt werden konnte).
    pub open_prs: Option<usize>,
    /// Warum der Dienst nicht gefragt werden konnte.
    pub pr_note: Option<String>,
}

/// Offene Pull Requests des Dienstes, dem `origin` gehört.
fn fetch_open_prs(accounts: &std::path::Path, repo: &str) -> Result<Vec<OpenPr>, String> {
    let (account, token, path) = remote_account(accounts, repo)?;
    let http = PoliteClient::default();
    let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
    let prs = forge
        .list_pull_requests(&path, PrState::Open)
        .map_err(|e| e.to_string())?;
    Ok(prs
        .into_iter()
        .map(|pr| OpenPr {
            number: pr.number,
            title: pr.title,
            url: pr.html_url,
            head: pr.head,
        })
        .collect())
}

/// Pflegelauf: Fortschritt aus Git und offenen PRs übernehmen, Termine
/// nachziehen, Plan prüfen. `null`, wenn es noch keine Roadmap gibt. Ohne
/// mitgegebene PRs fragt Devwerft den verbundenen Dienst; klappt das nicht,
/// läuft der Abgleich nur mit Git weiter.
#[tauri::command]
pub async fn roadmap_refresh(
    app: AppHandle,
    repo: String,
    open_prs: Option<Vec<OpenPr>>,
) -> Result<Option<RefreshOut>, String> {
    let today = today();
    let accounts = accounts_file(&app)?;
    blocking(move || {
        let root = PathBuf::from(&repo);
        if !store::path(&root).is_file() {
            return Ok(None);
        }
        let (prs, pr_note) = match open_prs {
            Some(prs) => (Some(prs), None),
            None => match fetch_open_prs(&accounts, &repo) {
                Ok(prs) => (Some(prs), None),
                Err(note) => (None, Some(note)),
            },
        };
        let count = prs.as_ref().map(Vec::len);
        match refresh(&root, prs.unwrap_or_default(), today) {
            Ok(refresh) => Ok(Some(RefreshOut {
                refresh,
                open_prs: count,
                pr_note,
            })),
            Err(RoadmapError::Missing) => Ok(None),
            Err(err) => Err(err.to_string()),
        }
    })
    .await
}

/// Liest eine Roadmap-Vorlage (HTML-Seite oder JSON-Datenblock) und macht sie
/// zur Roadmap des Repositorys. Eine vorhandene Roadmap bleibt als Version für
/// „Rückgängig“ erhalten.
#[tauri::command]
pub async fn roadmap_import(repo: String, file: String) -> Result<TemplateImport, String> {
    let today = today();
    blocking(move || {
        let text = std::fs::read_to_string(&file)
            .map_err(|e| format!("{file} konnte nicht gelesen werden: {e}"))?;
        let imported = import_template(&text, today).map_err(|e| e.to_string())?;
        store::save_version(&PathBuf::from(repo), &imported.roadmap).map_err(|e| e.to_string())?;
        Ok::<_, String>(imported)
    })
    .await
}

/// Schreibt die Roadmap im Format der Vorlage: `html` als eigenständige Seite,
/// `json` als Datenblock.
#[tauri::command]
pub async fn roadmap_export(repo: String, file: String, format: String) -> Result<(), String> {
    let today = today();
    blocking(move || {
        let roadmap = store::load(&PathBuf::from(repo))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| RoadmapError::Missing.to_string())?;
        let text = match format.as_str() {
            "html" => export_template_html(&roadmap, today),
            "json" => export_template_json(&roadmap, today).and_then(|v| {
                serde_json::to_string_pretty(&v).map_err(|e| RoadmapError::Format(e.to_string()))
            }),
            other => return Err(format!("Unbekanntes Format: {other}")),
        }
        .map_err(|e| e.to_string())?;
        std::fs::write(&file, text)
            .map_err(|e| format!("{file} konnte nicht geschrieben werden: {e}"))
    })
    .await
}

/// Arbeitsauftrag für das Harness, das aus Zielen und Zeiten einen Plan entwirft.
#[tauri::command]
pub fn roadmap_planning_brief(request: PlanRequest) -> Result<String, String> {
    request.validate().map_err(|e| e.to_string())?;
    Ok(planning_brief(&request))
}

/// Arbeitsauftrag für das Harness, die bestehende Roadmap zu pflegen.
#[tauri::command]
pub async fn roadmap_maintenance_brief(repo: String) -> Result<String, String> {
    let today = today();
    blocking(move || {
        let roadmap = store::load(&PathBuf::from(repo))?.ok_or(RoadmapError::Missing)?;
        let plan = schedule(&roadmap, today)?;
        let findings = check(&roadmap, &plan, today);
        Ok::<_, RoadmapError>(maintenance_brief(&roadmap, &findings))
    })
    .await
}

/// Liegt ein offener Entwurf vor (z. B. nach einem Neustart)?
#[tauri::command]
pub async fn roadmap_has_draft(repo: String) -> Result<bool, String> {
    blocking(move || Ok::<_, RoadmapError>(has_draft(&PathBuf::from(repo)))).await
}

/// Prüft und rechnet den Entwurf, den das Harness geschrieben hat.
#[tauri::command]
pub async fn roadmap_load_draft(
    repo: String,
    request: Option<PlanRequest>,
) -> Result<Draft, String> {
    let today = today();
    blocking(move || load_draft(&PathBuf::from(repo), request.as_ref(), today)).await
}

#[tauri::command]
pub async fn roadmap_accept_draft(
    repo: String,
    request: Option<PlanRequest>,
) -> Result<(), String> {
    let today = today();
    blocking(move || {
        let path = PathBuf::from(repo);
        let draft = load_draft(&path, request.as_ref(), today)?;
        accept_draft(&path, &draft, today)
    })
    .await
}

#[tauri::command]
pub async fn roadmap_discard_draft(repo: String) -> Result<(), String> {
    blocking(move || discard_draft(&PathBuf::from(repo))).await
}

/// Beantwortet eine offene Frage der Roadmap.
#[tauri::command]
pub async fn roadmap_answer_decision(
    repo: String,
    index: usize,
    answer: String,
) -> Result<(), String> {
    let today = today();
    blocking(move || {
        store::update(&PathBuf::from(repo), |r| {
            let answer = answer.trim().to_string();
            if answer.is_empty() {
                return Err(RoadmapError::Invalid("Die Antwort ist leer".into()));
            }
            let decision = r
                .decisions
                .get_mut(index)
                .ok_or_else(|| RoadmapError::Invalid("Unbekannte Frage".into()))?;
            decision.answer = Some(answer);
            decision.decided = Some(today);
            let text = format!("Entschieden: {}", decision.question);
            r.log(today, text);
            Ok(())
        })
    })
    .await
}

/// Die nächsten bearbeitbaren Aufgaben (Schnittstelle für den geführten Ablauf).
#[tauri::command]
pub async fn roadmap_next_tasks(
    repo: String,
    limit: Option<usize>,
) -> Result<Vec<NextTask>, String> {
    blocking(move || {
        let roadmap = store::load(&PathBuf::from(repo))?;
        Ok::<_, RoadmapError>(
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
    let today = today();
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
    let today = today();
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
    let today = today();
    blocking(move || {
        store::update(&PathBuf::from(repo), |r| {
            task_blocked(r, &task, &reason, today)
        })
    })
    .await
}

/// Ergebnis einer Änderung durch den Nutzer: was geändert wurde und, falls
/// nötig, der Auftrag zum Einplanen der Nachbarn davor und danach.
#[derive(Debug, Serialize)]
pub struct Edited {
    pub applied: Applied,
    pub ripple_brief: Option<String>,
}

/// Wendet Änderungen des Nutzers an (mit Sicherung für „Rückgängig“).
#[tauri::command]
pub async fn roadmap_edit(repo: String, changes: Vec<Change>) -> Result<Edited, String> {
    let today = today();
    blocking(move || {
        let (roadmap, applied) = edit(&PathBuf::from(repo), &changes, today)?;
        let ripple_brief = applied
            .needs_ripple
            .then(|| ripple_brief(&roadmap, &applied.lines, &applied.phases));
        Ok::<_, RoadmapError>(Edited {
            applied,
            ripple_brief,
        })
    })
    .await
}

/// Übernimmt die Änderungsliste, die der Agent beim Einplanen geschrieben hat.
#[tauri::command]
pub async fn roadmap_apply_agent_changes(repo: String) -> Result<Applied, String> {
    let today = today();
    blocking(move || apply_agent_changes(&PathBuf::from(repo), today)).await
}

/// Nimmt die letzte Änderung zurück.
#[tauri::command]
pub async fn roadmap_undo(repo: String) -> Result<(), String> {
    blocking(move || store::undo(&PathBuf::from(repo)).map(|_| ())).await
}

/// Wie viele Schritte sich zurücknehmen lassen.
#[tauri::command]
pub fn roadmap_undo_steps(repo: String) -> usize {
    store::undo_steps(&PathBuf::from(repo))
}

/// Nächste freie Aufgaben-ID.
#[tauri::command]
pub async fn roadmap_next_task_id(repo: String) -> Result<String, String> {
    blocking(move || {
        let roadmap = store::load(&PathBuf::from(repo))?.ok_or(RoadmapError::Missing)?;
        Ok::<_, RoadmapError>(next_task_id(&roadmap))
    })
    .await
}
