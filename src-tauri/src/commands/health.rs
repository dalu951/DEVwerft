//! Codegesundheit (ADR-0161): messen und höchstens einmal im Monat etwas
//! Kleines aufräumen lassen. Die Regeln stehen in `devwerft_core::care::health`,
//! hier stehen Start, Arbeitskopie und Vorschlag.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use devwerft_core::automation::work::Desk;
use devwerft_core::care::PackageGate;
use devwerft_core::care::health::{
    Ending, Health, HealthStore, Kit, Page, Point, Stage, Target, Tidied, Tidy, choose, measure_at,
    past, pull_request, shortened, tidy,
};
use devwerft_core::diagnostics;
use devwerft_core::flow::{Delivery, FlowError, ForgeDelivery, HarnessAgent, SystemChecker};
use devwerft_core::forge::{AccountStore, PoliteClient, PrState, UreqClient, client_for};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::BudgetRule;
use devwerft_core::inbox::sources;
use devwerft_core::logins::Watch;
use devwerft_core::sandbox;
use devwerft_core::trial::{Look, Route, visit_with};
use devwerft_core::trust;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::care::{now, remote_account};
use super::forge::{Keyring, accounts_file};
use super::history::{meter, rule, within_budget};
use super::parallel::{Setups, copies};
use super::projects::Agents;
use super::sessions::{already_ready, ensure_ready};
use super::upgrade::newest_main;

const CHANGED: &str = "health-changed";
const DAY: i64 = 24 * 60 * 60;
/// So lange wartet der Autopilot, wenn gerade etwas im Weg steht.
const LATER: i64 = DAY;
/// Gibt es nichts aufzuräumen, sieht er nach einer Woche wieder nach.
const NOTHING: i64 = 7 * DAY;
/// Ein kleiner Schritt dauert nicht länger.
const LONGEST: Duration = Duration::from_secs(2 * 60 * 60);

const WAITS: &str =
    "Der letzte Aufräumvorschlag wartet noch auf dich. Übernimm oder verwirf ihn zuerst.";

/// Projekte, in denen gerade aufgeräumt wird.
#[derive(Default)]
pub struct Tidying(Mutex<HashMap<PathBuf, Live>>);

struct Live {
    cancel: Arc<AtomicBool>,
    /// Fehlt, solange noch nach etwas zum Aufräumen gesucht wird.
    stage: Option<Stage>,
}

impl Tidying {
    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Live>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn store(app: &AppHandle) -> Result<HealthStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| HealthStore::new(dir.join("codegesundheit.json")))
        .map_err(|e| e.to_string())
}

fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
}

/// Beim Start der App: Was noch als laufend gilt, brach mit ihr ab. Seine Kopie
/// ist ungeprüft und wertlos.
pub fn recover(app: &AppHandle) {
    let broken = store(app).and_then(|s| s.interrupted(now()).map_err(|e| e.to_string()));
    match broken {
        Ok(broken) => {
            for (project, tidy) in broken {
                if let Some(copy) = &tidy.copy {
                    clear(app, &project, copy);
                }
            }
        }
        Err(err) => diagnostics::fault("Aufräumversuche nicht lesbar", err),
    }
}

/// Entfernt eine Arbeitskopie samt Branch.
fn clear(app: &AppHandle, project: &Path, copy: &str) {
    let done = Repo::open(project)
        .map_err(|e| e.to_string())
        .and_then(|repo| {
            // Vielleicht hat der Mensch sie schon selbst entfernt.
            if repo.worktree(copy).is_err() {
                return Ok(());
            }
            copies(app)?
                .remove(&repo, copy, None)
                .map_err(|e| e.to_string())
        });
    if let Err(err) = done {
        diagnostics::fault("Arbeitskopie vom Aufräumen nicht entfernt", err);
    }
}

#[derive(Debug, Serialize)]
pub struct HealthView {
    /// `None`, solange im Projekt nichts gesichert ist.
    health: Option<Health>,
    /// Wann der gemessene Stand entstand.
    at: i64,
    past: Vec<Point>,
    tidies: Vec<Tidy>,
    /// Ab wann ein Klick auf „Jetzt aufräumen“ geht.
    open_from: i64,
    /// Wann der Autopilot frühestens wieder nachsieht.
    next: i64,
    /// Agent des Autopiloten, `None`, wenn er hier nicht aufräumt.
    auto: Option<HarnessKind>,
    running: bool,
    stage: Option<Stage>,
}

