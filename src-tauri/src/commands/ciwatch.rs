//! CI-Wächter (ADR-0025): schaut im Hintergrund regelmäßig nach, ob die CI
//! des aktuellen Commits in einem Projekt rot ist, lädt die wichtigen Stellen
//! aus dem Protokoll und lässt den Agenten reparieren. Die Oberfläche erfährt
//! jeden neuen Stand über das Ereignis `ci-watch`, den Fortschritt einer
//! Reparatur über `ci-fix`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use devwerft_core::care::{DirRunner, PackageGate, SystemDirRunner};
use devwerft_core::ciwatch::{
    FailedCheck, FixContext, FixLedger, FixTarget, Next, Order, Repair, RepairEvent, RepairOutcome,
    Shaky, Verdict, Wobbles, brief, brief_again, commit_title, failures_with_logs, is_default,
    safe_to_restart,
};
use devwerft_core::flow::{ForgeDelivery, GitWorkspace, HarnessAgent, SystemChecker};
use devwerft_core::forge::{
    AccountStore, CiCheck, CiState, CiStatus, Forge, ForgeError, PoliteClient, UreqClient,
    client_for,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{BudgetRule, Meter};
use devwerft_core::inbox::{Item, sources};
use devwerft_core::logins::Watch;
use devwerft_core::project::{ProjectRegistry, Use, belongs_to};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::care::remote_account;
use super::forge::{Keyring, accounts_file};
use super::projects::{Agents, Claim};
use super::sessions::ensure_ready;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Einstellungen des Wächters (`ci-waechter.json` im Konfigordner).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchSettings {
    /// Rote CI selbst reparieren lassen. Aus: nur melden.
    pub auto_fix: bool,
    /// Welcher Agent repariert.
    pub harness: HarnessKind,
    /// Abstand zwischen zwei Durchgängen in Sekunden.
    pub interval_secs: u64,
}

impl Default for WatchSettings {
    fn default() -> Self {
        Self {
            auto_fix: true,
            harness: HarnessKind::Claude,
            interval_secs: 120,
        }
    }
}

const MIN_INTERVAL: u64 = 30;
/// Solange etwas läuft, schaut der Wächter öfter nach.
const PENDING_INTERVAL: u64 = 30;

/// Stand einer Reparatur, für die Oberfläche.
#[derive(Debug, Clone, Serialize)]
pub struct FixView {
    pub id: u64,
    pub running: bool,
    pub manual: bool,
    pub target: FixTarget,
    pub started: i64,
    pub events: Vec<RepairEvent>,
    pub outcome: Option<RepairOutcome>,
}

/// Was der Wächter zu einem Projekt weiß.
#[derive(Debug, Clone, Serialize)]
pub struct CiReport {
    pub path: String,
    pub branch: Option<String>,
    pub sha: Option<String>,
    /// `None`, wenn der Dienst den Commit (noch) nicht kennt oder kein Konto
    /// verbunden ist.
    pub status: Option<CiStatus>,
    pub checks: Vec<CiCheck>,
    /// Rote Prüfungen mit Protokollauszug.
    pub failures: Vec<FailedCheck>,
    /// Warum der Wächter nicht selbst repariert, wenn die CI rot ist.
    pub hold: Option<String>,
    /// Die roten Prüfungen laufen noch einmal oder warten darauf (ADR-0123).
    /// Bis dahin steht nicht fest, ob der Fehler echt ist.
    pub undecided: bool,
    /// Tests, die ohne Änderung am Code mal rot und mal grün waren.
    pub shaky: Vec<Shaky>,
    pub fix: Option<FixView>,
    pub problem: Option<String>,
    pub checked_at: i64,
}

impl CiReport {
    fn empty(path: &str) -> Self {
        Self {
            path: path.to_string(),
            branch: None,
            sha: None,
            status: None,
            checks: Vec::new(),
            failures: Vec::new(),
            hold: None,
            undecided: false,
            shaky: Vec::new(),
            fix: None,
            problem: None,
            checked_at: now(),
        }
    }
}

#[derive(Serialize, Clone)]
struct FixEvent<'a> {
    path: &'a str,
    id: u64,
    event: &'a RepairEvent,
}

