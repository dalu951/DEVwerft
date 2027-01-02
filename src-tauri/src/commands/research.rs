//! Implementierungsforschung vor dem geführten Ablauf (ADR-0030) und die
//! Ludmanager-Anbindung, die nur mit Abo nutzbar ist.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::attachments::Selection;
use devwerft_core::ecc::{HOME_TARGETS, SkillBrowser, SystemRunner, locate_package_root};
use devwerft_core::flow::{GitWorkspace, HarnessAgent, LinkedIssue, Workspace};
use devwerft_core::forge::{SecretStore, UreqClient};
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::inbox::sources::Job;
use devwerft_core::inbox::{Item, Place};
use devwerft_core::logins::Watch;
use devwerft_core::research::{
    Knowledge, LUDMANAGER_DEFAULT_URL, LUDMANAGER_KEY_PREFIX, Ludmanager, LudmanagerStatus,
    Planned, Research, ResearchEvent, ResearchReport, SkillSource, plan_into_roadmap, status_text,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::blocking;
use super::forge::Keyring;
use super::history::now;
use super::sessions::ensure_ready;

/// Derselbe Schlüsselbund-Eintrag wie in der MCP-Verwaltung, damit es nur
/// einen Ludmanager-Schlüssel gibt. Er enthält nur den Schlüssel.
const LUDMANAGER_VAR: &str = "DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION";
const LUDMANAGER_SECRET: &str = "mcp:DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION";
fn ludmanager_url() -> String {
    std::env::var("DEVWERFT_LUDMANAGER_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| LUDMANAGER_DEFAULT_URL.to_string())
}

/// Schlüssel ohne „Bearer “.
fn ludmanager_key() -> Option<String> {
    let value = Keyring.get(LUDMANAGER_SECRET).ok().flatten()?;
    let key = value.trim();
    let key = key
        .strip_prefix("Bearer ")
        .or_else(|| key.strip_prefix("bearer "))
        .unwrap_or(key)
        .trim();
    (!key.is_empty()).then(|| key.to_string())
}

/// Wissen aus dem Ludmanager für andere Abläufe, falls ein Schlüssel da ist.
pub(crate) fn ludmanager(http: &UreqClient) -> Option<Box<dyn Knowledge + '_>> {
    let key = ludmanager_key()?;
    Some(Box::new(Ludmanager::new(&ludmanager_url(), &key, http)))
}

#[derive(Debug, Clone, Serialize)]
pub struct LudmanagerInfo {
    pub url: String,
    pub status: LudmanagerStatus,
    pub message: String,
}

fn info(status: LudmanagerStatus) -> LudmanagerInfo {
    LudmanagerInfo {
        url: ludmanager_url(),
        message: status_text(&status),
        status,
    }
}

fn check() -> LudmanagerInfo {
    let http = UreqClient::default();
    let key = ludmanager_key().unwrap_or_default();
    info(Ludmanager::new(&ludmanager_url(), &key, &http).status())
}

#[tauri::command]
pub async fn ludmanager_status() -> Result<LudmanagerInfo, String> {
    blocking(|| Ok::<_, String>(check())).await
}

/// Prüft den Schlüssel und speichert ihn nur, wenn das Abo aktiv ist.
#[tauri::command]
pub async fn ludmanager_connect(app: AppHandle, key: String) -> Result<LudmanagerInfo, String> {
    blocking(move || {
        let key = key.trim().to_string();
        if !key.starts_with(LUDMANAGER_KEY_PREFIX) {
            return Err(format!(
                "Ludmanager-Schlüssel beginnen mit {LUDMANAGER_KEY_PREFIX}. Du findest ihn im Ludmanager unter Einstellungen."
            ));
        }
        let http = UreqClient::default();
        let status = Ludmanager::new(&ludmanager_url(), &key, &http).status();
        if status.is_active() {
            // Über die MCP-Verwaltung, damit auch Agenten-Sitzungen den
            // Ludmanager mit diesem Schlüssel nutzen (ADR-0022).
            let index = super::mcp::index_file(&app)?;
            let binding = super::mcp::SecretBinding {
                server: Some("ludmanager".into()),
                scope: Some(devwerft_core::mcp::McpScope::User),
                project: None,
                url: Some(ludmanager_url()),
            };
            super::mcp::store_secrets_bound(
                &index,
                &[(LUDMANAGER_VAR.to_string(), key.clone())],
                &binding,
            )?;
        }
        Ok(info(status))
    })
    .await
}

#[tauri::command]
pub async fn ludmanager_disconnect(app: AppHandle) -> Result<LudmanagerInfo, String> {
    let index = super::mcp::index_file(&app)?;
    blocking(move || {
        super::mcp::remove_secret_names(&index, &[LUDMANAGER_VAR.to_string()])?;
        Ok::<_, String>(info(LudmanagerStatus::Locked))
    })
    .await
}

/// Skills des gewählten Agenten über `ecc-universal`.
struct EccSkills {
    target: &'static str,
}

impl SkillSource for EccSkills {
    fn overview(&self) -> Result<Vec<(String, bool)>, String> {
        let runner = SystemRunner;
        let mut browser = SkillBrowser::new(&runner);
        if let Some(root) = locate_package_root(&runner) {
            browser = browser.with_package_root(root);
        }
        let overview = browser.overview(self.target).map_err(|e| e.to_string())?;
        Ok(overview
            .skills
            .into_iter()
            .map(|s| (s.name, s.installed))
            .collect())
    }

    fn install(&self, name: &str) -> Result<(), String> {
        let runner = SystemRunner;
        SkillBrowser::new(&runner)
            .install(self.target, &format!("skill:{name}"))
            .map_err(|e| e.to_string())
    }
}

#[derive(Default)]
pub struct Researches {
    next: AtomicU64,
    running: Mutex<HashMap<u64, Arc<AtomicBool>>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResearchRequest {
    pub harness: HarnessKind,
    pub workdir: PathBuf,
    /// Die Worte des Nutzers. Ein Issue steht nicht hier, sondern in `issue`.
    pub goal: String,
    #[serde(default)]
    pub issue: Option<LinkedIssue>,
    /// Bilder und Dateien zum Ziel (ADR-0065).
    #[serde(default)]
    pub attachments: Option<Selection>,
}

#[tauri::command]
pub fn research_start(
    app: AppHandle,
    request: ResearchRequest,
    hooks: bool,
    on_event: Channel<ResearchEvent>,
    over_budget: Option<bool>,
    researches: State<'_, Researches>,
) -> Result<u64, String> {
    if request.goal.trim().is_empty() && request.issue.is_none() {
        return Err("Beschreibe zuerst, was entstehen soll.".into());
    }
    if !request.workdir.is_dir() {
        return Err(format!(
            "Der Projektordner existiert nicht: {}",
            request.workdir.display()
        ));
    }
    if !request.harness.supports(Autonomy::ReadOnly) {
        return Err(format!(
            "{} kann nicht nur lesend erkunden. Wähle einen anderen Agenten.",
            request.harness.label()
        ));
    }
    let meter = super::history::meter(
        &app,
        &request.workdir,
        request.harness,
        "research",
        super::history::rule(over_budget),
    );
    meter.allow().map_err(|stop| stop.to_string())?;
    let attached =
        super::attachments::resolve(&app, request.harness, request.attachments.as_ref())?;
    let env = super::models::session_env(&app, request.harness, &request.workdir, Watch::Present)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let id = researches.next.fetch_add(1, Ordering::Relaxed);
    researches
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id, Arc::clone(&cancel));

    let agents = app.state::<Arc<super::projects::Agents>>().inner().clone();
    let key = format!("research-{id}");
    let label = match &request.issue {
        Some(issue) => format!("#{}: {}", issue.number, issue.title),
        None => request.goal.clone(),
    };
    agents.started(key.clone(), "flow", request.workdir.clone(), &label);

    std::thread::spawn(move || {
        struct CleanupGuard {
            app: tauri::AppHandle,
            agents: Arc<super::projects::Agents>,
            key: String,
            id: u64,
        }
        impl Drop for CleanupGuard {
            fn drop(&mut self) {
                self.agents.finished(&self.key);
                if let Ok(mut running) = self.app.state::<Researches>().running.lock() {
                    running.remove(&self.id);
                }
            }
        }
        let _cleanup = CleanupGuard {
            app: app.clone(),
            agents,
            key,
            id,
        };
        let send = |event: ResearchEvent| {
            let _ = on_event.send(event);
        };
        let finished = match ensure_ready(request.harness, &request.workdir, hooks, || {}) {
            Err(reason) => Err(reason),
            Ok(()) => {
                let mut agent = HarnessAgent::new(
                    request.harness,
                    Autonomy::ReadOnly,
                    request.workdir.clone(),
                    Arc::clone(&cancel),
                    meter,
                )
                .with_env(env)
                .with_attachments(attached);
                let http = UreqClient::default();
                let key = ludmanager_key();
                let url = ludmanager_url();
                let ludmanager = key.as_deref().map(|k| Ludmanager::new(&url, k, &http));
                let target = request.harness.ecc_target();
                let skills = HOME_TARGETS
                    .iter()
                    .find(|t| **t == target)
                    .map(|t| EccSkills { target: t });
                Research {
                    agent: &mut agent,
                    root: &request.workdir,
                    knowledge: ludmanager.as_ref().map(|l| l as &dyn Knowledge),
                    skills: skills.as_ref().map(|s| s as &dyn SkillSource),
                    install_skills: true,
                    issue: request.issue.as_ref(),
                    cancel: &cancel,
                }
                .run(&request.goal, &mut |e| send(e))
                .map(|outcome| outcome.report.summary)
                .map_err(|e| e.to_string())
            }
        };
        // Nach Erfolg geht der Ablauf von selbst weiter, ein Fehler braucht den
        // Menschen.
        if let Err(reason) = &finished
            && !cancel.load(Ordering::Relaxed)
        {
            let at = now();
            let job = Job {
                id,
                project: &request.workdir,
                task: &label,
                place: Place::Flow,
                record: None,
            };
            super::inbox::finished(
                &app,
                Item {
                    id: format!("done:research:{at}:{id}"),
                    ..job.done(false, reason, at)
                },
            );
        }
        send(match finished {
            Ok(summary) => ResearchEvent::Finished {
                success: true,
                summary,
            },
            Err(summary) => ResearchEvent::Finished {
                success: false,
                summary,
            },
        });
    });
    Ok(id)
}

#[tauri::command]
pub fn research_stop(id: u64, researches: State<'_, Researches>) -> Result<(), String> {
    if let Some(cancel) = researches
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .get(&id)
    {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// Plant ein großes Feature als Phase mit Aufgaben in die Roadmap ein und
/// committet nur die Roadmap, damit der Ablauf danach sauber starten kann.
#[tauri::command]
pub async fn research_plan(
    repo: PathBuf,
    report: ResearchReport,
    goal: String,
) -> Result<Planned, String> {
    blocking(move || {
        let mut workspace = GitWorkspace::open(&repo).map_err(|e| e.to_string())?;
        if !workspace
            .changed_files()
            .map_err(|e| e.to_string())?
            .is_empty()
        {
            return Err(
                "Im Projekt gibt es ungespeicherte Änderungen. Committe oder verwirf sie zuerst."
                    .to_string(),
            );
        }
        let root = workspace.root().to_path_buf();
        let today = chrono::Local::now().date_naive();
        let planned = plan_into_roadmap(&root, &report, &goal, today).map_err(|e| e.to_string())?;
        let title = if report.title.trim().is_empty() {
            "neues Feature".to_string()
        } else {
            report.title.trim().to_string()
        };
        workspace
            .commit_all(&format!(
                "chore: Roadmap um „{title}“ ergänzt\n\nAufgaben: {}",
                planned.tasks.join(", ")
            ))
            .map_err(|e| e.to_string())?;
        Ok(planned)
    })
    .await
}