#[tauri::command]
pub async fn health_view(app: AppHandle, project: PathBuf) -> Result<HealthView, String> {
    blocking(move || {
        let page = store(&app)?.page(&project).map_err(|e| e.to_string())?;
        let (health, at, points) = measured(&project)?.map_or_else(
            || (None, 0, Vec::new()),
            |(health, at, points)| (Some(health), at, points),
        );
        let (running, stage) = app
            .state::<Tidying>()
            .lock()
            .get(&project)
            .map_or((false, None), |live| (true, live.stage));
        Ok::<_, String>(HealthView {
            health,
            at,
            past: points,
            open_from: page.open_from(),
            next: page.next(),
            tidies: page.tidies,
            auto: super::autopilot::tidies(&app, &project),
            running,
            stage,
        })
    })
    .await
}

/// Misst den Hauptzweig, wie er zuletzt geholt wurde, samt Verlauf.
fn measured(project: &Path) -> Result<Option<(Health, i64, Vec<Point>)>, String> {
    let repo = Repo::open(project).map_err(|e| e.to_string())?;
    let Some(main) = repo.default_branch() else {
        return Ok(None);
    };
    let name = if repo.has_remote_branch("origin", &main) {
        format!("origin/{main}")
    } else {
        main
    };
    let Ok(commit) = repo.commit_named(&name) else {
        return Ok(None);
    };
    let read = || {
        let at = repo.commits_at(&commit, &[i64::MAX])?;
        let health = shortened(measure_at(&repo, &commit)?);
        let points = past(&repo, &commit, now())?;
        Ok((health, at.first().map_or(0, |(_, at)| *at), points))
    };
    read()
        .map(Some)
        .map_err(|e: devwerft_core::git::GitError| e.to_string())
}

/// Räumt auf Klick auf. Der Mensch ist dabei und darf das Budget übergehen.
#[tauri::command]
pub async fn health_tidy(
    app: AppHandle,
    project: PathBuf,
    harness: HarnessKind,
    over_budget: Option<bool>,
) -> Result<(), String> {
    blocking(move || {
        trust::check(&project).map_err(|e| e.to_string())?;
        let rule = rule(over_budget);
        meter(&app, &project, harness, "care", rule)
            .allow()
            .map_err(|stop| stop.to_string())?;
        ensure_ready(harness, &project, false, || {})?;
        let slot = Slot::take(&app, &project).ok_or("In diesem Projekt wird gerade aufgeräumt.")?;
        let page = store(&app)?.page(&project).map_err(|e| e.to_string())?;
        if waits(&app, &project, &page)? {
            return Err(WAITS.to_string());
        }
        let order = order(&app, &project, &page, harness, Watch::Present, rule)?
            .ok_or("Hier gibt es gerade nichts aufzuräumen.")?;
        launch(slot, order)
    })
    .await
}

#[tauri::command]
pub fn health_stop(app: AppHandle, project: PathBuf) {
    if let Some(live) = app.state::<Tidying>().lock().get(&project) {
        live.cancel.store(true, Ordering::Relaxed);
    }
}

/// Der Autopilot sieht nach, ob es Zeit zum Aufräumen ist. Hält ihn nicht auf:
/// Gemessen und gearbeitet wird nebenher.
pub fn look(app: &AppHandle, project: &Path) {
    let Some(harness) = super::autopilot::tidies(app, project) else {
        return;
    };
    let page = store(app).and_then(|s| s.page(project).map_err(|e| e.to_string()));
    let page = match page {
        Ok(page) if page.next() <= now() => page,
        Ok(_) => return,
        Err(err) => return diagnostics::fault("Aufräumversuche nicht lesbar", err),
    };
    let Some(slot) = Slot::take(app, project) else {
        return;
    };
    std::thread::spawn(move || {
        let (app, project) = (slot.app.clone(), slot.project.clone());
        let rest = match prepare(&app, &project, &page, harness) {
            Ok(Some(order)) => match launch(slot, order) {
                Ok(()) => return,
                Err(err) => {
                    diagnostics::fault("Aufräumen nicht begonnen", err);
                    LATER
                }
            },
            Ok(None) => NOTHING,
            // Budget, Freigabe und Anmeldung stehen schon im Posteingang.
            Err(_) => LATER,
        };
        let noted =
            store(&app).and_then(|s| s.rest(&project, now() + rest).map_err(|e| e.to_string()));
        if let Err(err) = noted {
            diagnostics::fault("Pause vor dem Aufräumen nicht gespeichert", err);
        }
    });
}