struct FixRun {
    view: FixView,
    cancel: Arc<AtomicBool>,
}

/// Zustand des Wächters, von Hintergrund-Thread und Befehlen geteilt.
#[derive(Default)]
pub struct CiWatch {
    settings: Mutex<Option<WatchSettings>>,
    reports: Mutex<HashMap<String, CiReport>>,
    fixes: Mutex<HashMap<String, FixRun>>,
    ledger: Mutex<Option<FixLedger>>,
    wobbles: Mutex<Option<Wobbles>>,
    next: AtomicU64,
    /// Weckt den Hintergrund-Thread vorzeitig (neue Einstellungen, Reparatur fertig).
    wake: (Mutex<bool>, Condvar),
}

fn config_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join(name))
        .map_err(|err| err.to_string())
}

impl CiWatch {
    fn settings(&self, app: &AppHandle) -> WatchSettings {
        let mut guard = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get_or_insert_with(|| {
                config_file(app, "ci-waechter.json")
                    .ok()
                    .and_then(|f| devwerft_core::damaged::read(&f).ok())
                    .unwrap_or_default()
            })
            .clone()
    }

    fn with_ledger<T>(&self, app: &AppHandle, work: impl FnOnce(&mut FixLedger) -> T) -> T {
        let mut guard = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        let ledger = guard.get_or_insert_with(|| match config_file(app, "ci-reparaturen.json") {
            Ok(file) => FixLedger::load(&file),
            Err(_) => FixLedger::default(),
        });
        work(ledger)
    }

    fn with_wobbles<T>(&self, app: &AppHandle, work: impl FnOnce(&mut Wobbles) -> T) -> T {
        let mut guard = self.wobbles.lock().unwrap_or_else(|e| e.into_inner());
        let known = guard.get_or_insert_with(|| match config_file(app, "ci-wackelig.json") {
            Ok(file) => Wobbles::load(&file),
            Err(_) => Wobbles::default(),
        });
        work(known)
    }

    /// Die roten Prüfungen eines Stands wurden von Hand neu gestartet. Das ist
    /// zugleich der eine Neustart, den der Wächter sonst selbst macht.
    pub fn restarted(&self, app: &AppHandle, project: &str, sha: &str) {
        self.with_wobbles(app, |w| w.restarted(project, sha, now()));
    }

    fn fix_view(&self, path: &str) -> Option<FixView> {
        self.fixes
            .lock()
            .ok()?
            .get(path)
            .map(|run| run.view.clone())
    }

    fn fixing(&self, path: &str) -> bool {
        self.fixes
            .lock()
            .map(|f| f.get(path).is_some_and(|r| r.view.running))
            .unwrap_or(false)
    }

    fn wake_up(&self) {
        let (lock, cvar) = &self.wake;
        if let Ok(mut woken) = lock.lock() {
            *woken = true;
            cvar.notify_all();
        }
    }

    fn sleep(&self, secs: u64) {
        let (lock, cvar) = &self.wake;
        let Ok(guard) = lock.lock() else {
            std::thread::sleep(Duration::from_secs(secs));
            return;
        };
        let (mut woken, _) = cvar
            .wait_timeout_while(guard, Duration::from_secs(secs), |w| !*w)
            .unwrap_or_else(|e| e.into_inner());
        *woken = false;
    }

    fn store(&self, app: &AppHandle, mut report: CiReport) -> CiReport {
        report.fix = self.fix_view(&report.path);
        report.shaky = self.with_wobbles(app, |w| w.shaky(&report.path));
        if let Ok(mut reports) = self.reports.lock() {
            reports.insert(report.path.clone(), report.clone());
        }
        let _ = app.emit("ci-watch", &report);
        super::inbox::poke(app);
        report
    }

    /// Der letzte bekannte Stand eines Projekts.
    pub fn report(&self, project: &Path) -> Option<CiReport> {
        let path = project.to_string_lossy();
        let mut report = self.reports.lock().ok()?.get(path.as_ref()).cloned()?;
        report.fix = self.fix_view(&path);
        Some(report)
    }

