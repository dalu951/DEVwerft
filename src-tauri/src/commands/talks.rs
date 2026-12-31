//! Gespräche in Pull Requests (ADR-0088): lesen, selbst beantworten oder von
//! einem Agenten abarbeiten lassen. Zum Dienst geht nur, was der Mensch hier
//! freigibt. Den Fortschritt meldet das Ereignis `talks`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use devwerft_core::automation::work::Desk;
use devwerft_core::care::{GitAuth, PackageGate};
use devwerft_core::diagnostics::fault;
use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError, HarnessAgent, SystemChecker};
use devwerft_core::forge::{
    Account, CiStatus, Forge, LIST_LIMIT, PoliteClient, PrState, PullRequest, UreqClient,
    client_for,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::BudgetRule;
use devwerft_core::logins::Watch;
use devwerft_core::review::{GitPrSource, PrSource, ReviewStore};
use devwerft_core::talks::{
    AT_ONCE, Approval, Draft, Round, Stage, TalkStore, TalkView, answer_now, changes, own_branch,
    send, view, work,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::care::{https_auth, remote_account};
use super::ciwatch::CiWatch;
use super::forge::accounts_file;
use super::projects::Agents;
use super::sessions::ensure_ready;

/// Mehr Text zeigt die Oberfläche von den Änderungen nicht.
const DIFF: usize = 200_000;

type Key = (PathBuf, u64);

/// Pull Requests, an denen gerade gearbeitet oder zu denen gesendet wird.
#[derive(Default)]
pub struct TalkRuns(Mutex<HashMap<Key, Arc<AtomicBool>>>);

impl TalkRuns {
    fn lock(&self) -> MutexGuard<'_, HashMap<Key, Arc<AtomicBool>>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn claim(self: &Arc<Self>, root: &Path, number: u64) -> Result<Busy, String> {
        let key = (root.to_path_buf(), number);
        let mut runs = self.lock();
        if runs.contains_key(&key) {
            return Err("An diesem Pull Request wird gerade schon gearbeitet.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        runs.insert(key.clone(), Arc::clone(&cancel));
        Ok(Busy {
            runs: Arc::clone(self),
            key,
            cancel,
        })
    }

    fn running(&self, root: &Path, number: u64) -> bool {
        self.lock().contains_key(&(root.to_path_buf(), number))
    }
}

/// Hält den Pull Request belegt, bis es verworfen wird.
struct Busy {
    runs: Arc<TalkRuns>,
    key: Key,
    cancel: Arc<AtomicBool>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.runs.lock().remove(&self.key);
    }
}

fn runs(app: &AppHandle) -> Arc<TalkRuns> {
    Arc::clone(app.state::<Arc<TalkRuns>>().inner())
}

/// Durchgänge eines Projekts für den Posteingang. Ohne Git gibt es keine.
pub fn rounds(project: &Path) -> Result<Vec<Round>, String> {
    TalkStore::open(project).map_or(Ok(Vec::new()), |store| store.rounds())
}

/// Projekt, Konto und Dienst, wie sie jeder Aufruf hier braucht.
struct Host {
    root: PathBuf,
    account: Account,
    token: String,
    /// Name des Repositorys beim Dienst.
    path: String,
    http: PoliteClient,
}

impl Host {
    fn open(app: &AppHandle, repo: &str) -> Result<Self, String> {
        let (account, token, path) = remote_account(&accounts_file(app)?, repo)?;
        let git = Repo::open(Path::new(repo)).map_err(|e| e.to_string())?;
        Ok(Self {
            root: git.info().map_err(|e| e.to_string())?.root,
            account,
            token,
            path,
            http: PoliteClient::default(),
        })
    }

    fn forge(&self) -> Result<Box<dyn Forge + '_>, String> {
        client_for(&self.account, &self.token, &self.http).map_err(|e| e.to_string())
    }

    fn auth(&self) -> Option<GitAuth> {
        let url = Repo::open(&self.root).ok()?.remote_url("origin")?;
        https_auth(&self.account, &self.token, &url)
    }

    fn pull(&self, forge: &dyn Forge, number: u64) -> Result<PullRequest, String> {
        forge
            .list_pull_requests(&self.path, PrState::Open)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|p| p.number == number)
            .ok_or_else(|| format!("Pull Request {number} ist nicht mehr offen."))
    }
}