/// Alles, was ohne Kosten gegen einen Start spricht, zuerst.
fn prepare(
    app: &AppHandle,
    project: &Path,
    page: &Page,
    harness: HarnessKind,
) -> Result<Option<Order>, String> {
    let free =
        within_budget(app, project).and_then(|()| trust::check(project).map_err(|e| e.to_string()));
    if free.is_err() {
        super::inbox::held(app, project);
    }
    free?;
    super::logins::permit(app, harness, project)?;
    already_ready(harness, project)?;
    if waits(app, project, page)? {
        return Err(WAITS.into());
    }
    order(
        app,
        project,
        page,
        harness,
        Watch::Alone,
        BudgetRule::Strict,
    )
}

/// Wartet der letzte Vorschlag noch auf den Menschen? Ein zweiter daneben würde
/// nur stören.
fn waits(app: &AppHandle, project: &Path, page: &Page) -> Result<bool, String> {
    let last = page.tidies.first();
    match last.and_then(|t| t.ending.as_ref().map(|e| (t, e))) {
        Some((tidy, Ending::Ready)) => {
            let repo = Repo::open(project).map_err(|e| e.to_string())?;
            Ok(tidy
                .copy
                .as_deref()
                .is_some_and(|copy| repo.worktree(copy).is_ok()))
        }
        Some((_, Ending::Proposed { url })) => {
            let accounts = accounts_file(app)?;
            // Ohne Konto lässt sich nicht nachsehen, dann hält er auch nicht auf.
            let Ok((account, token, name)) = remote_account(&accounts, &project.to_string_lossy())
            else {
                return Ok(false);
            };
            let http = PoliteClient::default();
            let open = client_for(&account, &token, &http)
                .and_then(|forge| forge.list_pull_requests(&name, PrState::Open))
                .map_err(|e| e.to_string())?;
            Ok(open.iter().any(|pr| pr.html_url == *url))
        }
        _ => Ok(false),
    }
}

struct Order {
    harness: HarnessKind,
    target: Target,
    /// Der Zweig, von dem es ausgeht und in den der Vorschlag soll.
    from: String,
    watch: Watch,
    rule: BudgetRule,
}

fn order(
    app: &AppHandle,
    project: &Path,
    page: &Page,
    harness: HarnessKind,
    watch: Watch,
    rule: BudgetRule,
) -> Result<Option<Order>, String> {
    let repo = Repo::open(project).map_err(|e| e.to_string())?;
    let Some(from) = newest_main(app, &repo) else {
        return Ok(None);
    };
    let commit = repo.commit_named(&from).map_err(|e| e.to_string())?;
    let health = measure_at(&repo, &commit).map_err(|e| e.to_string())?;
    Ok(choose(&health, &page.shelved(now())).map(|target| Order {
        harness,
        target,
        from,
        watch,
        rule,
    }))
}

/// Solange es ihn gibt, räumt hier niemand sonst auf.
struct Slot {
    app: AppHandle,
    project: PathBuf,
    cancel: Arc<AtomicBool>,
}

impl Slot {
    fn take(app: &AppHandle, project: &Path) -> Option<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let tidying = app.state::<Tidying>();
            let mut live = tidying.lock();
            if live.contains_key(project) {
                return None;
            }
            let entry = Live {
                cancel: Arc::clone(&cancel),
                stage: None,
            };
            live.insert(project.to_path_buf(), entry);
        }
        changed(app, project);
        Some(Self {
            app: app.clone(),
            project: project.to_path_buf(),
            cancel,
        })
    }

    fn stage(&self, stage: Stage) {
        if let Some(live) = self.app.state::<Tidying>().lock().get_mut(&self.project) {
            live.stage = Some(stage);
        }
        changed(&self.app, &self.project);
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.app.state::<Tidying>().lock().remove(&self.project);
        changed(&self.app, &self.project);
    }
}