    /// Rote CI, die auf den Menschen wartet. Solange repariert wird oder ein
    /// Agent im Projekt arbeitet, ist es noch nicht so weit.
    pub fn waiting(&self, app: &AppHandle) -> Vec<Item> {
        let reports: Vec<CiReport> = self
            .reports
            .lock()
            .map(|r| r.values().cloned().collect())
            .unwrap_or_default();
        let agents = app.state::<Arc<Agents>>();
        reports
            .into_iter()
            .filter(|r| {
                r.status
                    .as_ref()
                    .is_some_and(|s| s.state == CiState::Failure)
                    && !r.undecided
                    && !self.fixing(&r.path)
                    && !agents.busy_in(Path::new(&r.path))
            })
            .filter_map(|r| {
                let outcome = self.fix_view(&r.path).and_then(|fix| fix.outcome);
                let names: Vec<&str> = r.failures.iter().map(|f| f.name.as_str()).collect();
                Some(sources::red_ci(
                    Path::new(&r.path),
                    r.branch.as_deref(),
                    r.sha.as_deref()?,
                    &names,
                    outcome.map(|o| o.summary).or(r.hold).as_deref(),
                    r.checked_at,
                ))
            })
            .collect()
    }
}

/// Startet den Hintergrund-Thread. Er prüft alle Projekte der Liste.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::Builder::new()
        .name("ci-waechter".into())
        .spawn(move || {
            // Erst die Oberfläche hochkommen lassen.
            std::thread::sleep(Duration::from_secs(5));
            loop {
                let watch = app.state::<Arc<CiWatch>>().inner().clone();
                let settings = watch.settings(&app);
                let mut busy = false;
                for path in project_paths(&app) {
                    let report = check(&app, &watch, &path, None);
                    busy |= report
                        .status
                        .as_ref()
                        .is_some_and(|s| s.state == CiState::Pending)
                        || report.undecided
                        || watch.fixing(&path);
                }
                let wait = if busy {
                    PENDING_INTERVAL
                } else {
                    settings.interval_secs.max(MIN_INTERVAL)
                };
                watch.sleep(wait);
            }
        })
        .ok();
}

