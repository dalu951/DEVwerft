//! Eigene Automationen (ADR-0077): schaut im Hintergrund nach, welche dran ist,
//! und lässt den Agenten arbeiten. Wer wann starten darf, entscheidet allein
//! `devwerft_core::automation::AutomationStore`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use devwerft_core::automation::brief::brief;
use devwerft_core::automation::events::{self, Batch, CiLook, Event, Seen};
use devwerft_core::automation::words::{Answers, Reading, ask_agent, understand};
use devwerft_core::automation::work::{Desk, change, read};
use devwerft_core::automation::{
    Automation, AutomationError, AutomationStore, Cause, Claim, Draft, Hold, Moment, Outcome, Run,
    RunStatus, Tally, Trigger,
};
use devwerft_core::care::PackageGate;
use devwerft_core::copies::SetupRun;
use devwerft_core::diagnostics;
use devwerft_core::flow::{FlowError, HarnessAgent, Spent, SystemChecker};
use devwerft_core::forge::{Forge, PoliteClient, UreqClient, client_for};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::BudgetRule;
use devwerft_core::inbox::sources;
use devwerft_core::logins::Watch;
use devwerft_core::project::Use;
use devwerft_core::sandbox;
use devwerft_core::trust;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::care::remote_account;
use super::ciwatch::{CiReport, CiWatch};
use super::history::{meter, rule, within_budget};
use super::parallel::Setups;
use super::projects::Agents;
use super::sessions::{already_ready, ensure_ready};

/// Ereignis an die Oberfläche: Etwas an den Automationen hat sich geändert.
const CHANGED: &str = "automations-changed";
/// Wie oft der Zeitplan geprüft wird.
const TICK: Duration = Duration::from_secs(20);
/// So oft fragt die App beim Git-Dienst nach. Auch nach einem Hindernis wartet
/// eine Automation so lange bis zum nächsten Versuch.
const POLL: Duration = Duration::from_secs(5 * 60);
/// Länger wartet niemand auf neue Tags.
const FETCH: Duration = Duration::from_secs(60);
/// Mehr Automationen auf einmal würden den Rechner lahmlegen.
const AT_ONCE: usize = 2;
/// Niemand sieht zu, deshalb endet jeder Lauf irgendwann.
const LONGEST: Duration = Duration::from_secs(2 * 60 * 60);

struct Turn {
    cancel: Arc<AtomicBool>,
    started: Instant,
    too_long: bool,
}

/// Laufende Automationen, nach ihrer Kennung.
#[derive(Default)]
pub struct Automations {
    running: Mutex<HashMap<String, Turn>>,
}

impl Automations {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Turn>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn store(app: &AppHandle) -> Result<AutomationStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| AutomationStore::new(&dir.join("automationen.json")))
        .map_err(|e| e.to_string())
}

fn changed(app: &AppHandle) {
    let _ = app.emit(CHANGED, ());
}

/// Die Automationen aller Projekte.
pub fn all(app: &AppHandle) -> Result<Vec<Automation>, String> {
    store(app)?.list().map_err(|e| e.to_string())
}

/// Braucht eine Automation die App auch bei geschlossenem Fenster?
pub fn cares(app: &AppHandle) -> bool {
    all(app).is_ok_and(|all| all.iter().any(|a| a.enabled))
}

/// Der Wächter: läuft für die ganze App-Laufzeit.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        // Vor dem ersten Lauf: Was noch als laufend gilt, brach mit der App ab.
        match store(&app).and_then(|s| s.recover(Moment::now()).map_err(|e| e.to_string())) {
            Ok(broken) => {
                for automation in broken {
                    report(&app, &automation, automation.runs.first());
                }
            }
            Err(err) => diagnostics::fault("Automationen nicht lesbar", err),
        }
        let mut later = HashMap::new();
        loop {
            std::thread::sleep(TICK);
            stop_overdue(&app);
            if !super::autopilot::paused(&app)
                && let Err(err) = tick(&app, &mut later)
            {
                diagnostics::fault("Automationen nicht geprüft", err);
            }
        }
    });
}