fn launch(slot: Slot, order: Order) -> Result<(), String> {
    let alone = order.watch == Watch::Alone;
    let tidy = store(&slot.app)?
        .begin(&slot.project, &order.target, order.harness, alone, now())
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        let mut shift = Shift {
            slot,
            order,
            tidy,
            worked: false,
            copy: None,
        };
        let started = Instant::now();
        let watched = Arc::downgrade(&shift.slot.cancel);
        std::thread::spawn(move || {
            while let Some(cancel) = watched.upgrade() {
                if started.elapsed() > LONGEST {
                    cancel.store(true, Ordering::Relaxed);
                }
                drop(cancel);
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        let ending = shift.work();
        let late = started.elapsed() > LONGEST;
        shift.tidy.ending = Some(match ending {
            Ok(ending) => ending,
            Err(FlowError::Cancelled) if !late => Ending::Cancelled,
            Err(FlowError::Cancelled) => Ending::Stopped {
                reason: "Nach zwei Stunden war noch kein Ende in Sicht.".into(),
                detail: String::new(),
            },
            Err(err) => {
                // Bis dahin kam kein Agent zum Arbeiten.
                shift.worked &= !matches!(err, FlowError::Limit { .. } | FlowError::Budget(_));
                Ending::Stopped {
                    reason: err.to_string(),
                    detail: String::new(),
                }
            }
        });
    });
    Ok(())
}

/// Ein Versuch. Endet auf jeden Fall mit einem Ergebnis, auch wenn etwas
/// abstürzt.
struct Shift {
    slot: Slot,
    order: Order,
    tidy: Tidy,
    /// Der Agent hat angefangen, der Versuch zählt.
    worked: bool,
    /// Arbeitskopie, die noch niemand braucht.
    copy: Option<String>,
}

impl Drop for Shift {
    fn drop(&mut self) {
        let (app, project) = (&self.slot.app, &self.slot.project);
        app.state::<Arc<Agents>>().finished(&agent_key(&self.tidy));
        // Der nächste Start meldet ihn als unterbrochen (ADR-0099).
        if sandbox::ending() {
            return;
        }
        if let Some(copy) = &self.copy {
            clear(app, project, copy);
            self.tidy.copy = None;
        }
        let tidy = &mut self.tidy;
        tidy.finished = Some(now());
        let ending = tidy.ending.get_or_insert_with(|| Ending::Stopped {
            reason: "Das Aufräumen brach unerwartet ab.".into(),
            detail: String::new(),
        });
        // Ohne Aufsicht zählt auch ein gescheiterter Versuch, er hat gekostet.
        tidy.free = *ending == Ending::Cancelled
            || matches!(ending, Ending::Stopped { .. }) && !(self.worked && tidy.alone);
        let done = store(app).and_then(|s| {
            s.update(project, tidy.id, |t| t.clone_from(tidy))
                .map_err(|e| e.to_string())?;
            if tidy.free {
                s.rest(project, now() + NOTHING)
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        });
        if let Err(err) = done {
            diagnostics::fault("Ergebnis vom Aufräumen nicht gespeichert", err);
        }
        if let Some(item) = sources::health(project, tidy) {
            super::inbox::finished(app, item);
        }
    }
}

fn agent_key(tidy: &Tidy) -> String {
    format!("tidy-{}", tidy.id)
}

fn workspace(err: impl std::fmt::Display) -> FlowError {
    FlowError::Workspace(err.to_string())
}

impl Shift {
    fn work(&mut self) -> Result<Ending, FlowError> {
        let app = self.slot.app.clone();
        let project = self.slot.project.clone();
        let cancel = Arc::clone(&self.slot.cancel);
        let harness = self.order.harness;
        self.slot.stage(Stage::Baseline);

        let repo = Repo::open(&project).map_err(workspace)?;
        let copies = copies(&app).map_err(workspace)?;
        let mut desk = Desk::open_at(
            &copies,
            &repo,
            self.tidy.title(),
            harness.program(),
            &self.order.from,
        )
        .map_err(workspace)?;
        self.copy = Some(desk.name().to_string());
        let branch = repo.worktree(desk.name()).map_err(workspace)?.branch;
        self.tidy.copy.clone_from(&self.copy);
        self.tidy.branch = Some(branch.clone());
        store(&app)
            .and_then(|s| {
                s.update(&project, self.tidy.id, |t| t.clone_from(&self.tidy))
                    .map_err(|e| e.to_string())
            })
            .map_err(FlowError::Workspace)?;
        // Solange der Agent arbeitet, bleibt die Kopie für alles andere gesperrt.
        let setups = app.state::<Setups>();
        let _busy = setups
            .begin_with(&desk.path, Arc::clone(&cancel))
            .ok_or_else(|| workspace("Diese Arbeitskopie wird gerade eingerichtet."))?;
        ensure_ready(harness, &desk.path, false, || {}).map_err(FlowError::Agent)?;
        desk.settle().map_err(workspace)?;

        let meter = meter(&app, &project, harness, "care", self.order.rule);
        meter
            .allow()
            .map_err(|stop| FlowError::Budget(stop.to_string()))?;
        let mut env = super::models::session_env(&app, harness, &desk.path, self.order.watch)
            .map_err(FlowError::Agent)?;
        if let Some(port) = desk.port() {
            env.put("PORT", &port.to_string());
        }
        app.state::<Arc<Agents>>().started(
            agent_key(&self.tidy),
            "care",
            desk.path.clone(),
            &self.tidy.subject(),
        );
        let autonomy = if harness.supports(Autonomy::Autonomous) {
            Autonomy::Autonomous
        } else {
            Autonomy::Careful
        };
        let root = desk.path.clone();
        let mut agent =
            HarnessAgent::new(harness, autonomy, root, Arc::clone(&cancel), meter).with_env(env);
        let http = UreqClient::default();
        let checker = SystemChecker::new(&desk.path, super::checks::runner(&app, &cancel))
            .guarded(PackageGate::new(
                &desk.path,
                &http,
                super::packages::cooldown(&app),
            ))
            .supplied(desk.supplier().map_err(workspace)?);
        let play = |dir: &Path, routes: &[Route]| replay(&app, &project, dir, routes, &cancel);
        let (slot, worked) = (&self.slot, &mut self.worked);
        let result = tidy(
            &desk,
            &copies,
            &repo,
            &self.order.target,
            &mut Kit {
                agent: &mut agent,
                checker: &checker,
                play: &play,
                cancel: &cancel,
            },
            &mut |stage| {
                *worked |= stage == Stage::Changing;
                slot.stage(stage);
            },
        )?;
        let after = match result {
            Tidied::Dropped(reason) => return Ok(Ending::Dropped { reason }),
            Tidied::Done { after, .. } => after,
        };
        self.tidy.after = Some(after);
        // Ab hier ist die Kopie ein Ergebnis und bleibt, wenn etwas schiefgeht.
        let name = desk.name().to_string();
        self.copy = None;
        let (title, body) = pull_request(&self.order.target, &after);
        let sent = self.propose(&branch, &name, &title, &body);
        match sent {
            Ok(Some(url)) => {
                if let Err(err) = copies.remove(&repo, &name, Some(&title)) {
                    diagnostics::fault("Arbeitskopie vom Aufräumen nicht entfernt", err);
                }
                self.tidy.copy = None;
                Ok(Ending::Proposed { url })
            }
            Ok(None) => Ok(Ending::Ready),
            Err(err) => {
                diagnostics::fault("Aufräumvorschlag nicht übertragen", err);
                Ok(Ending::Ready)
            }
        }
    }

    /// Legt den Vorschlag beim Git-Dienst an. `None` ohne verbundenes Konto,
    /// dann bleibt er auf diesem Rechner.
    fn propose(
        &self,
        branch: &str,
        copy: &str,
        title: &str,
        body: &str,
    ) -> Result<Option<String>, String> {
        let (app, project) = (&self.slot.app, &self.slot.project);
        let accounts = accounts_file(app)?;
        if remote_account(&accounts, &project.to_string_lossy()).is_err() {
            return Ok(None);
        }
        let repo = Repo::open(project).map_err(|e| e.to_string())?;
        copies(app)?
            .purge(&repo, copy, title)
            .map_err(|e| e.to_string())?;
        let base = self.order.from.strip_prefix("origin/");
        let http = PoliteClient::default();
        ForgeDelivery {
            root: project.clone(),
            accounts: AccountStore::new(&accounts, &Keyring),
            http: &http,
            cancel: Arc::clone(&self.slot.cancel),
        }
        .publish(branch, Some(base.unwrap_or(&self.order.from)), title, body)
        .map(|report| report.pr_url)
        .map_err(|e| e.to_string())
    }
}

/// Spielt Klickwege im echten Browser nach und nennt, was nicht klappte.
fn replay(
    app: &AppHandle,
    project: &Path,
    dir: &Path,
    routes: &[Route],
    cancel: &AtomicBool,
) -> Result<Vec<String>, String> {
    let env = super::keys::env(app, project)?;
    let browser = super::journey::browser_dir(app)?;
    let language = super::journey::language(app, project).unwrap_or_else(|_| "de".into());
    let look = Look {
        project: dir,
        language: &language,
        routes,
        // Es geht nur um die Klickwege, nicht um das Aussehen.
        earlier: &[],
    };
    let visit = visit_with(&look, &env, Some(&browser), cancel);
    if visit.unseen.is_some() {
        return Err(
            "Die Klickwege des Projekts ließen sich im Browser nicht nachspielen.".to_string(),
        );
    }
    // Startet das Produkt nicht, klappt keiner davon.
    if visit.faults.iter().any(|f| f.kind.blocking()) || visit.tried.len() < routes.len() {
        return Ok(routes.iter().map(|r| r.feature.clone()).collect());
    }
    Ok(visit
        .tried
        .into_iter()
        .filter(|t| t.failure.is_some())
        .map(|t| t.route.feature)
        .collect())
}