fn project_paths(app: &AppHandle) -> Vec<String> {
    let Ok(file) = config_file(app, "projects.json") else {
        return Vec::new();
    };
    ProjectRegistry::new(&file)
        .view()
        .map(|p| {
            p.projects
                .into_iter()
                .filter(|p| !p.missing)
                .map(|p| p.path.to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Hauptbranch laut `origin/HEAD`, falls Git ihn kennt.
fn default_branch(root: &Path) -> Option<String> {
    let out = SystemDirRunner
        .run_in(
            root,
            "git",
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        )
        .ok()?;
    let name = out.stdout.trim();
    (out.success && !name.is_empty())
        .then(|| name.strip_prefix("origin/").unwrap_or(name).to_string())
}

/// Ein Durchgang für ein Projekt. Startet bei roter CI eine Reparatur, wenn
/// die Einstellungen und die Lage es erlauben. `manual` ist gesetzt, wenn der
/// Mensch die Reparatur angestoßen hat.
fn check(app: &AppHandle, watch: &CiWatch, path: &str, manual: Option<BudgetRule>) -> CiReport {
    let manual_fix = manual.is_some();
    let rule = manual.unwrap_or(BudgetRule::Strict);
    let mut report = CiReport::empty(path);
    let root = PathBuf::from(path);
    let head = Repo::open(&root).ok().and_then(|repo| {
        let info = repo.info().ok()?;
        let sha = repo.log(1).ok()?.pop()?.id;
        let clean = repo.status().map(|s| s.is_empty()).unwrap_or(false);
        Some((info.head_branch, sha, clean))
    });
    let Some((branch, sha, clean)) = head else {
        report.problem = Some("Kein Git-Repository mit Commits.".into());
        return watch.store(app, report);
    };
    report.branch = branch.clone();
    report.sha = Some(sha.clone());

    let accounts = match accounts_file(app) {
        Ok(file) => file,
        Err(err) => {
            report.problem = Some(err);
            return watch.store(app, report);
        }
    };
    let (account, token, repo_path) = match remote_account(&accounts, path) {
        Ok(found) => found,
        Err(reason) => {
            report.problem = Some(reason);
            return watch.store(app, report);
        }
    };
    let http = PoliteClient::default();
    let forge = match client_for(&account, &token, &http) {
        Ok(forge) => forge,
        Err(err) => {
            report.problem = Some(err.to_string());
            return watch.store(app, report);
        }
    };
    match forge.ci_checks(&repo_path, &sha) {
        Ok(checks) => {
            report.status = Some(CiStatus::from_checks(&checks));
            report.checks = checks;
        }
        Err(ForgeError::Unsupported(_)) => match forge.ci_status(&repo_path, &sha) {
            Ok(status) => report.status = Some(status),
            Err(err) => report.problem = Some(err.to_string()),
        },
        // Ein noch nicht übertragener Commit ist beim Dienst unbekannt.
        Err(ForgeError::NotFound) => {}
        Err(err) => report.problem = Some(err.to_string()),
    }

    let state = report.status.as_ref().map(|s| s.state);
    if let Some(branch) = &branch
        && state == Some(CiState::Success)
    {
        watch.with_ledger(app, |l| l.reset(path, branch));
    }
    match state {
        Some(CiState::Success) => watch.with_wobbles(app, |w| w.green(path, &sha, now())),
        Some(CiState::Pending) => watch.with_wobbles(app, |w| w.running(path, &sha)),
        _ => {}
    }
    if state != Some(CiState::Failure) {
        return watch.store(app, report);
    }

    // Protokolle nur einmal je Ergebnis laden.
    let known = watch.reports.lock().ok().and_then(|r| {
        r.get(path)
            .filter(|old| old.sha.as_deref() == Some(sha.as_str()) && !old.failures.is_empty())
            .filter(|old| red(&old.checks).eq(red(&report.checks)))
            .map(|old| old.failures.clone())
    });
    report.failures =
        known.unwrap_or_else(|| failures_with_logs(forge.as_ref(), &repo_path, &report.checks));
    if report.failures.is_empty() {
        // Dienst ohne Einzelprüfungen: nur der Gesamtstatus ist bekannt.
        report.failures.push(FailedCheck {
            name: "CI".into(),
            url: report.status.as_ref().and_then(|s| s.url.clone()),
            ..Default::default()
        });
    }

    if watch.fixing(path) {
        return watch.store(app, report);
    }
    let settings = watch.settings(app);
    let agents = app.state::<Arc<Agents>>().inner().clone();
    let agent_busy = agents.busy_in(&root);
    let default = default_branch(&root);
    // Von Hand angestoßen oder schon versucht: kein Neustart mehr davor.
    let automatic = settings.auto_fix
        && !manual_fix
        && branch
            .as_ref()
            .is_some_and(|b| !watch.with_ledger(app, |ledger| ledger.tried(path, b, &sha)));
    let Some(again) = second_look(
        app,
        watch,
        forge.as_ref(),
        &repo_path,
        &root,
        &mut report,
        automatic,
    ) else {
        return watch.store(app, report);
    };
    let verdict = watch.with_ledger(app, |ledger| {
        ledger.decide(&FixContext {
            project: path,
            branch: branch.as_deref(),
            sha: &sha,
            default_branch: default.as_deref(),
            clean,
            agent_busy,
            manual: manual_fix,
        })
    });
    match verdict {
        Verdict::Hold { reason } => report.hold = Some(reason),
        Verdict::Fix { target } if settings.auto_fix || manual_fix => {
            // Vor dem Eintrag, damit der Versuch später nicht als verbraucht gilt.
            if rule == BudgetRule::Strict
                && let Err(reason) = super::history::within_budget(app, &root)
            {
                super::inbox::held(app, &root);
                report.hold = Some(reason);
                return watch.store(app, report);
            }
            if let Err(blocked) = devwerft_core::trust::check(&root) {
                super::inbox::held(app, &root);
                report.hold = Some(blocked.to_string());
                return watch.store(app, report);
            }
            if !manual_fix && let Err(reason) = super::logins::permit(app, settings.harness, &root)
            {
                report.hold = Some(reason);
                return watch.store(app, report);
            }
            let failures = report.failures.clone();
            let branch = branch.unwrap_or_default();
            let claim = match claim_fix(&agents, watch, &root, &failures) {
                Ok(claim) => claim,
                Err(reason) => {
                    report.hold = Some(reason);
                    return watch.store(app, report);
                }
            };
            watch.with_ledger(app, |l| l.record(path, &branch, &sha));
            let order = Order {
                prompt: if again {
                    brief_again(&failures)
                } else {
                    brief(&failures)
                },
                title: commit_title(&failures),
            };
            start_fix(
                app,
                watch,
                path,
                target,
                Job::Ci { failures, order },
                settings.harness,
                manual,
                claim,
            );
        }
        Verdict::Fix { .. } => {
            report.hold = Some("Automatisch reparieren ist ausgeschaltet.".into());
        }
    }
    watch.store(app, report)
}

/// Die roten Prüfungen mit der Kennung ihres Ergebnisses.
fn red(checks: &[CiCheck]) -> impl Iterator<Item = &CiCheck> {
    checks.iter().filter(|c| c.state == CiState::Failure)
}

/// Startet rote Prüfungen einmal neu, bevor ein Agent beginnt (ADR-0123).
/// `None`: Das Ergebnis steht noch aus. Sonst, ob es nach einem Neustart wieder
/// rot war.
fn second_look(
    app: &AppHandle,
    watch: &CiWatch,
    forge: &dyn Forge,
    repo: &str,
    root: &Path,
    report: &mut CiReport,
    automatic: bool,
) -> Option<bool> {
    let sha = report.sha.clone()?;
    let path = report.path.clone();
    if !automatic {
        // Trotzdem merken: Auch ein Neustart von Hand zeigt, was wackelt.
        watch.with_wobbles(app, |w| {
            w.red(&path, &sha, &report.checks, &report.failures, now())
        });
        return Some(false);
    }
    let branch = report.branch.as_deref().unwrap_or_default();
    let outdated = Repo::open(root)
        .and_then(|repo| repo.branches())
        .is_ok_and(|all| all.iter().any(|b| b.is_head && b.behind > 0));
    let may_restart = safe_to_restart(
        forge.can_rerun_ci().then(|| forge.rerun_scope()),
        &report.checks,
        is_default(branch, default_branch(root).as_deref()),
        outdated,
    );
    let next = watch.with_wobbles(app, |w| {
        w.next(
            &path,
            &sha,
            &report.checks,
            &report.failures,
            may_restart,
            now(),
        )
    });
    let wait = match next {
        Next::Repair => {
            return Some(watch.with_wobbles(app, |w| w.failed_twice(&path, &sha)));
        }
        Next::Wait(reason) => reason.to_string(),
        Next::Restart => {
            match forge.rerun_ci(repo, &sha) {
                Ok(count) if count > 0 => {
                    "DEVwerft startet die roten Prüfungen einmal neu, bevor ein Agent etwas ändert."
                        .to_string()
                }
                // Hier gibt es nichts neu zu starten.
                Ok(_) | Err(ForgeError::Unsupported(_)) => {
                    watch.with_wobbles(app, |w| w.refused(&path, &sha));
                    return Some(false);
                }
                // Vielleicht läuft trotzdem schon etwas. Der nächste Blick zeigt es.
                Err(err) => {
                    watch.with_wobbles(app, |w| w.refused(&path, &sha));
                    format!("Die CI ließ sich nicht neu starten: {err}")
                }
            }
        }
    };
    report.undecided = true;
    report.hold = Some(wait);
    None
}

/// Was der Agent tun soll.
enum Job {
    Ci {
        failures: Vec<FailedCheck>,
        order: Order,
    },
    /// Einen wackeligen Test zuverlässig machen.
    Steady(Shaky),
}

/// Belegt das Projekt für eine Reparatur und nennt ihre Nummer.
fn claim_fix(
    agents: &Arc<Agents>,
    watch: &CiWatch,
    root: &Path,
    failures: &[FailedCheck],
) -> Result<(u64, Claim), String> {
    let names: Vec<&str> = failures.iter().map(|f| f.name.as_str()).collect();
    claim_as(
        agents,
        watch,
        root,
        format!("CI reparieren: {}", names.join(", ")),
    )
}

fn claim_as(
    agents: &Arc<Agents>,
    watch: &CiWatch,
    root: &Path,
    task: String,
) -> Result<(u64, Claim), String> {
    let id = watch.next.fetch_add(1, Ordering::Relaxed);
    agents
        .claim(format!("ci-fix-{id}"), "ci-fix", root, &task, Use::Alone)
        .map(|claim| (id, claim))
}

#[allow(clippy::too_many_arguments)]
fn start_fix(
    app: &AppHandle,
    watch: &CiWatch,
    path: &str,
    target: FixTarget,
    job: Job,
    harness: HarnessKind,
    manual: Option<BudgetRule>,
    (id, claim): (u64, Claim),
) {
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut fixes) = watch.fixes.lock() {
        fixes.insert(
            path.to_string(),
            FixRun {
                view: FixView {
                    id,
                    running: true,
                    manual: manual.is_some(),
                    target: target.clone(),
                    started: now(),
                    events: Vec::new(),
                    outcome: None,
                },
                cancel: Arc::clone(&cancel),
            },
        );
    }
    let app = app.clone();
    let path = path.to_string();
    std::thread::spawn(move || {
        let watch = app.state::<Arc<CiWatch>>().inner().clone();
        let mut claim = Some(claim);
        let mut emit = |event: RepairEvent| {
            if matches!(event, RepairEvent::Finished(_)) {
                claim = None;
            }
            if let Ok(mut fixes) = watch.fixes.lock()
                && let Some(run) = fixes.get_mut(&path)
            {
                run.view.events.push(event.clone());
                if let RepairEvent::Finished(outcome) = &event {
                    run.view.running = false;
                    run.view.outcome = Some(outcome.clone());
                }
            }
            let _ = app.emit(
                "ci-fix",
                FixEvent {
                    path: &path,
                    id,
                    event: &event,
                },
            );
        };
        let watched = if manual.is_some() {
            Watch::Present
        } else {
            Watch::Alone
        };
        let meter = super::history::meter(
            &app,
            Path::new(&path),
            harness,
            "ci-fix",
            manual.unwrap_or(BudgetRule::Strict),
        );
        repair(
            &app, &path, &target, &job, harness, watched, meter, &cancel, &mut emit,
        );
        if let Job::Steady(shaky) = &job
            && watch
                .fix_view(&path)
                .is_some_and(|fix| fix.id == id && fix.outcome.is_some_and(|o| o.success))
        {
            watch.with_wobbles(&app, |w| w.forget(&path, &shaky.name));
        }
        // Gleich neu nachsehen: Die CI läuft jetzt für den neuen Commit.
        watch.wake_up();
    });
}

#[allow(clippy::too_many_arguments)]
fn repair(
    app: &AppHandle,
    path: &str,
    target: &FixTarget,
    job: &Job,
    harness: HarnessKind,
    watch: Watch,
    meter: Meter,
    cancel: &Arc<AtomicBool>,
    emit: &mut dyn FnMut(RepairEvent),
) {
    let fail = |emit: &mut dyn FnMut(RepairEvent), summary: String| {
        emit(RepairEvent::Finished(RepairOutcome {
            success: false,
            summary,
            branch: None,
            commit: None,
            pr_url: None,
        }));
    };
    let root = PathBuf::from(path);
    if let Err(reason) = ensure_ready(harness, &root, false, || {}) {
        return fail(emit, reason);
    }
    let env = match super::models::session_env(app, harness, &root, watch) {
        Ok(env) => env,
        Err(err) => return fail(emit, err),
    };
    let accounts = match accounts_file(app) {
        Ok(file) => file,
        Err(err) => return fail(emit, err),
    };
    let mut workspace = match GitWorkspace::open(&root) {
        Ok(ws) => ws.stoppable(cancel),
        Err(err) => return fail(emit, err.to_string()),
    };
    let root = workspace.root().to_path_buf();
    // Unbeaufsichtigt muss der Agent Tests laufen lassen dürfen.
    let autonomy = if harness.supports(Autonomy::Autonomous) {
        Autonomy::Autonomous
    } else {
        Autonomy::Careful
    };
    let mut agent =
        HarnessAgent::new(harness, autonomy, root.clone(), Arc::clone(cancel), meter).with_env(env);
    let http = UreqClient::default();
    let checker = SystemChecker::new(&root, super::checks::runner(app, cancel)).guarded(
        PackageGate::new(&root, &http, super::packages::cooldown(app)),
    );
    let keyring = Keyring;
    let mut delivery = ForgeDelivery {
        cancel: Arc::clone(cancel),
        root: root.clone(),
        accounts: AccountStore::new(&accounts, &keyring),
        http: &http,
    };
    let repair = Repair {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: Some(&mut delivery),
        cancel,
        rounds: 2,
    };
    let outcome = match job {
        Job::Ci { failures, order } => repair.run_order(target, failures, order, emit),
        Job::Steady(shaky) => repair.run_steady(target, shaky, emit),
    };
    // Der Reparatur-Branch liegt jetzt beim Dienst. Das Projekt kehrt auf den
    // Branch zurück, auf dem der Mensch gearbeitet hat.
    if let (FixTarget::NewBranch { base, .. }, true) = (target, outcome.success) {
        let _ = Repo::open(&root).and_then(|repo| repo.switch_branch(base));
    }
}

/// Alle bekannten Stände und die Einstellungen.
#[derive(Debug, Serialize)]
pub struct WatchOverview {
    pub settings: WatchSettings,
    pub reports: Vec<CiReport>,
}

#[tauri::command]
pub fn ci_watch_overview(
    app: AppHandle,
    watch: State<'_, Arc<CiWatch>>,
) -> Result<WatchOverview, String> {
    let mut reports: Vec<CiReport> = watch
        .reports
        .lock()
        .map_err(|e| e.to_string())?
        .values()
        .cloned()
        .map(|mut r| {
            r.fix = watch.fix_view(&r.path);
            r
        })
        .collect();
    reports.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(WatchOverview {
        settings: watch.settings(&app),
        reports,
    })
}

#[tauri::command]
pub fn ci_watch_settings_save(
    app: AppHandle,
    settings: WatchSettings,
    watch: State<'_, Arc<CiWatch>>,
) -> Result<WatchSettings, String> {
    let mut settings = settings;
    settings.interval_secs = settings.interval_secs.max(MIN_INTERVAL);
    let file = config_file(&app, "ci-waechter.json")?;
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    devwerft_core::storage::write_atomic(&file, text.as_bytes()).map_err(|e| e.to_string())?;
    *watch.settings.lock().map_err(|e| e.to_string())? = Some(settings.clone());
    watch.wake_up();
    Ok(settings)
}

/// Sofort nachsehen (z. B. beim Öffnen der Startseite).
#[tauri::command]
pub async fn ci_watch_check(app: AppHandle, path: String) -> Result<CiReport, String> {
    blocking(move || {
        let watch = app.state::<Arc<CiWatch>>().inner().clone();
        Ok::<_, String>(check(&app, &watch, &path, None))
    })
    .await
}

/// Reparatur von Hand anstoßen: Die Grenze der Versuche gilt dann nicht, die
/// Schutzregeln (ungespeicherte Änderungen, anderer Agent) schon.
#[tauri::command]
pub async fn ci_fix_start(
    app: AppHandle,
    path: String,
    over_budget: Option<bool>,
) -> Result<CiReport, String> {
    blocking(move || {
        let rule = super::history::rule(over_budget);
        let watch = app.state::<Arc<CiWatch>>().inner().clone();
        if watch.fixing(&path) {
            return Err("Die Reparatur läuft schon.".to_string());
        }
        let report = check(&app, &watch, &path, Some(rule));
        match report.status.as_ref().map(|s| s.state) {
            Some(CiState::Failure) => match (&report.fix, &report.hold) {
                (Some(fix), _) if fix.running => Ok(report),
                (_, Some(reason)) => Err(reason.clone()),
                _ => Ok(report),
            },
            _ => Err("Die CI ist nicht rot, es gibt nichts zu reparieren.".to_string()),
        }
    })
    .await
}

/// Lässt einen wackeligen Test reparieren, wenn der Mensch es möchte.
#[tauri::command]
pub async fn ci_steady_start(
    app: AppHandle,
    path: String,
    name: String,
    over_budget: Option<bool>,
) -> Result<CiReport, String> {
    blocking(move || {
        let rule = super::history::rule(over_budget);
        let watch = app.state::<Arc<CiWatch>>().inner().clone();
        if watch.fixing(&path) {
            return Err("Die Reparatur läuft schon.".to_string());
        }
        let shaky = watch
            .with_wobbles(&app, |w| w.shaky(&path))
            .into_iter()
            .find(|s| s.name == name)
            .ok_or("Dieser Test gilt nicht mehr als wackelig.")?;
        let root = PathBuf::from(&path);
        let repo = Repo::open(&root).map_err(|e| e.to_string())?;
        let info = repo.info().map_err(|e| e.to_string())?;
        let head = repo.log(1).map_err(|e| e.to_string())?.pop();
        let sha = head.ok_or("Kein Git-Repository mit Commits.")?.id;
        let clean = repo.status().map(|s| s.is_empty()).unwrap_or(false);
        let agents = app.state::<Arc<Agents>>().inner().clone();
        let default = default_branch(&root);
        let verdict = watch.with_ledger(&app, |ledger| {
            ledger.decide(&FixContext {
                project: &path,
                branch: info.head_branch.as_deref(),
                sha: &sha,
                default_branch: default.as_deref(),
                clean,
                agent_busy: agents.busy_in(&root),
                manual: true,
            })
        });
        let target = match verdict {
            Verdict::Fix { target } => target,
            Verdict::Hold { reason } => return Err(reason),
        };
        if rule == BudgetRule::Strict {
            super::history::within_budget(&app, &root)?;
        }
        devwerft_core::trust::check(&root).map_err(|e| e.to_string())?;
        let claim = claim_as(
            &agents,
            &watch,
            &root,
            format!("Wackeligen Test reparieren: {name}"),
        )?;
        let harness = watch.settings(&app).harness;
        start_fix(
            &app,
            &watch,
            &path,
            target,
            Job::Steady(shaky),
            harness,
            Some(rule),
            claim,
        );
        let report = watch
            .report(&root)
            .unwrap_or_else(|| CiReport::empty(&path));
        Ok(watch.store(&app, report))
    })
    .await
}

/// Einen wackeligen Test nicht mehr zeigen. Fällt er wieder auf, zählt DEVwerft
/// von vorn.
#[tauri::command]
pub fn ci_steady_dismiss(
    app: AppHandle,
    path: String,
    name: String,
    watch: State<'_, Arc<CiWatch>>,
) -> Result<(), String> {
    watch.with_wobbles(&app, |w| w.forget(&path, &name));
    if let Some(report) = watch.report(Path::new(&path)) {
        watch.store(&app, report);
    }
    Ok(())
}

#[tauri::command]
pub fn ci_fix_stop(path: String, watch: State<'_, Arc<CiWatch>>) -> Result<(), String> {
    if let Some(run) = watch.fixes.lock().map_err(|e| e.to_string())?.get(&path) {
        run.cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// Reparatur-Ergebnis ausblenden.
#[tauri::command]
pub fn ci_fix_dismiss(path: String, watch: State<'_, Arc<CiWatch>>) -> Result<(), String> {
    let mut fixes = watch.fixes.lock().map_err(|e| e.to_string())?;
    if fixes.get(&path).is_some_and(|r| !r.view.running) {
        fixes.remove(&path);
    }
    Ok(())
}

impl Agents {
    /// Arbeitet gerade ein Agent in diesem Projekt?
    pub fn busy_in(&self, root: &Path) -> bool {
        self.list().iter().any(|a| belongs_to(root, &a.workdir))
    }
}