/// Was die Oberfläche zu einem Pull Request zeigt.
#[derive(Debug, Serialize)]
pub struct TalksOverview {
    talks: Vec<TalkView>,
    /// Es gibt mehr, als geladen wurde.
    truncated: bool,
    /// Neuester Commit und der Stand seiner CI, soweit der Dienst sie nennt.
    sha: Option<String>,
    ci: Option<CiStatus>,
    can_rerun: bool,
    /// Vorschlag für den nächsten Durchgang.
    harness: HarnessKind,
    round: Option<Round>,
    running: bool,
    /// Mehr Gespräche passen nicht in einen Durchgang.
    at_once: usize,
}

#[tauri::command]
pub async fn talks_load(
    app: AppHandle,
    repo: String,
    number: u64,
) -> Result<TalksOverview, String> {
    blocking(move || {
        let host = Host::open(&app, &repo)?;
        let forge = host.forge()?;
        let pr = host.pull(forge.as_ref(), number)?;
        let list = forge
            .load_talks(&host.path, number, LIST_LIMIT)
            .map_err(|e| e.to_string())?;
        let own = forge
            .current_user()
            .is_ok_and(|me| me.login == pr.author || me.name.as_ref() == Some(&pr.author));
        let store = TalkStore::open(&host.root)?;
        let running = runs(&app).running(&host.root, number);
        if !running {
            tidy(&app, &host.root, &store, number)?;
        }
        let known = store.pull(number)?;
        let harness = match store.harness()? {
            Some(harness) => harness,
            None => ReviewStore::open(&host.root)?.settings().harness,
        };
        // Der Stand der CI ist eine Zugabe, die Gespräche zählen auch ohne.
        let ci = pr
            .sha
            .as_deref()
            .and_then(|sha| forge.ci_status(&host.path, sha).ok());
        Ok::<_, String>(TalksOverview {
            talks: view(list.items, &known.answered, own),
            truncated: list.truncated,
            sha: pr.sha,
            ci,
            can_rerun: forge.can_rerun_ci(),
            harness,
            round: known.round,
            running,
            at_once: AT_ONCE,
        })
    })
    .await
}

/// Endete die App mitten in einem Durchgang, ist er gescheitert.
fn tidy(app: &AppHandle, root: &Path, store: &TalkStore, number: u64) -> Result<(), String> {
    match store.pull(number)?.round {
        Some(round) if round.stage == Stage::Working => failed(
            app,
            root,
            store,
            round,
            "DEVwerft wurde währenddessen beendet.".into(),
        ),
        _ => Ok(()),
    }
}

fn failed(
    app: &AppHandle,
    root: &Path,
    store: &TalkStore,
    mut round: Round,
    reason: String,
) -> Result<(), String> {
    remove_copy(app, root, &round);
    round.worktree = None;
    round.stage = Stage::Failed;
    round.summary = reason;
    store.put(&round)
}

fn remove_copy(app: &AppHandle, root: &Path, round: &Round) {
    let Some(name) = &round.worktree else {
        return;
    };
    let gone = super::parallel::copies(app).and_then(|copies| {
        let repo = Repo::open(root).map_err(|e| e.to_string())?;
        copies.remove(&repo, name, None).map_err(|e| e.to_string())
    });
    if let Err(err) = gone {
        fault("Arbeitskopie zu einem Pull Request nicht entfernt", err);
    }
}

/// Neuer Stand eines Durchgangs. Ohne `tool` ist er zu Ende.
#[derive(Debug, Clone, Serialize)]
struct Progress<'a> {
    repo: &'a str,
    number: u64,
    tool: Option<&'a str>,
    detail: &'a str,
}

/// Meldet jeden Arbeitsschritt des Agenten weiter.
struct Watched<'a> {
    agent: HarnessAgent,
    app: &'a AppHandle,
    repo: &'a str,
    number: u64,
}

impl Agent for Watched<'_> {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let (app, repo, number) = (self.app, self.repo, self.number);
        self.agent.run(step, &mut |tool, detail| {
            let _ = app.emit(
                "talks",
                Progress {
                    repo,
                    number,
                    tool: Some(tool),
                    detail,
                },
            );
            activity(tool, detail);
        })
    }
}