fn stop_overdue(app: &AppHandle) {
    for turn in app.state::<Automations>().lock().values_mut() {
        if !turn.too_long && turn.started.elapsed() > LONGEST {
            turn.too_long = true;
            turn.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Ein Blick auf alle Automationen. `later` merkt sich, welche erst wieder
/// später an der Reihe ist.
fn tick(app: &AppHandle, later: &mut HashMap<String, Instant>) -> Result<(), String> {
    let store = store(app)?;
    let all = store.list().map_err(|e| e.to_string())?;
    later.retain(|id, _| all.iter().any(|a| a.id == *id));
    if !all.iter().any(|a| a.enabled) {
        return Ok(());
    }
    // Aus der Projektliste entfernte Projekte laufen nicht weiter.
    let projects: Vec<PathBuf> = super::projects::registry(app)?
        .load()
        .map_err(|e| e.to_string())?
        .projects
        .into_iter()
        .map(|p| p.path)
        .collect();
    for a in all.iter().filter(|a| a.enabled && !a.running()) {
        if app.state::<Automations>().lock().len() >= AT_ONCE {
            break;
        }
        // War der Rechner zu lange aus, soll der Mensch es erfahren.
        let missed = store.expire(&a.id, Moment::now());
        if let Some((a, run)) = missed.map_err(|e| e.to_string())? {
            report(app, &a, Some(&run));
            continue;
        }
        let project = &a.draft.project;
        let waits = later.get(&a.id).is_some_and(|t| *t > Instant::now());
        if waits || !projects.contains(project) || !project.is_dir() {
            continue;
        }
        let begun = match &a.draft.trigger {
            _ if a.due_again(Moment::now()) => once_more(app, &store, a),
            Trigger::Schedule(_) | Trigger::Monthly(_) => on_schedule(app, &store, a),
            // Neues kommt nach der Wiederholung dran (ADR-0152).
            _ if a.resumes().is_some() => Ok(()),
            trigger => {
                if trigger.is_remote() {
                    later.insert(a.id.clone(), Instant::now() + POLL);
                }
                on_event(app, &store, a)
            }
        };
        if let Err(problem) = begun {
            later.insert(a.id.clone(), Instant::now() + POLL);
            if a.problem.as_deref() != Some(&problem) {
                store.trouble(&a.id, &problem).map_err(|e| e.to_string())?;
                changed(app);
            }
        }
    }
    Ok(())
}

fn on_schedule(app: &AppHandle, store: &AutomationStore, a: &Automation) -> Result<(), String> {
    let now = Moment::now();
    if a.due(now) && a.hold(now).is_none() {
        unobstructed(app, a)?;
    }
    let claim = store.claim_slot(&a.id, now).map_err(|e| e.to_string())?;
    begin(app, claim, Vec::new(), BudgetRule::Strict);
    Ok(())
}

/// Die Nutzungsgrenze ist vorbei: Der Lauf beginnt noch einmal (ADR-0152).
fn once_more(app: &AppHandle, store: &AutomationStore, a: &Automation) -> Result<(), String> {
    let now = Moment::now();
    if a.hold(now) != Some(Hold::Budget) {
        unobstructed(app, a)?;
    }
    let (claim, events) = store.claim_again(&a.id, now).map_err(|e| e.to_string())?;
    begin(app, claim, events, BudgetRule::Strict);
    Ok(())
}

fn on_event(app: &AppHandle, store: &AutomationStore, a: &Automation) -> Result<(), String> {
    let now = Moment::now();
    match look_around(app, store, a, a.marks.events.as_ref(), now)? {
        Some(batch) => take(app, store, a, batch, now),
        None => Ok(()),
    }
}

/// Was ist seit `seen` geschehen? `None` bei Terminen, dort gibt es nichts zu sehen.
fn look_around(
    app: &AppHandle,
    store: &AutomationStore,
    a: &Automation,
    seen: Option<&Seen>,
    now: Moment,
) -> Result<Option<Batch>, String> {
    let project = &a.draft.project;
    match &a.draft.trigger {
        Trigger::Issue(_) | Trigger::Comment(_) | Trigger::Merged(_) => {
            with_forge(app, project, |forge, repo| {
                events::poll(forge, repo, &a.draft.trigger, seen, now.unix)
            })
        }
        Trigger::Ci { on } => {
            let report = ci_report(app, project);
            if let Some(problem) = report.as_ref().and_then(|r| r.0.problem.clone()) {
                return Err(problem);
            }
            let look = report.as_ref().and_then(|(r, at)| look(r, *at));
            Ok(Some(events::ci(look.as_ref(), *on, seen, now.unix)))
        }
        _ => Ok(nearby(app, store, a)?.map(|look| look(seen))),
    }
}

type Look = Box<dyn FnOnce(Option<&Seen>) -> Batch>;

/// Ereignisse, von denen dieser Rechner selbst weiß, ohne den Git-Dienst (ADR-0139).
fn nearby(
    app: &AppHandle,
    store: &AutomationStore,
    a: &Automation,
) -> Result<Option<Look>, String> {
    let project = &a.draft.project;
    Ok(Some(match &a.draft.trigger {
        Trigger::Release => {
            let tags = tags(app, project)?;
            Box::new(move |seen| events::releases(tags.iter().map(String::as_str), seen))
        }
        Trigger::Product { on } => {
            let (on, turns) = (*on, super::uptime::turns(app, project)?);
            Box::new(move |seen| events::product(&turns, on, seen))
        }
        Trigger::Care => {
            let history = super::autopilot::history(app, project)?;
            Box::new(move |seen| events::care(&history, seen))
        }
        Trigger::After { automation } => {
            let before = store.get(automation).map_err(|e| match e {
                AutomationError::Unknown => AutomationError::LostPredecessor.to_string(),
                other => other.to_string(),
            })?;
            Box::new(move |seen| events::finished(&before, seen))
        }
        _ => return Ok(None),
    }))
}

/// Die Tags des Projekts, vorher frisch geholt.
fn tags(app: &AppHandle, project: &Path) -> Result<Vec<String>, String> {
    let repo = Repo::open(project).map_err(|e| e.to_string())?;
    if repo.remote_url("origin").is_some() {
        let accounts = super::forge::accounts_file(app)?;
        let auth = super::git_sync::auth_for(&accounts, &repo, "origin");
        repo.fetch_unattended("origin", auth.as_ref(), FETCH)
            .map_err(|e| e.to_string())?;
    }
    let tags = repo.tags().map_err(|e| e.to_string())?;
    Ok(tags.into_iter().map(|tag| tag.name).collect())
}

/// Nimmt an, was ein Blick ergab, und beginnt damit einen Lauf.
fn take(
    app: &AppHandle,
    store: &AutomationStore,
    a: &Automation,
    batch: Batch,
    now: Moment,
) -> Result<(), String> {
    if !batch.events.is_empty() && a.hold(now).is_none() {
        unobstructed(app, a)?;
    }
    let claim = store
        .claim_events(a, &batch, now)
        .map_err(|e| e.to_string())?;
    begin(app, claim, batch.events, BudgetRule::Strict);
    Ok(())
}

/// Vor dem Vergeben: Ein Lauf, der gar nicht starten kann, soll weder Termin
/// noch Ereignis verbrauchen.
fn unobstructed(app: &AppHandle, a: &Automation) -> Result<(), String> {
    let project = &a.draft.project;
    let free =
        within_budget(app, project).and_then(|()| trust::check(project).map_err(|e| e.to_string()));
    if free.is_err() {
        super::inbox::held(app, project);
    }
    free?;
    super::logins::permit(app, a.draft.harness, project)?;
    already_ready(a.draft.harness, project)
}

fn with_forge<T>(
    app: &AppHandle,
    project: &Path,
    work: impl FnOnce(&dyn Forge, &str) -> Result<T, devwerft_core::forge::ForgeError>,
) -> Result<T, String> {
    let accounts = super::forge::accounts_file(app)?;
    let (account, token, repo) = remote_account(&accounts, &project.to_string_lossy())?;
    let http = PoliteClient::default();
    let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
    work(forge.as_ref(), &repo).map_err(|e| e.to_string())
}

/// Was der CI-Wächter zum aktuellen Commit weiß, mit dessen Zeitpunkt. `None`,
/// solange er noch nicht nachgesehen hat oder der Commit schon ein anderer ist.
fn ci_report(app: &AppHandle, project: &Path) -> Option<(CiReport, i64)> {
    let report = app.state::<Arc<CiWatch>>().report(project)?;
    let head = Repo::open(project).ok()?.log(1).ok()?.pop()?;
    (report.sha.as_deref().is_none_or(|sha| sha == head.id)).then_some((report, head.time))
}

fn look(report: &CiReport, committed: i64) -> Option<CiLook<'_>> {
    // Rot, aber gleich noch einmal geprüft: Erst das zweite Ergebnis zählt (ADR-0123).
    let status = report.status.as_ref().filter(|_| !report.undecided)?;
    Some(CiLook {
        branch: report.branch.as_deref(),
        sha: report.sha.as_deref()?,
        committed,
        state: status.state,
        url: status.url.as_deref(),
        failures: &report.failures,
    })
}

/// Lässt einen vergebenen Lauf im Hintergrund arbeiten.
fn begin(app: &AppHandle, claim: Claim, events: Vec<Event>, rule: BudgetRule) {
    let Claim::Run(automation, run) = claim else {
        return;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    app.state::<Automations>().lock().insert(
        automation.id.clone(),
        Turn {
            cancel: Arc::clone(&cancel),
            started: Instant::now(),
            too_long: false,
        },
    );
    changed(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let mut shift = Shift {
            app,
            automation: *automation,
            run: *run,
            status: RunStatus::Failed,
            outcome: Outcome {
                report: "Der Lauf brach unerwartet ab.".into(),
                ..Outcome::default()
            },
            limit: None,
        };
        shift.work(&events, &cancel, rule);
    });
}

/// Ein Lauf. Endet auf jeden Fall mit einem Ergebnis, auch wenn etwas abstürzt.
struct Shift {
    app: AppHandle,
    automation: Automation,
    run: Run,
    status: RunStatus,
    outcome: Outcome,
    /// Der Lauf stieß an eine Nutzungsgrenze, mit deren Ende und seinem Anlass.
    limit: Option<(Option<i64>, Vec<Event>)>,
}

impl Drop for Shift {
    fn drop(&mut self) {
        let id = &self.automation.id;
        self.app
            .state::<Arc<Agents>>()
            .finished(&agent_key(&self.run));
        // Der nächste Start meldet den Lauf als unterbrochen (ADR-0099).
        if sandbox::ending() {
            return;
        }
        let outcome = std::mem::take(&mut self.outcome);
        let (run, now) = (&self.run.id, Moment::now());
        let done = store(&self.app).and_then(|s| {
            match self.limit.take() {
                Some((until, events)) => s.limited(run, &events, until, outcome, now),
                None => s.finish(run, self.status, outcome, now),
            }
            .map_err(|e| e.to_string())
        });
        self.app.state::<Automations>().lock().remove(id);
        match done {
            Ok(a) => report(&self.app, &a, a.runs.iter().find(|r| r.id == self.run.id)),
            Err(err) => diagnostics::fault("Ergebnis einer Automation nicht gespeichert", err),
        }
    }
}

fn agent_key(run: &Run) -> String {
    format!("automation-{}", run.id)
}

/// Legt das Ergebnis in den Posteingang.
fn report(app: &AppHandle, automation: &Automation, run: Option<&Run>) {
    if let Some(item) = run.and_then(|run| sources::automation(automation, run)) {
        super::inbox::finished(app, item);
    }
    changed(app);
}

impl Shift {
    fn work(&mut self, events: &[Event], cancel: &Arc<AtomicBool>, rule: BudgetRule) {
        let mut spent = Spent::default();
        let result = self.job(events, cancel, rule, &mut spent);
        let failed = match result {
            Ok(()) => None,
            Err(FlowError::Cancelled) if !self.too_long() => {
                self.status = RunStatus::Cancelled;
                self.outcome.report.clear();
                None
            }
            Err(FlowError::Cancelled) => Some(
                "Nach zwei Stunden war noch kein Ende in Sicht, deshalb endet der Lauf.".into(),
            ),
            Err(err) => {
                if matches!(err, FlowError::Budget(_) | FlowError::Untrusted(_)) {
                    super::inbox::held(&self.app, &self.automation.draft.project);
                }
                if let FlowError::Limit { until, .. } = err {
                    self.limit = Some((until, events.to_vec()));
                }
                Some(err.to_string())
            }
        };
        if let Some(reason) = failed {
            self.status = RunStatus::Failed;
            self.outcome.report = reason;
        }
        self.outcome.cost_usd = spent.cost_usd;
        self.outcome.tokens = spent.tokens;
    }

    fn too_long(&self) -> bool {
        self.app
            .state::<Automations>()
            .lock()
            .get(&self.automation.id)
            .is_some_and(|turn| turn.too_long)
    }

    /// Meldet den Agenten als laufend an und gibt ihm Budget und Umgebung.
    fn agent(
        &self,
        workdir: &Path,
        autonomy: Autonomy,
        cancel: &Arc<AtomicBool>,
        rule: BudgetRule,
        port: Option<u16>,
    ) -> Result<HarnessAgent, FlowError> {
        let draft = &self.automation.draft;
        let meter = meter(&self.app, &draft.project, draft.harness, "automation", rule);
        meter
            .allow()
            .map_err(|stop| FlowError::Budget(stop.to_string()))?;
        // Beim Probelauf steht der Mensch davor.
        let watch = if self.run.cause == Cause::Trial {
            Watch::Present
        } else {
            Watch::Alone
        };
        let mut env = super::models::session_env(&self.app, draft.harness, workdir, watch)
            .map_err(FlowError::Agent)?;
        if let Some(port) = port {
            env.put("PORT", &port.to_string());
        }
        self.app.state::<Arc<Agents>>().started(
            agent_key(&self.run),
            "automation",
            workdir.to_path_buf(),
            &draft.name,
        );
        let workdir = workdir.to_path_buf();
        Ok(
            HarnessAgent::new(draft.harness, autonomy, workdir, Arc::clone(cancel), meter)
                .with_env(env),
        )
    }

    /// Solange die Einrichtung läuft, bleibt die Kopie für alles andere gesperrt.
    fn set_up(&self, desk: &Desk<'_>, cancel: &Arc<AtomicBool>) -> Result<(), FlowError> {
        let setups = self.app.state::<Setups>();
        let _busy = setups
            .begin_with(&desk.path, Arc::clone(cancel))
            .ok_or_else(|| {
                FlowError::Workspace("Diese Arbeitskopie wird gerade eingerichtet.".into())
            })?;
        desk.set_up(&SetupRun {
            limit: super::checks::limit(&self.app),
            cancel,
        })
    }

    fn job(
        &mut self,
        events: &[Event],
        cancel: &Arc<AtomicBool>,
        rule: BudgetRule,
        spent: &mut Spent,
    ) -> Result<(), FlowError> {
        let draft = self.automation.draft.clone();
        let project = &draft.project;
        let prompt = brief(&self.automation, self.run.cause, events);
        if self.run.cause == Cause::Trial {
            // Der Mensch steht davor, da darf die Einrichtung nachgeholt werden.
            ensure_ready(draft.harness, project, false, || {}).map_err(FlowError::Agent)?;
        } else {
            already_ready(draft.harness, project).map_err(FlowError::Agent)?;
        }
        if self.run.cause == Cause::Trial || draft.autonomy == Autonomy::ReadOnly {
            let mut agent = self.agent(project, Autonomy::ReadOnly, cancel, rule, None)?;
            let result = read(&mut agent, prompt, cancel);
            spent.clone_from(agent.spent());
            self.outcome = result?;
            self.status = RunStatus::Done;
            return Ok(());
        }

        let workspace = |e: &dyn std::fmt::Display| FlowError::Workspace(e.to_string());
        let repo = Repo::open(project).map_err(|e| workspace(&e))?;
        let copies = super::parallel::copies(&self.app).map_err(FlowError::Workspace)?;
        let agent_name = draft.harness.program();
        let from = super::parallel::starting_point(&self.app, project, &repo)
            .map_err(FlowError::Workspace)?;
        let (title, cause) = (&draft.name, self.run.cause);
        let mut desk = Desk::open(&copies, &repo, title, agent_name, cause, from.as_deref())
            .map_err(|e| workspace(&e))?;
        let result = (|| {
            let ready = self.set_up(&desk, cancel).and_then(|()| {
                ensure_ready(draft.harness, &desk.path, false, || {}).map_err(FlowError::Agent)
            });
            // Auch nach einem Fehler: Reste der Einrichtung sind keine Arbeit.
            desk.settle().map_err(|e| workspace(&e))?;
            ready?;
            let prompt = desk.brief(prompt);
            let mut agent = self.agent(&desk.path, draft.autonomy, cancel, rule, desk.port())?;
            let http = UreqClient::default();
            let gate = PackageGate::new(&desk.path, &http, super::packages::cooldown(&self.app));
            let checker = SystemChecker::new(&desk.path, super::checks::runner(&self.app, cancel))
                .guarded(gate)
                .supplied(desk.supplier().map_err(|e| workspace(&e))?);
            let result = change(&mut agent, prompt, self.run.cause, &desk, &checker, cancel);
            spent.clone_from(agent.spent());
            result
        })();
        // Auch nach einem Fehler bleibt angefangene Arbeit erhalten.
        let (worktree, files) = desk.close();
        let result = result.map(|outcome| self.outcome = outcome);
        self.outcome.worktree = worktree;
        self.outcome.files = files;
        if result.is_ok() {
            self.status = RunStatus::Done;
        }
        result
    }
}

/// Eine Automation, wie die Oberfläche sie braucht.
#[derive(Debug, Serialize)]
pub struct AutomationView {
    #[serde(flatten)]
    automation: Automation,
    /// Wann ein Lauf nach einer Nutzungsgrenze neu beginnt, in Unix-Sekunden.
    resumes: Option<i64>,
    /// Nächster Termin in Unix-Sekunden.
    next_run: Option<i64>,
    hold: Option<Hold>,
    /// Stand von heute und diesem Monat.
    used: Tally,
}

#[derive(Debug, Serialize)]
pub struct AutomationsOverview {
    automations: Vec<AutomationView>,
    /// Der Autopilot ist insgesamt angehalten, dann ruhen auch Automationen.
    paused: bool,
    /// Läuft die App bei geschlossenem Fenster weiter?
    background: bool,
}

/// Automationen eines Projekts, die älteste zuerst.
#[tauri::command]
pub async fn automations_list(
    app: AppHandle,
    project: PathBuf,
) -> Result<AutomationsOverview, String> {
    blocking(move || {
        let now = Moment::now();
        let all = store(&app)?.list().map_err(|e| e.to_string())?;
        let (paused, background) = super::autopilot::standing(&app);
        Ok::<_, String>(AutomationsOverview {
            automations: all
                .into_iter()
                .filter(|a| a.draft.project == project)
                .map(|a| AutomationView {
                    next_run: a.next_slot(now.local).and_then(super::autopilot::unix),
                    hold: a.hold(now),
                    resumes: a.resumes(),
                    used: a.tally(now),
                    automation: a,
                })
                .collect(),
            paused,
            background,
        })
    })
    .await
}

/// So viele Termine sieht der Mensch, bevor er speichert.
const PREVIEW: usize = 3;

/// Liest aus einem Satz, wann etwas laufen soll, ohne Agenten (ADR-0121).
#[tauri::command]
pub fn automation_read(sentence: String, answers: Answers) -> Result<Reading, String> {
    understand(&sentence, &answers).map_err(|e| e.to_string())
}

/// Fragt auf Klick einen Agenten, wann etwas laufen soll. Er liest nur.
#[tauri::command]
pub async fn automation_ask(
    app: AppHandle,
    project: PathBuf,
    harness: HarnessKind,
    sentence: String,
    over_budget: Option<bool>,
) -> Result<Answers, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    blocking(move || {
        trust::check(&project).map_err(|e| e.to_string())?;
        ensure_ready(harness, &project, false, || {})?;
        let meter = meter(&app, &project, harness, "automation", rule(over_budget));
        meter.allow().map_err(|stop| stop.to_string())?;
        let env = super::models::session_env(&app, harness, &project, Watch::Present)?;
        let agents = app.state::<Arc<Agents>>().inner().clone();
        let key = format!("automation-words-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let _claim = agents.claim(key, "automation", &project, &sentence, Use::Reads)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let mut agent = HarnessAgent::new(
            harness,
            Autonomy::ReadOnly,
            project,
            Arc::clone(&cancel),
            meter,
        )
        .with_env(env);
        ask_agent(&mut agent, &sentence, &cancel).map_err(|e| e.to_string())
    })
    .await
}

/// Die nächsten Termine in Unix-Sekunden, noch bevor etwas gespeichert ist.
#[tauri::command]
pub fn automation_next(trigger: Trigger) -> Vec<i64> {
    trigger
        .upcoming(Moment::now().local, PREVIEW)
        .into_iter()
        .filter_map(super::autopilot::unix)
        .collect()
}

/// Legt eine Automation an oder ändert sie. Neue sind ausgeschaltet.
#[tauri::command]
pub async fn automation_save(
    app: AppHandle,
    id: Option<String>,
    draft: Draft,
) -> Result<String, String> {
    blocking(move || {
        let store = store(&app)?;
        let now = Moment::now();
        let before = id
            .as_deref()
            .map(|id| store.get(id))
            .transpose()
            .map_err(|e| e.to_string())?;
        let saved = match &before {
            Some(before) => store.edit(&before.id, draft, now),
            None => store.create(draft, now),
        }
        .map_err(|e| e.to_string())?;
        // Der Auslöser ist ein anderer: nicht erst beim nächsten Blick beginnen.
        if saved.enabled {
            first_look(&app, &store, &saved)?;
        }
        changed(&app);
        Ok::<_, String>(saved.id)
    })
    .await
}

/// Schaltet ein oder aus. Beim Einschalten nimmt der erste Blick den Stand beim
/// Git-Dienst auf. Geht das nicht, bleibt sie aus und der Mensch erfährt es.
#[tauri::command]
pub async fn automation_enable(app: AppHandle, id: String, enabled: bool) -> Result<(), String> {
    blocking(move || {
        let store = store(&app)?;
        let now = Moment::now();
        if enabled {
            let a = store.get(&id).map_err(|e| e.to_string())?;
            // Prüft Konto, Dienst und Wächter, bevor sich etwas ändert.
            if matches!(a.draft.trigger, Trigger::Ci { .. }) {
                with_forge(&app, &a.draft.project, |_, _| Ok(()))?;
            } else {
                look_around(&app, &store, &a, None, now)?;
            }
        }
        let a = store
            .set_enabled(&id, enabled, now)
            .map_err(|e| e.to_string())?;
        if enabled {
            first_look(&app, &store, &a)?;
        }
        changed(&app);
        Ok::<_, String>(())
    })
    .await
}

/// Nimmt gleich den Stand auf, damit ab jetzt alles zählt.
fn first_look(app: &AppHandle, store: &AutomationStore, a: &Automation) -> Result<(), String> {
    if a.draft.trigger.is_event()
        && a.marks.events.is_none()
        && let Err(problem) = on_event(app, store, a)
    {
        store.trouble(&a.id, &problem).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn automation_remove(app: AppHandle, id: String) -> Result<(), String> {
    blocking(move || {
        store(&app)?.remove(&id).map_err(|e| e.to_string())?;
        super::inbox::forget(&app, &format!("done:automation:{id}"));
        changed(&app);
        Ok::<_, String>(())
    })
    .await
}

/// Probelauf: Der Agent liest nur und beschreibt, was er tun würde.
#[tauri::command]
pub async fn automation_trial(
    app: AppHandle,
    id: String,
    over_budget: Option<bool>,
) -> Result<(), String> {
    blocking(move || {
        let rule = rule(over_budget);
        let store = store(&app)?;
        let a = store.get(&id).map_err(|e| e.to_string())?;
        let project = &a.draft.project;
        if rule == BudgetRule::Strict {
            within_budget(&app, project)?;
        }
        let now = Moment::now();
        let example = match &a.draft.trigger {
            Trigger::Ci { .. } => ci_report(&app, project)
                .and_then(|(report, committed)| events::ci_example(&look(&report, committed)?)),
            trigger @ (Trigger::Issue(_) | Trigger::Comment(_) | Trigger::Merged(_)) => {
                with_forge(&app, project, |forge, repo| {
                    events::example(forge, repo, trigger, now.unix)
                })?
            }
            trigger => nearby(&app, &store, &a)?.and_then(|look| events::latest(trigger, look)),
        };
        let claim = store
            .claim_trial(&id, example.as_ref(), now)
            .map_err(|e| e.to_string())?;
        if matches!(claim, Claim::Held(_)) {
            return Err::<(), String>(
                "Das eigene Budget dieser Automation ist für diesen Monat aufgebraucht.".into(),
            );
        }
        begin(&app, claim, example.into_iter().collect(), rule);
        Ok(())
    })
    .await
}

/// Der Lauf soll nach der Nutzungsgrenze doch nicht neu beginnen.
#[tauri::command]
pub async fn automation_skip(app: AppHandle, id: String) -> Result<(), String> {
    blocking(move || {
        store(&app)?.skip_again(&id).map_err(|e| e.to_string())?;
        changed(&app);
        Ok::<_, String>(())
    })
    .await
}

#[tauri::command]
pub fn automation_stop(app: AppHandle, id: String) {
    if let Some(turn) = app.state::<Automations>().lock().get(&id) {
        turn.cancel.store(true, Ordering::Relaxed);
    }
}
