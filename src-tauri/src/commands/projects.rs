//! Projekt-Zentrale (ADR-0016): Projektliste, Projektwechsel, Startseite je
//! Projekt und welche Agenten gerade in welchem Projekt arbeiten.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

use devwerft_core::forge::{CiStatus, ForgeKind, PoliteClient, PrState, PullRequest, client_for};
use devwerft_core::git::Repo;
use devwerft_core::project::{
    Overview, ProjectEntry, ProjectRegistry, Projects, belongs_to, overview,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use super::blocking;
use super::care::remote_account;
use super::forge::accounts_file;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

pub(crate) fn registry(app: &AppHandle) -> Result<ProjectRegistry, String> {
    app.path()
        .app_config_dir()
        .map(|dir| ProjectRegistry::new(&dir.join("projects.json")))
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn projects_list(app: AppHandle) -> Result<Projects, String> {
    let reg = registry(&app)?;
    blocking(move || reg.view()).await
}

/// Nimmt einen Ordner auf (oder wählt ihn, wenn er schon bekannt ist).
#[tauri::command]
pub async fn projects_add(
    app: AppHandle,
    path: String,
    name: Option<String>,
) -> Result<ProjectEntry, String> {
    let reg = registry(&app)?;
    blocking(move || reg.add(&PathBuf::from(path), name.as_deref(), now())).await
}

#[tauri::command]
pub async fn projects_activate(app: AppHandle, id: String) -> Result<ProjectEntry, String> {
    let reg = registry(&app)?;
    blocking(move || reg.activate(&id, now())).await
}

#[tauri::command]
pub async fn projects_rename(app: AppHandle, id: String, name: String) -> Result<(), String> {
    let reg = registry(&app)?;
    blocking(move || reg.rename(&id, &name)).await
}

/// Entfernt ein Projekt aus der Liste. Der Ordner bleibt unberührt.
#[tauri::command]
pub async fn projects_remove(app: AppHandle, id: String) -> Result<(), String> {
    let reg = registry(&app)?;
    blocking(move || reg.remove(&id)).await
}

/// Lokaler Teil der Startseite: Git-Stand, Roadmap, Pflege-Hinweise.
#[tauri::command]
pub async fn project_overview(path: String) -> Result<Overview, String> {
    blocking(move || {
        Ok::<_, String>(overview(
            &PathBuf::from(path),
            chrono::Local::now().date_naive(),
            now(),
        ))
    })
    .await
}

/// Was der Git-Dienst zum Projekt weiß. Fehlt ein Konto, steht der Grund in
/// `problem`, statt die Startseite mit einem Fehler zu blockieren.
#[derive(Debug, Serialize)]
pub struct RemoteOverview {
    pub kind: Option<ForgeKind>,
    pub repo: Option<String>,
    pub pull_requests: Vec<PullRequest>,
    /// CI-Status des aktuellen Commits.
    pub ci: Option<CiStatus>,
    pub ci_branch: Option<String>,
    pub problem: Option<String>,
    /// CI je Eintrag in `pull_requests`, soweit gefragt und bekannt.
    #[serde(skip)]
    pub pull_ci: Vec<Option<CiStatus>>,
}

#[tauri::command]
pub async fn project_remote(app: AppHandle, path: String) -> Result<RemoteOverview, String> {
    blocking(move || remote_now(&app, &path, 0)).await
}

/// So lange fragt [`remote_now`] höchstens nach der CI der Pull Requests.
const PULL_CI_TIME: Duration = Duration::from_secs(12);

/// Fragt den Git-Dienst, bei den ersten `with_ci` Pull Requests auch nach der CI.
pub(super) fn remote_now(
    app: &AppHandle,
    path: &str,
    with_ci: usize,
) -> Result<RemoteOverview, String> {
    let file = accounts_file(app)?;
    let mut out = RemoteOverview {
        kind: None,
        repo: None,
        pull_requests: Vec::new(),
        ci: None,
        ci_branch: None,
        problem: None,
        pull_ci: Vec::new(),
    };
    let (account, token, repo_path) = match remote_account(&file, path) {
        Ok(found) => found,
        Err(reason) => {
            out.problem = Some(reason);
            return Ok(out);
        }
    };
    out.kind = Some(account.kind);
    out.repo = Some(repo_path.clone());
    let http = PoliteClient::default();
    let forge = match client_for(&account, &token, &http) {
        Ok(forge) => forge,
        Err(err) => {
            out.problem = Some(err.to_string());
            return Ok(out);
        }
    };
    let mut problems = Vec::new();
    match forge.list_pull_requests(&repo_path, PrState::Open) {
        Ok(list) => out.pull_requests = list,
        Err(err) => problems.push(format!("Pull Requests: {err}")),
    }
    let head = Repo::open(Path::new(path))
        .ok()
        .and_then(|r| Some((r.info().ok()?.head_branch, r.log(1).ok()?.pop()?.id)));
    if let Some((branch, sha)) = head {
        out.ci_branch = branch;
        match forge.ci_status(&repo_path, &sha) {
            Ok(status) => out.ci = Some(status),
            // Ein noch nicht übertragener Commit ist beim Dienst unbekannt.
            Err(devwerft_core::forge::ForgeError::NotFound) => {}
            Err(err) => problems.push(format!("CI: {err}")),
        }
    }
    let started = Instant::now();
    for pull in out.pull_requests.iter().take(with_ci) {
        if started.elapsed() > PULL_CI_TIME {
            break;
        }
        let sha = pull.sha.as_deref();
        out.pull_ci
            .push(sha.and_then(|sha| forge.ci_status(&repo_path, sha).ok()));
    }
    if !problems.is_empty() {
        out.problem = Some(problems.join(" · "));
    }
    Ok(out)
}

/// Ein laufender Agent: freie Sitzung oder geführter Ablauf.
#[derive(Debug, Clone, Serialize)]
pub struct RunningAgent {
    pub key: String,
    pub kind: &'static str,
    pub workdir: PathBuf,
    pub task: String,
    pub started: i64,
}

/// Merkt sich, welche Agenten gerade wo laufen, für Startseite und Seitenleiste.
#[derive(Default)]
pub struct Agents {
    running: Mutex<HashMap<String, RunningAgent>>,
}

impl Agents {
    pub fn started(&self, key: String, kind: &'static str, workdir: PathBuf, task: &str) {
        let task: String = task
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(140)
            .collect();
        if let Ok(mut running) = self.running.lock() {
            running.insert(
                key.clone(),
                RunningAgent {
                    key,
                    kind,
                    workdir,
                    task,
                    started: now(),
                },
            );
        }
    }

    pub fn finished(&self, key: &str) {
        if let Ok(mut running) = self.running.lock() {
            running.remove(key);
        }
    }

    /// Arbeitsordner aller laufenden Agenten.
    pub fn workdirs(&self) -> Vec<PathBuf> {
        self.running
            .lock()
            .map(|r| r.values().map(|a| a.workdir.clone()).collect())
            .unwrap_or_default()
    }

    pub fn list(&self) -> Vec<RunningAgent> {
        let mut list: Vec<_> = self
            .running
            .lock()
            .map(|r| r.values().cloned().collect())
            .unwrap_or_default();
        list.sort_by_key(|a| a.started);
        list
    }
}

/// Laufende Agenten, mit `path` nur die dieses Projekts.
#[tauri::command]
pub async fn agents_running(
    path: Option<String>,
    agents: State<'_, Arc<Agents>>,
) -> Result<Vec<RunningAgent>, String> {
    let list = agents.list();
    let Some(path) = path else {
        return Ok(list);
    };
    blocking(move || {
        let root = PathBuf::from(path);
        Ok::<_, String>(
            list.into_iter()
                .filter(|a| belongs_to(&root, &a.workdir))
                .collect(),
        )
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummaryItem {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub kind: Option<devwerft_core::project::ProjectKind>,
    pub missing: bool,
    pub branch: Option<String>,
    pub dirty: usize,
    pub roadmap_progress: Option<f32>,
    pub hints_total: usize,
    pub hints_critical: usize,
    pub running: usize,
}

#[tauri::command]
pub async fn projects_summary(
    app: AppHandle,
    agents: State<'_, Arc<Agents>>,
) -> Result<Vec<ProjectSummaryItem>, String> {
    let reg = registry(&app)?;
    let running_agents = agents.list();
    let today = chrono::Local::now().date_naive();
    let timestamp = now();
    blocking(move || {
        let view = reg.view().map_err(|e| e.to_string())?;
        let items = view
            .projects
            .into_iter()
            .map(|p| {
                let running = running_agents
                    .iter()
                    .filter(|a| belongs_to(&p.path, &a.workdir))
                    .count();
                if p.missing {
                    return ProjectSummaryItem {
                        id: p.id,
                        name: p.name,
                        path: p.path,
                        kind: p.kind,
                        missing: true,
                        branch: None,
                        dirty: 0,
                        roadmap_progress: None,
                        hints_total: 0,
                        hints_critical: 0,
                        running,
                    };
                }
                let ov = overview(&p.path, today, timestamp);
                let (branch, dirty) = ov
                    .git
                    .as_ref()
                    .map(|g| (g.branch.clone(), g.changes))
                    .unwrap_or((None, 0));
                let roadmap_progress = ov.roadmap.as_ref().map(|r| r.progress);
                let hints_total = ov.hints.len();
                let hints_critical = ov
                    .hints
                    .iter()
                    .filter(|h| h.severity == devwerft_core::roadmap::Severity::Critical)
                    .count();
                ProjectSummaryItem {
                    id: p.id,
                    name: p.name,
                    path: p.path,
                    kind: p.kind,
                    missing: false,
                    branch,
                    dirty,
                    roadmap_progress,
                    hints_total,
                    hints_critical,
                    running,
                }
            })
            .collect();
        Ok::<_, String>(items)
    })
    .await
}