/// Lässt den Agenten die gewählten Gespräche abarbeiten. Gesendet wird nichts.
#[tauri::command]
pub async fn talks_start(
    app: AppHandle,
    repo: String,
    number: u64,
    talks: Vec<String>,
    harness: HarnessKind,
    hooks: bool,
    over_budget: Option<bool>,
) -> Result<(), String> {
    blocking(move || {
        if talks.is_empty() || talks.len() > AT_ONCE {
            return Err(format!("Wähle 1 bis {AT_ONCE} Anmerkungen aus."));
        }
        let host = Host::open(&app, &repo)?;
        let busy = runs(&app).claim(&host.root, number)?;
        let store = TalkStore::open(&host.root)?;
        tidy(&app, &host.root, &store, number)?;
        if let Some(round) = store.pull(number)?.round {
            if round.stage == Stage::Ready {
                return Err("Gib erst den letzten Durchgang frei oder verwirf ihn.".into());
            }
            store.drop_round(number)?;
        }
        let rule = super::history::rule(over_budget);
        super::history::meter(&app, &host.root, harness, "talks", rule)
            .allow()
            .map_err(|stop| stop.to_string())?;
        let (pr, drafts) = {
            let forge = host.forge()?;
            let pr = host.pull(forge.as_ref(), number)?;
            // Frisch vom Dienst: Seit dem Anzeigen kann jemand geantwortet haben.
            let list = forge
                .load_talks(&host.path, number, LIST_LIMIT)
                .map_err(|e| e.to_string())?;
            let drafts: Vec<Draft> = list
                .items
                .into_iter()
                .filter(|t| !t.resolved && talks.contains(&t.id))
                .map(|talk| Draft {
                    talk,
                    reply: String::new(),
                    done: false,
                    sent: false,
                })
                .collect();
            (pr, drafts)
        };
        if drafts.is_empty() {
            return Err("Diese Anmerkungen sind schon erledigt. Lade sie neu.".into());
        }
        let round = Round {
            number,
            title: pr.title.clone(),
            branch: pr.head.clone(),
            harness,
            stage: Stage::Working,
            at: chrono::Utc::now().timestamp(),
            summary: String::new(),
            drafts,
            worktree: None,
            start: None,
            commit: None,
            pushed: false,
            files: Vec::new(),
            checks: Vec::new(),
            hidden: Vec::new(),
        };
        store.put(&round)?;
        std::thread::spawn(move || {
            let job = Job {
                app: &app,
                host: &host,
                repo: &repo,
                pr: &pr,
                hooks,
                rule,
                cancel: &busy.cancel,
            };
            job.finish(&store, round);
            // Erst freigeben, dann melden: Die Oberfläche lädt sofort neu.
            drop(busy);
            let _ = app.emit(
                "talks",
                Progress {
                    repo: &repo,
                    number,
                    tool: None,
                    detail: "",
                },
            );
            super::inbox::poke(&app);
        });
        Ok(())
    })
    .await
}

struct Job<'a> {
    app: &'a AppHandle,
    host: &'a Host,
    repo: &'a str,
    pr: &'a PullRequest,
    hooks: bool,
    rule: BudgetRule,
    cancel: &'a Arc<AtomicBool>,
}

