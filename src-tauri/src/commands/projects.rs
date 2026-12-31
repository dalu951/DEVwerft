//! Projekt-Zentrale (ADR-0016): Projektliste, Projektwechsel, Startseite je
//! Projekt und welche Agenten gerade in welchem Projekt arbeiten.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

use devwerft_core::forge::{CiStatus, ForgeKind, PoliteClient, PrState, PullRequest, client_for};
use devwerft_core::git::Repo;
use devwerft_core::project::{
    Occupancy, Occupant, Overview, ProjectEntry, ProjectRegistry, Projects, Use, belongs_to,
    overview,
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

impl RunningAgent {
    fn new(key: String, kind: &'static str, workdir: PathBuf, task: &str) -> Self {
        let first = task.lines().next().unwrap_or_default();
        Self {
            key,
            kind,
            workdir,
            task: first.chars().take(140).collect(),
            started: now(),
        }
    }
}

/// Art eines kurzen Eingriffs ohne Agent. Er belegt den Ordner, erscheint aber
/// nirgends als laufende Arbeit.
const HANDOVER: &str = "handover";

fn occupant(kind: &str) -> Occupant {
    match kind {
        "journey" => Occupant::Product,
        "flow" => Occupant::Flow,
        "ci-fix" => Occupant::Repair,
        HANDOVER => Occupant::Handover,
        _ => Occupant::Session,
    }
}

/// Merkt sich, welche Agenten gerade wo laufen, für Startseite und Seitenleiste,
/// und lässt im selben Ordner nur zu, was nebeneinander geht (ADR-0098).
#[derive(Default)]
pub struct Agents {
    running: Mutex<HashMap<String, (RunningAgent, Occupancy)>>,
    /// Es kam etwas dazu, ist fertig oder wartet neu, siehe [`Agents::watch`].
    moved: (Mutex<bool>, Condvar),
}

impl Agents {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, (RunningAgent, Occupancy)>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Meldet einen Agenten, der nur liest oder in einer eigenen Kopie arbeitet.
    /// Wer im Projektordner schreibt, braucht [`Agents::claim`].
    pub fn started(&self, key: String, kind: &'static str, workdir: PathBuf, task: &str) {
        let place = Occupancy::new(&workdir, Use::Reads, occupant(kind));
        let agent = RunningAgent::new(key, kind, workdir, task);
        self.lock().insert(agent.key.clone(), (agent, place));
        self.stir();
    }

    /// Meldet einen Agenten an, wenn neben dem Laufenden Platz ist. Sonst steht im
    /// Fehler, worauf der Mensch wartet. Der Eintrag gilt, solange es den
    /// [`Claim`] gibt.
    pub fn claim(
        self: &Arc<Self>,
        key: String,
        kind: &'static str,
        workdir: &Path,
        task: &str,
        usage: Use,
    ) -> Result<Claim, String> {
        let place = Occupancy::new(workdir, usage, occupant(kind));
        let mut running = self.lock();
        let others = running.iter().filter(|(k, _)| **k != key);
        if let Some(reason) = place.obstacle(others.map(|(_, (_, other))| other)) {
            return Err(reason.into());
        }
        let agent = RunningAgent::new(key.clone(), kind, workdir.to_path_buf(), task);
        running.insert(key.clone(), (agent, place));
        drop(running);
        self.stir();
        Ok(Claim {
            agents: Arc::clone(self),
            key,
        })
    }

    /// Belegt den Ordner für einen kurzen Eingriff ohne Agent.
    pub fn hold(self: &Arc<Self>, workdir: &Path, usage: Use) -> Result<Claim, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let key = format!("{HANDOVER}-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        self.claim(key, HANDOVER, workdir, "", usage)
    }

    /// Was `usage` in diesem Ordner gerade im Weg steht.
    pub fn obstacle(&self, workdir: &Path, usage: Use) -> Option<&'static str> {
        let place = Occupancy::new(workdir, usage, Occupant::Session);
        place.obstacle(self.lock().values().map(|(_, other)| other))
    }

    pub fn finished(&self, key: &str) {
        self.lock().remove(key);
        self.stir();
    }

    /// Weckt, wer auf Änderungen wartet.
    pub fn stir(&self) {
        *self.moved.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.moved.1.notify_all();
    }

    /// Wartet auf die nächste Änderung, mit `at_most` nicht länger. Dafür gibt es
    /// nur einen Platz: den, der den Rechner wach hält (ADR-0116).
    pub fn watch(&self, at_most: Option<Duration>) {
        let moved = self.moved.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut moved = match at_most {
            Some(time) => {
                let waited = self.moved.1.wait_timeout_while(moved, time, |m| !*m);
                waited.unwrap_or_else(|e| e.into_inner()).0
            }
            None => {
                let waited = self.moved.1.wait_while(moved, |m| !*m);
                waited.unwrap_or_else(|e| e.into_inner())
            }
        };
        *moved = false;
    }

    /// Arbeitet noch jemand, der nicht in `asking` steht?
    pub fn working(&self, asking: &[String]) -> bool {
        self.lock().keys().any(|key| !asking.contains(key))
    }

    pub fn list(&self) -> Vec<RunningAgent> {
        let mut list: Vec<_> = self
            .lock()
            .values()
            .map(|(agent, _)| agent.clone())
            .filter(|agent| agent.kind != HANDOVER)
            .collect();
        list.sort_by_key(|a| a.started);
        list
    }
}