impl Job<'_> {
    fn finish(&self, store: &TalkStore, mut round: Round) {
        let result = self.run(store, &mut round);
        round.at = chrono::Utc::now().timestamp();
        let root = &self.host.root;
        let saved = match result {
            Ok(()) => {
                // Ohne Änderungen ist die Kopie leer.
                if round.commit.is_none() {
                    remove_copy(self.app, root, &round);
                    round.worktree = None;
                }
                store.put(&round)
            }
            Err(FlowError::Cancelled) => {
                remove_copy(self.app, root, &round);
                store.drop_round(round.number)
            }
            Err(err) => failed(self.app, root, store, round, err.to_string()),
        };
        if let Err(err) = saved {
            fault("Durchgang zu einem Pull Request nicht gespeichert", err);
        }
    }

    fn run(&self, store: &TalkStore, round: &mut Round) -> Result<(), FlowError> {
        let Self {
            app, host, cancel, ..
        } = *self;
        let harness = round.harness;
        let workspace = |e: &dyn std::fmt::Display| FlowError::Workspace(e.to_string());
        let source = GitPrSource {
            root: host.root.clone(),
            remote: "origin".into(),
            auth: host.auth(),
        };
        let diff = source.fetch(host.account.kind, self.pr).map_err(|e| {
            FlowError::Workspace(format!("Die Änderungen konnten nicht geholt werden: {e}"))
        })?;
        let from = own_branch(
            &host.root,
            &self.pr.head,
            &diff.head_sha,
            source.auth.as_ref(),
        )
        .map_err(FlowError::Workspace)?;
        let repo = Repo::open(&host.root).map_err(|e| workspace(&e))?;
        let copies = super::parallel::copies(app).map_err(FlowError::Workspace)?;
        let title = format!("PR {} Anmerkungen", round.number);
        let mut desk = Desk::open_at(&copies, &repo, &title, harness.program(), &from)
            .map_err(|e| workspace(&e))?;
        round.worktree = Some(desk.name().to_string());
        round.start = desk.start().map(str::to_string);
        store.put(round).map_err(FlowError::Workspace)?;

        ensure_ready(harness, &desk.path, self.hooks, || {}).map_err(FlowError::Agent)?;
        desk.settle().map_err(|e| workspace(&e))?;
        let mut env = super::models::session_env(app, harness, &desk.path, Watch::Present)
            .map_err(FlowError::Agent)?;
        if let Some(port) = desk.port() {
            env.put("PORT", &port.to_string());
        }
        // Der Agent muss Tests laufen lassen dürfen, wie beim CI-Wächter.
        let autonomy = if harness.supports(Autonomy::Autonomous) {
            Autonomy::Autonomous
        } else {
            Autonomy::Careful
        };
        let meter = super::history::meter(app, &host.root, harness, "talks", self.rule);
        let mut agent = Watched {
            agent: HarnessAgent::new(
                harness,
                autonomy,
                desk.path.clone(),
                Arc::clone(cancel),
                meter,
            )
            .with_env(env),
            app,
            repo: self.repo,
            number: round.number,
        };
        let http = UreqClient::default();
        // Neue Pakete aus dem Pull Request müssen die Wartefrist hinter sich
        // haben, bevor ihr Code hier läuft.
        let gate = PackageGate::new(&desk.path, &http, super::packages::cooldown(app))
            .compared_to(&host.root);
        let checker = SystemChecker::new(&desk.path, super::checks::runner(app, cancel))
            .guarded(gate)
            .supplied(desk.supplier().map_err(|e| workspace(&e))?);
        let agents = app.state::<Arc<Agents>>().inner().clone();
        let key = format!("talks-{}-{}", host.root.display(), round.number);
        agents.started(
            key.clone(),
            "talks",
            host.root.clone(),
            &format!("#{} {}", round.number, round.title),
        );
        let done = work(round, &mut agent, &desk, &checker, cancel);
        agents.finished(&key);
        done
    }
}

#[tauri::command]
pub async fn talks_stop(app: AppHandle, repo: String, number: u64) -> Result<(), String> {
    blocking(move || {
        let git = Repo::open(Path::new(&repo)).map_err(|e| e.to_string())?;
        let root = git.info().map_err(|e| e.to_string())?.root;
        if let Some(cancel) = runs(&app).lock().get(&(root, number)) {
            cancel.store(true, Ordering::Relaxed);
        }
        Ok::<_, String>(())
    })
    .await
}

/// Was der Durchgang am Code geändert hat.
#[derive(Debug, Serialize)]
pub struct TalksDiff {
    text: String,
    truncated: bool,
}

#[tauri::command]
pub async fn talks_diff(repo: String, number: u64) -> Result<TalksDiff, String> {
    blocking(move || {
        let root = PathBuf::from(repo);
        let Some(round) = TalkStore::open(&root)?.pull(number)?.round else {
            return Ok(TalksDiff {
                text: String::new(),
                truncated: false,
            });
        };
        let full = changes(&root, &round)?;
        let text: String = full.chars().take(DIFF).collect();
        Ok::<_, String>(TalksDiff {
            truncated: text.len() < full.len(),
            text,
        })
    })
    .await
}

/// Überträgt die Änderungen und sendet die freigegebenen Antworten. Danach ist
/// der Durchgang zu Ende. Liefert Hinweise, wo etwas offen blieb.
#[tauri::command]
pub async fn talks_send(
    app: AppHandle,
    repo: String,
    number: u64,
    approvals: Vec<Approval>,
) -> Result<Vec<String>, String> {
    blocking(move || {
        let host = Host::open(&app, &repo)?;
        let _busy = runs(&app).claim(&host.root, number)?;
        let store = TalkStore::open(&host.root)?;
        let mut round = store
            .pull(number)?
            .round
            .filter(|r| r.stage == Stage::Ready)
            .ok_or("Dieser Durchgang ist schon gesendet oder verworfen.")?;
        let git = Repo::open(&host.root).map_err(|e| e.to_string())?;
        let auth = host.auth();
        let forge = host.forge()?;
        if round.commit.is_some() && !round.pushed {
            // Nach dem Zusammenführen entstünde sonst der gelöschte Branch neu.
            host.pull(forge.as_ref(), number)?;
        }
        let notes = send(
            &mut round,
            &approvals,
            forge.as_ref(),
            &host.path,
            &store,
            &mut |commit, branch| {
                let spec = format!("{commit}:refs/heads/{branch}");
                git.push_refs("origin", &[spec], false, auth.as_ref())
                    .map_err(|e| e.to_string())
            },
        )
        .map_err(|e| e.to_string())?;
        remove_copy(&app, &host.root, &round);
        store.drop_round(number)?;
        super::inbox::poke(&app);
        Ok::<_, String>(notes)
    })
    .await
}

/// Verwirft den Durchgang samt seinen Änderungen.
#[tauri::command]
pub async fn talks_discard(app: AppHandle, repo: String, number: u64) -> Result<(), String> {
    blocking(move || {
        let git = Repo::open(Path::new(&repo)).map_err(|e| e.to_string())?;
        let root = git.info().map_err(|e| e.to_string())?.root;
        let _busy = runs(&app).claim(&root, number)?;
        let store = TalkStore::open(&root)?;
        if let Some(round) = store.pull(number)?.round {
            remove_copy(&app, &root, &round);
            store.drop_round(number)?;
        }
        super::inbox::poke(&app);
        Ok::<_, String>(())
    })
    .await
}

/// Eine Antwort, die der Mensch selbst geschrieben hat, geht gleich hinaus.
#[tauri::command]
pub async fn talks_answer(
    app: AppHandle,
    repo: String,
    number: u64,
    approval: Approval,
) -> Result<Option<String>, String> {
    blocking(move || {
        let host = Host::open(&app, &repo)?;
        let forge = host.forge()?;
        let talk = forge
            .load_talks(&host.path, number, LIST_LIMIT)
            .map_err(|e| e.to_string())?
            .items
            .into_iter()
            .find(|t| t.id == approval.talk)
            .ok_or("Dieses Gespräch gibt es nicht mehr. Lade die Liste neu.")?;
        answer_now(
            number,
            &talk,
            &approval.reply,
            approval.resolve,
            forge.as_ref(),
            &host.path,
            &TalkStore::open(&host.root)?,
        )
        .map_err(|e| e.to_string())
    })
    .await
}

/// Lassen sich CI-Läufe dieses Projekts über den Dienst neu starten?
#[tauri::command]
pub async fn ci_can_rerun(app: AppHandle, repo: String) -> Result<bool, String> {
    blocking(move || Ok::<_, String>(Host::open(&app, &repo)?.forge()?.can_rerun_ci())).await
}

/// Startet fehlgeschlagene CI-Läufe eines Commits neu.
#[tauri::command]
pub async fn ci_rerun(app: AppHandle, repo: String, sha: String) -> Result<usize, String> {
    blocking(move || {
        let host = Host::open(&app, &repo)?;
        match host.forge()?.rerun_ci(&host.path, &sha) {
            Ok(0) => Err(
                "Hier gibt es keinen fehlgeschlagenen Lauf, den der Dienst neu starten kann. \
                 Vielleicht läuft er schon wieder, oder die Prüfung kommt von einem anderen \
                 Anbieter."
                    .to_string(),
            ),
            Ok(count) => {
                app.state::<Arc<CiWatch>>().restarted(&app, &repo, &sha);
                Ok(count)
            }
            Err(err) => Err(err.to_string()),
        }
    })
    .await
}