/// Eine Anmeldung bei [`Agents`]. Endet mit dem Wert, auch nach einem Absturz.
pub struct Claim {
    agents: Arc<Agents>,
    key: String,
}

impl Claim {
    /// Ab jetzt meldet der laufende Prozess selbst, wann er fertig ist.
    pub fn hand_over(mut self) {
        self.key.clear();
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.agents.finished(&self.key);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn im_selben_ordner_arbeitet_nur_was_zusammenpasst() {
        let dir = tempfile::tempdir().unwrap();
        let agents = Arc::new(Agents::default());
        let claim = |key: &str, kind, usage| {
            agents.claim(key.into(), kind, dir.path(), "Baue\ndie Suche", usage)
        };

        let session = claim("session-1", "session", Use::Writes).unwrap();
        let refused = claim("journey", "journey", Use::Alone).err().unwrap();
        assert!(refused.contains("ein Agent"), "{refused}");
        assert_eq!(agents.list().len(), 1);
        assert_eq!(agents.list()[0].task, "Baue");
        // Wer nur liest oder eine eigene Kopie hat, stört nicht.
        agents.started("kopie".into(), "parallel", dir.path().into(), "");
        drop(session);

        let journey = claim("journey", "journey", Use::Alone).unwrap();
        let refused = claim("flow-2", "flow", Use::Alone).err().unwrap();
        assert!(refused.contains("Mein Produkt"), "{refused}");
        assert!(agents.hold(dir.path(), Use::Writes).is_err());
        assert!(agents.obstacle(dir.path(), Use::Reads).is_none());
        // Übergeben gilt, bis der Prozess selbst Schluss macht.
        journey.hand_over();
        assert!(agents.obstacle(dir.path(), Use::Writes).is_some());
        agents.finished("journey");

        let held = agents.hold(dir.path(), Use::Alone).unwrap();
        assert!(claim("session-3", "session", Use::Writes).is_err());
        assert_eq!(agents.list().len(), 1, "ein Eingriff ist kein Agent");
        assert!(
            agents.working(&["kopie".into()]),
            "auch ein Eingriff arbeitet"
        );
        drop(held);
        assert!(!agents.working(&["kopie".into()]), "der andere wartet");
        assert!(claim("session-3", "session", Use::Writes).is_ok());
    }

    #[test]
    fn jede_aenderung_weckt_genau_einmal() {
        let agents = Agents::default();
        let long = Some(Duration::from_secs(60));
        let begun = Instant::now();
        agents.started("kopie".into(), "parallel", PathBuf::new(), "");
        agents.watch(long);
        agents.finished("kopie");
        agents.watch(None);
        assert!(begun.elapsed() < Duration::from_secs(30));
        let begun = Instant::now();
        agents.watch(Some(Duration::from_millis(50)));
        assert!(begun.elapsed() >= Duration::from_millis(50));
    }
}
