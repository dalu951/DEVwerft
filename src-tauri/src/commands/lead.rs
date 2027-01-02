//! Projektleitung (ADR-0110): Gespräch führen, Threads starten, anhalten und
//! übernehmen lassen. Wer wann was darf, entscheidet `devwerft_core::lead`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use devwerft_core::automation::Cause;
use devwerft_core::automation::work::Desk;
use devwerft_core::care::PackageGate;
use devwerft_core::copies::{Copies, SetupRun};
use devwerft_core::diagnostics;
use devwerft_core::flow::{FlowError, HarnessAgent, SystemChecker};
use devwerft_core::forge::UreqClient;
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{BudgetRule, restart_at};
use devwerft_core::inbox::sources;
use devwerft_core::lead::{
    Area, Board, Call, Crew, Ending, LeadStore, Office, Paced, Place, Settings, Slots, Stage,
    State, Taken, Thread, Turn, carry_out, discard, sweep, think,
};
use devwerft_core::logins::Watch;
use devwerft_core::project::Use;
use devwerft_core::sandbox;
use devwerft_core::trust;
use devwerft_link::PinsBrief;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::history::{meter, now, rule, within_budget};
use super::parallel::{Setups, copies, starting_point};
use super::projects::Agents;
use super::sessions::{already_ready, ensure_ready};

/// Am Brett eines Projekts hat sich etwas geändert.
const CHANGED: &str = "lead-changed";
/// Was ein Agent gerade tut. Kommt oft und steht deshalb für sich.
const ACTIVITY: &str = "lead-activity";
/// Mehr Prüfungen und Einrichtungen laufen nie zugleich.
const CHECKS: usize = 2;
/// So lange wartet fertige Arbeit darauf, dass der Projektordner frei wird.
const PATIENCE: Duration = Duration::from_secs(10 * 60);
const TICK: Duration = Duration::from_millis(300);
/// Unter dieser Nummer steht die Leitung selbst, Threads beginnen bei 1.
const LEAD: u64 = 0;

type Key = (PathBuf, u64);
/// Rote Prüfungen je Projekt und Commit. `None`, solange einer nachsieht.
type Red = HashMap<(PathBuf, String), Option<Vec<String>>>;

struct Worker {
    cancel: Arc<AtomicBool>,
    stage: Option<Stage>,
    tool: String,
    detail: String,
}

/// Alles, was gerade läuft.
pub struct Leads {
    workers: Mutex<HashMap<Key, Worker>>,
    slots: Slots,
    red: Mutex<Red>,
    /// Projekte, in die gerade ein Thread übernimmt.
    taking_over: Mutex<HashSet<PathBuf>>,
    /// Einrichten im Projektordner geht nur nacheinander.
    door: Mutex<()>,
}

impl Default for Leads {
    fn default() -> Self {
        Self {
            workers: Mutex::default(),
            slots: Slots::new(CHECKS),
            red: Mutex::default(),
            taking_over: Mutex::default(),
            door: Mutex::default(),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Wartet, bis `ready` etwas liefert.
fn wait<T>(cancel: &AtomicBool, mut ready: impl FnMut() -> Option<T>) -> Result<T, FlowError> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(FlowError::Cancelled);
        }
        if let Some(found) = ready() {
            return Ok(found);
        }
        std::thread::sleep(TICK);
    }
}

impl Leads {
    fn hire(&self, key: Key) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&self.workers).insert(
            key,
            Worker {
                cancel: Arc::clone(&cancel),
                stage: None,
                tool: String::new(),
                detail: String::new(),
            },
        );
        cancel
    }

    fn stop(&self, project: &Path, id: Option<u64>) {
        for ((of, worker), at_work) in lock(&self.workers).iter() {
            if of == project && id.is_none_or(|id| id == *worker) {
                at_work.cancel.store(true, Ordering::Release);
            }
        }
    }

    fn red_before(
        &self,
        key: (PathBuf, String),
        cancel: &AtomicBool,
        look: &mut dyn FnMut() -> Result<Vec<String>, FlowError>,
    ) -> Result<Vec<String>, FlowError> {
        // Der Erste sieht nach, die anderen warten auf ihn.
        let known = wait(cancel, || {
            let mut red = lock(&self.red);
            match red.get(&key) {
                Some(None) => None,
                Some(Some(known)) => Some(Some(known.clone())),
                None => {
                    red.insert(key.clone(), None);
                    Some(None)
                }
            }
        })?;
        if let Some(known) = known {
            return Ok(known);
        }
        let mut look_out = LookOut {
            leads: self,
            key: Some(key),
        };
        let found = look()?;
        if let Some(key) = look_out.key.take() {
            lock(&self.red).insert(key, Some(found.clone()));
        }
        Ok(found)
    }
}

/// Wer beim Nachsehen scheitert, lässt den Nächsten ran.
struct LookOut<'a> {
    leads: &'a Leads,
    key: Option<(PathBuf, String)>,
}

impl Drop for LookOut<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            lock(&self.leads.red).remove(&key);
        }
    }
}

/// Der Platz zum Übernehmen, frei mit dem Ende des Werts.
struct TakingOver<'a> {
    leads: &'a Leads,
    project: &'a Path,
}

impl<'a> TakingOver<'a> {
    fn wait(leads: &'a Leads, project: &'a Path, cancel: &AtomicBool) -> Result<Self, FlowError> {
        wait(cancel, || {
            // Erst danach entsteht der Wert: Sein Ende gäbe den Platz wieder frei.
            let mine = lock(&leads.taking_over).insert(project.to_path_buf());
            mine.then(|| Self { leads, project })
        })
    }
}

impl Drop for TakingOver<'_> {
    fn drop(&mut self) {
        lock(&self.leads.taking_over).remove(self.project);
    }
}

fn store(app: &AppHandle) -> Result<LeadStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| LeadStore::new(dir.join("projektleitung.json")))
        .map_err(|e| e.to_string())
}

/// Die Leitungen aller Projekte.
pub fn all(app: &AppHandle) -> Result<Vec<Board>, String> {
    store(app)?.all().map_err(|e| e.to_string())
}

fn change<T>(
    app: &AppHandle,
    project: &Path,
    work: impl FnOnce(&mut Board) -> T,
) -> Result<T, String> {
    let (out, moved) = store(app)?
        .change(project, |board| {
            let before = board.glance();
            let out = work(board);
            (out, board.glance() != before)
        })
        .map_err(|e| e.to_string())?;
    changed(app, project);
    if moved {
        // Ein verbundenes Handy soll es gleich erfahren (ADR-0144).
        super::inbox::poke(app);
    }
    Ok(out)
}

/// Wie [`change`], wenn niemand mehr da ist, der den Fehler sehen könnte.
fn note_down(app: &AppHandle, project: &Path, work: impl FnOnce(&mut Board)) {
    if let Err(err) = change(app, project, work) {
        diagnostics::fault("Stand der Projektleitung nicht gespeichert", err);
    }
}

fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
}

/// Beim Start der App: Was noch als laufend gilt, brach mit ihr ab. Von selbst
/// geht nichts davon weiter, nur was an einer Nutzungsgrenze ruht (ADR-0117).
pub fn recover(app: &AppHandle) {
    match store(app).and_then(|s| s.recover(now()).map_err(|e| e.to_string())) {
        Ok(broken) => {
            let mut told = HashSet::new();
            for (project, thread) in broken {
                if told.insert(project.clone()) {
                    report(app, &project, &thread.title, thread.reason.as_deref());
                }
            }
        }
        Err(err) => diagnostics::fault("Projektleitung nicht lesbar", err),
    }
}

/// Braucht die Projektleitung die App auch bei geschlossenem Fenster? Auch wer an
/// einer Nutzungsgrenze ruht, macht nur weiter, solange sie läuft.
pub fn cares(app: &AppHandle) -> bool {
    let rests = |board: &Board| board.threads.iter().any(Thread::rests);
    !lock(&app.state::<Leads>().workers).is_empty()
        || store(app)
            .and_then(|s| s.all().map_err(|e| e.to_string()))
            .is_ok_and(|boards| boards.iter().any(rests))
}

/// Wessen Nutzungsgrenze vorbei ist, der macht von selbst weiter (ADR-0117).
pub(super) fn wake(app: &AppHandle) {
    let boards = store(app).and_then(|s| s.all().map_err(|e| e.to_string()));
    match boards {
        Ok(boards) => boards.iter().for_each(|board| wake_board(app, board)),
        Err(err) => diagnostics::fault("Projektleitung nicht lesbar", err),
    }
}

fn wake_board(app: &AppHandle, board: &Board) {
    let project = &board.project;
    let due = board.due(now());
    give_up(
        app,
        project,
        &due.missed,
        "DEVwerft war zur vereinbarten Zeit aus.",
    );
    if due.ready.is_empty() {
        return;
    }
    // Vor dem Aufwachen: Ein Nein soll den einen Versuch nicht verbrauchen.
    let allowed = match board.settings.harness {
        Some(harness) => super::logins::permit(app, harness, project),
        None => Err(no_agent().to_string()),
    };
    if let Err(reason) = allowed {
        return give_up(app, project, &due.ready, &reason);
    }
    let woken = change(app, project, |board| board.wake(now()));
    // Niemand schaut zu, deshalb gilt das Budget streng.
    match woken.and_then(|_| advance(app, project, BudgetRule::Strict)) {
        Ok(_) => {}
        Err(err) => diagnostics::fault("Projektleitung kommt nicht weiter", err),
    }
}

/// Es geht doch nicht von selbst weiter. Jetzt ist wieder der Mensch dran.
fn give_up(app: &AppHandle, project: &Path, ids: &[u64], reason: &str) {
    if ids.is_empty() {
        return;
    }
    match change(app, project, |board| board.give_up(ids, reason)) {
        Ok(Some(title)) => report(app, project, &title, Some(reason)),
        Ok(None) => {}
        Err(err) => diagnostics::fault("Stand der Projektleitung nicht gespeichert", err),
    }
}

fn report(app: &AppHandle, project: &Path, reply: &str, failed: Option<&str>) {
    super::inbox::finished(app, sources::lead(project, reply, failed, now()));
}

/// Was dem Start neuer Threads im Weg steht.
fn obstacle(app: &AppHandle, project: &Path, rule: BudgetRule) -> Option<String> {
    let reason = trust::check(project)
        .map_err(|e| e.to_string())
        .and_then(|()| match rule {
            BudgetRule::Strict => within_budget(app, project),
            _ => Ok(()),
        })
        .err()?;
    super::inbox::held(app, project);
    Some(reason)
}

/// Was nach [`advance`] noch läuft.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pace {
    Busy,
    /// Nichts, aber alles Offene macht nach einer Nutzungsgrenze von selbst weiter.
    Resting,
    Quiet,
}

/// Startet alles, was jetzt starten darf. Nach jeder Änderung am Brett.
fn advance(app: &AppHandle, project: &Path, rule: BudgetRule) -> Result<Pace, String> {
    let waiting = !store(app)?
        .board(project)
        .map_err(|e| e.to_string())?
        .startable()
        .is_empty();
    let obstacle = waiting.then(|| obstacle(app, project, rule)).flatten();
    let leads = app.state::<Leads>();
    let (begun, turn, pace) = change(app, project, |board| {
        if let Some(reason) = &obstacle
            && board.hold_back(Some(reason), None)
        {
            board.warn(reason, now());
        }
        let harness = board.settings.harness;
        let begun: Vec<_> = harness.map(|_| board.start(now())).unwrap_or_default();
        board.follow_up();
        let turn = harness.and_then(|_| board.take_turn());
        // Noch unter der Sperre, damit „Anhalten“ keinen verpasst.
        let hire = |id| leads.hire((project.to_path_buf(), id));
        let begun: Vec<_> = begun.into_iter().map(|t| (hire(t.id), t)).collect();
        let turn = turn.map(|call| (hire(LEAD), call, board.clone()));
        let pace = match (board.quiet(), board.resting()) {
            (false, _) => Pace::Busy,
            (true, true) => Pace::Resting,
            (true, false) => Pace::Quiet,
        };
        (begun, turn, pace)
    })?;
    for (cancel, thread) in begun {
        let shift = Shift {
            app: app.clone(),
            project: project.to_path_buf(),
            ending: Ending::default(),
            hold_back: false,
            again: None,
            cost_usd: None,
            thread,
            rule,
        };
        std::thread::spawn(move || shift.work(&cancel));
    }
    if let Some((cancel, call, board)) = turn {
        let talk = Talk {
            app: app.clone(),
            project: project.to_path_buf(),
            outcome: None,
            call,
            rule,
            halt_gen: board.halt_gen(),
            cancel: Arc::clone(&cancel),
        };
        std::thread::spawn(move || talk.work(&board, &cancel));
    }
    Ok(pace)
}

/// Wie [`advance`], am Ende eines Laufs. Steht danach alles (`settled`), erfährt
/// es der Mensch.
fn carry_on(
    app: &AppHandle,
    project: &Path,
    rule: BudgetRule,
    subject: &str,
    failed: Option<&str>,
    settled: &[Pace],
) {
    match advance(app, project, rule) {
        Ok(pace) if settled.contains(&pace) => report(app, project, subject, failed),
        Ok(_) => {}
        Err(err) => diagnostics::fault("Projektleitung kommt nicht weiter", err),
    }
}

fn agent_key(project: &Path, id: u64) -> String {
    format!("lead-{id}-{}", project.display())
}

/// Gemeinsam für Leitung und Threads: Budget, Anmeldung, Umgebung, Eintrag in
/// der Liste der laufenden Agenten.
struct Post<'a> {
    app: &'a AppHandle,
    project: &'a Path,
    id: u64,
    title: &'a str,
    harness: HarnessKind,
    /// Hat ihn die Leitung von sich aus gestartet?
    alone: bool,
    rule: BudgetRule,
}

impl Post<'_> {
    fn prepare(&self) -> Result<(), FlowError> {
        let (app, project) = (self.app, self.project);
        trust::check(project).map_err(|e| FlowError::Untrusted(e.to_string()))?;
        if self.alone {
            super::logins::permit(app, self.harness, project)
                .and_then(|()| already_ready(self.harness, project))
        } else {
            let leads = app.state::<Leads>();
            let _door = lock(&leads.door);
            ensure_ready(self.harness, project, false, || {})
        }
        .map_err(FlowError::Agent)
    }

    fn agent(
        &self,
        workdir: &Path,
        autonomy: Autonomy,
        port: Option<u16>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<HarnessAgent, FlowError> {
        let meter = meter(self.app, self.project, self.harness, "lead", self.rule);
        meter
            .allow()
            .map_err(|stop| FlowError::Budget(stop.to_string()))?;
        let watch = if self.alone {
            Watch::Alone
        } else {
            Watch::Present
        };
        let mut env = super::models::session_env(self.app, self.harness, workdir, watch)
            .map_err(FlowError::Agent)?;
        if let Some(port) = port {
            env.put("PORT", &port.to_string());
        }
        let dir = workdir.to_path_buf();
        let agents = self.app.state::<Arc<Agents>>();
        agents.started(
            agent_key(self.project, self.id),
            "lead",
            dir.clone(),
            self.title,
        );
        Ok(HarnessAgent::new(self.harness, autonomy, dir, Arc::clone(cancel), meter).with_env(env))
    }
}

/// Ein Zug der Leitung. Endet auf jeden Fall mit einer Antwort auf dem Brett.
struct Talk {
    app: AppHandle,
    project: PathBuf,
    call: Call,
    rule: BudgetRule,
    halt_gen: u64,
    cancel: Arc<AtomicBool>,
    outcome: Option<Result<devwerft_core::lead::Plan, FlowError>>,
}

impl Talk {
    fn work(mut self, board: &Board, cancel: &Arc<AtomicBool>) {
        self.outcome = Some(self.think(board, cancel));
    }

    fn think(
        &self,
        board: &Board,
        cancel: &Arc<AtomicBool>,
    ) -> Result<devwerft_core::lead::Plan, FlowError> {
        let harness = board.settings.harness.ok_or_else(no_agent)?;
        let said = board.talk.iter().rev();
        let title = said
            .filter(|m| m.from == devwerft_core::lead::Speaker::User)
            .map(|m| m.text.as_str())
            .next();
        let post = Post {
            app: &self.app,
            project: &self.project,
            id: LEAD,
            title: title.unwrap_or_default(),
            harness,
            alone: self.call == Call::Results,
            rule: self.rule,
        };
        post.prepare()?;
        let mut agent = post.agent(&self.project, Autonomy::ReadOnly, None, cancel)?;
        think(&mut agent, board, self.call, cancel, &mut |tool, detail| {
            activity(&self.app, &self.project, LEAD, tool, detail);
        })
    }
}

/// Übernimmt das Ergebnis eines Leitungszugs unter der Brett-Sperre. Liefert
/// die anzuhaltenden Thread-IDs und ob der Zug abgebrochen bzw. überholt war.
fn apply_talk(
    board: &mut Board,
    outcome: Result<devwerft_core::lead::Plan, FlowError>,
    call: Call,
    cancelled: bool,
    halt_gen: u64,
    at: i64,
) -> (Vec<u64>, bool) {
    if cancelled || board.halt_gen() != halt_gen {
        board.fail_turn("Die Projektleitung wurde angehalten.", at);
        return (Vec::new(), true);
    }
    match outcome {
        Ok(plan) => {
            let stop = board.follow(plan, call, at);
            stop.iter().for_each(|id| board.pause(*id));
            (stop, false)
        }
        Err(FlowError::Cancelled) => {
            board.fail_turn("Die Projektleitung wurde angehalten.", at);
            (Vec::new(), true)
        }
        Err(err) => {
            board.fail_turn(&err.to_string(), at);
            (Vec::new(), false)
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        let (app, project) = (&self.app, &self.project);
        app.state::<Arc<Agents>>()
            .finished(&agent_key(project, LEAD));
        lock(&app.state::<Leads>().workers).remove(&(project.clone(), LEAD));
        if sandbox::ending() {
            return;
        }
        let outcome = self.outcome.take().unwrap_or_else(broke_off);
        let (subject, failed) = match &outcome {
            Ok(plan) => (plan.reply.clone(), None),
            Err(err) => (String::new(), Some(err.to_string())),
        };
        let was_cancelled =
            self.cancel.load(Ordering::Acquire) || matches!(outcome, Err(FlowError::Cancelled));
        if let Err(FlowError::Budget(_) | FlowError::Untrusted(_)) = &outcome {
            super::inbox::held(app, project);
        }
        let call = self.call;
        let halt_gen = self.halt_gen;
        let (cancelled, stop) = match change(app, project, |board| {
            let cancelled = self.cancel.load(Ordering::Acquire);
            apply_talk(board, outcome, call, cancelled, halt_gen, now())
        }) {
            Ok((stop, cancelled)) => (cancelled, stop),
            Err(err) => {
                diagnostics::fault("Antwort der Projektleitung nicht gespeichert", err);
                (was_cancelled, Vec::new())
            }
        };
        if !stop.is_empty() {
            let leads = app.state::<Leads>();
            stop.iter().for_each(|id| leads.stop(project, Some(*id)));
        }
        if !cancelled {
            // Eine Antwort will er auch lesen, solange die Pins ruhen.
            let settled = [Pace::Quiet, Pace::Resting];
            let failed = failed.as_deref();
            carry_on(app, project, self.rule, &subject, failed, &settled);
        }
    }
}

fn no_agent() -> FlowError {
    FlowError::Agent("Wähle zuerst einen Agenten.".into())
}

fn broke_off<T>() -> Result<T, FlowError> {
    Err(FlowError::Agent("Die Arbeit brach unerwartet ab.".into()))
}

fn activity(app: &AppHandle, project: &Path, id: u64, tool: &str, detail: &str) {
    let leads = app.state::<Leads>();
    if let Some(worker) = lock(&leads.workers).get_mut(&(project.to_path_buf(), id)) {
        (worker.tool, worker.detail) = (tool.to_string(), detail.to_string());
    }
    let _ = app.emit(ACTIVITY, (project, id, tool, detail));
}

/// Ein Thread bei der Arbeit. Endet auf jeden Fall mit einem Ergebnis, auch wenn
/// etwas abstürzt.
struct Shift {
    app: AppHandle,
    project: PathBuf,
    thread: Thread,
    rule: BudgetRule,
    ending: Ending,
    /// Was diesen Thread aufhält, hält auch alle wartenden auf.
    hold_back: bool,
    /// Dann ist die Nutzungsgrenze vorbei, an der er endete.
    again: Option<i64>,
    cost_usd: Option<f64>,
}

impl Drop for Shift {
    fn drop(&mut self) {
        let (app, project, id) = (&self.app, &self.project, self.thread.id);
        app.state::<Arc<Agents>>().finished(&agent_key(project, id));
        lock(&app.state::<Leads>().workers).remove(&(project.clone(), id));
        // Der nächste Start meldet ihn als unterbrochen (ADR-0099).
        if sandbox::ending() {
            return;
        }
        let mut ending = std::mem::take(&mut self.ending);
        if ending.state.is_none() {
            ending.reason = broke_off::<()>().err().map(|e| e.to_string());
        }
        ending.again = self.again;
        let reason = ending.reason.clone();
        let paused = ending.state == Some(State::Paused) && reason.is_none();
        note_down(app, project, |board| {
            board.finish(id, ending, now());
            if let (Some(thread), Some(cost)) = (board.thread_mut(id), self.cost_usd) {
                *thread.cost_usd.get_or_insert(0.0) += cost;
            }
            if self.hold_back {
                board.hold_back(reason.as_deref(), self.again);
            }
        });
        if paused {
            // Wer selbst anhielt, weiß es.
            if let Err(err) = advance(app, project, BudgetRule::Strict) {
                diagnostics::fault("Projektleitung kommt nicht weiter", err);
            }
        } else {
            let title = &self.thread.title;
            let (rule, reason) = (BudgetRule::Strict, reason.as_deref());
            carry_on(app, project, rule, title, reason, &[Pace::Quiet]);
        }
    }
}

fn trouble(err: impl std::fmt::Display) -> FlowError {
    FlowError::Workspace(err.to_string())
}

impl Shift {
    fn work(mut self, cancel: &Arc<AtomicBool>) {
        let Err(err) = self.job(cancel) else {
            return;
        };
        let err = if cancel.load(Ordering::Relaxed) {
            FlowError::Cancelled
        } else {
            err
        };
        self.hold_back = matches!(
            err,
            FlowError::Limit { .. } | FlowError::Budget(_) | FlowError::Untrusted(_)
        );
        if matches!(err, FlowError::Budget(_) | FlowError::Untrusted(_)) {
            super::inbox::held(&self.app, &self.project);
        }
        if let FlowError::Limit { until, .. } = &err {
            self.again = self.after_limit(*until);
        }
        let cancelled = matches!(err, FlowError::Cancelled);
        if !cancelled && !self.hold_back && !matches!(err, FlowError::Agent(_)) {
            // Auch `git` und Prüfungen trifft es womöglich vor der App. Beim
            // Agenten wartet schon sein Aufseher.
            sandbox::outlast();
        }
        self.ending.reason = (!cancelled).then(|| err.to_string());
        self.ending.state = Some(if cancelled || self.hold_back {
            State::Paused
        } else {
            State::Stuck
        });
    }

    /// Wann es nach der Nutzungsgrenze von selbst weitergeht. `None`, wenn der
    /// Mensch das nicht will oder der Agent es mit seiner Anmeldung nicht darf.
    fn after_limit(&self, until: Option<i64>) -> Option<i64> {
        let (app, project) = (&self.app, &self.project);
        let settings = store(app).ok()?.board(project).ok()?.settings;
        let harness = settings.harness.filter(|_| settings.resume)?;
        match super::logins::barred(app, harness, project) {
            Ok(None) => restart_at(until, now()),
            // Lieber jetzt sagen, als später nicht weiterzumachen.
            Ok(Some(no)) => {
                note_down(app, project, |board| board.warn(&no.to_string(), now()));
                None
            }
            Err(err) => {
                diagnostics::fault("Anmeldung nicht geprüft", err);
                None
            }
        }
    }

    fn save(&self, work: impl FnOnce(&mut Thread)) -> Result<(), FlowError> {
        let id = self.thread.id;
        change(&self.app, &self.project, |board| {
            if let Some(thread) = board.thread_mut(id) {
                work(thread);
            }
        })
        .map_err(FlowError::Workspace)
    }

    /// Die Kopie von früher, sofern es sie noch gibt und der Agent darin schon
    /// arbeiten konnte.
    fn earlier<'a>(
        &mut self,
        copies: &'a Copies,
        repo: &'a Repo,
    ) -> Result<Option<Desk<'a>>, FlowError> {
        let Some(place) = self.thread.place.clone() else {
            return Ok(None);
        };
        if place.set_up && repo.worktree(&place.name).is_ok() {
            let (name, start) = (&place.name, &place.start);
            return Desk::reopen(copies, repo, name, start, &place.aside)
                .map(Some)
                .map_err(trouble);
        }
        discard(copies, repo, &self.thread).map_err(trouble)?;
        let id = self.thread.id;
        let fresh = change(&self.app, &self.project, |board| {
            board.uproot(id);
            board.thread(id).cloned()
        });
        if let Some(thread) = fresh.map_err(FlowError::Workspace)? {
            self.thread = thread;
        }
        Ok(None)
    }

    fn job(&mut self, cancel: &Arc<AtomicBool>) -> Result<(), FlowError> {
        let (app, project) = (self.app.clone(), self.project.clone());
        let leads = app.state::<Leads>();
        let settings = store(&app)
            .and_then(|s| s.board(&project).map_err(|e| e.to_string()))
            .map_err(FlowError::Workspace)?
            .settings;
        let harness = settings.harness.ok_or_else(no_agent)?;
        let title = self.thread.title.clone();
        let post = Post {
            app: &app,
            project: &project,
            id: self.thread.id,
            title: &title,
            harness,
            alone: self.thread.alone,
            rule: self.rule,
        };
        post.prepare()?;
        let desktop = Desktop {
            app: &app,
            project: &project,
            id: self.thread.id,
            cancel,
        };
        desktop.stage(Stage::SettingUp);
        let repo = Repo::open(&project).map_err(trouble)?;
        let copies = copies(&app).map_err(FlowError::Workspace)?;
        let mut desk = match self.earlier(&copies, &repo)? {
            Some(desk) => desk,
            None => self.settle_in(&copies, &repo, harness, cancel)?,
        };
        let name = desk.name().to_string();
        let base = repo.worktree(&name).map_err(trouble)?.base;
        // Solange der Thread arbeitet, bleibt die Kopie für alles andere gesperrt.
        let setups = app.state::<Setups>();
        let busy = setups
            .begin_with(&desk.path, Arc::clone(cancel))
            .ok_or_else(|| trouble("Diese Arbeitskopie wird gerade eingerichtet."))?;
        let autonomy = if self.thread.afar {
            Autonomy::Careful
        } else {
            settings.autonomy
        };
        let mut agent = post.agent(&desk.path, autonomy, desk.port(), cancel)?;
        let http = UreqClient::default();
        let gate = PackageGate::new(&desk.path, &http, super::packages::cooldown(&app));
        let checker = Paced {
            inner: SystemChecker::new(&desk.path, super::checks::runner(&app, cancel))
                .guarded(gate)
                .supplied(desk.supplier().map_err(trouble)?),
            slots: &leads.slots,
            cancel,
        };
        let crew = Crew {
            agent: &mut agent,
            checker: &checker,
            office: &desktop,
            copies: &copies,
            repo: &repo,
            cancel,
        };
        let (ending, error) = carry_out(&self.thread, &mut desk, crew, settings.merge);
        self.cost_usd = agent.spent().cost_usd;
        self.ending = ending;
        drop(busy);
        if let Some(err) = error {
            return Err(err);
        }
        if self.ending.state == Some(State::Done) {
            sweep(&copies, &repo, &name);
            if let (true, Some(_), Some(base)) = (settings.push, &self.ending.commit, base) {
                self.push(&leads, &repo, &base, cancel);
            }
        }
        Ok(())
    }

    /// Eine neue Kopie, eingerichtet und vermerkt.
    fn settle_in<'a>(
        &self,
        copies: &'a Copies,
        repo: &'a Repo,
        harness: HarnessKind,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Desk<'a>, FlowError> {
        let (app, title) = (&self.app, &self.thread.title);
        let from = starting_point(app, &self.project, repo).map_err(FlowError::Workspace)?;
        let mut desk = Desk::open(
            copies,
            repo,
            title,
            harness.program(),
            Cause::Schedule,
            from.as_deref(),
        )
        .map_err(trouble)?;
        let place = Place {
            name: desk.name().to_string(),
            path: desk.path.clone(),
            start: desk.start().unwrap_or("HEAD").to_string(),
            aside: Vec::new(),
            set_up: false,
        };
        self.save(|t| t.place = Some(place.clone()))?;
        {
            let setups = app.state::<Setups>();
            let _busy = setups
                .begin_with(&desk.path, Arc::clone(cancel))
                .ok_or_else(|| trouble("Diese Arbeitskopie wird gerade eingerichtet."))?;
            let leads = app.state::<Leads>();
            let _slot = leads.slots.take(cancel).ok_or(FlowError::Cancelled)?;
            desk.set_up(&SetupRun {
                limit: super::checks::limit(app),
                cancel,
            })?;
        }
        ensure_ready(harness, &desk.path, false, || {}).map_err(FlowError::Agent)?;
        desk.settle().map_err(trouble)?;
        self.save(|t| {
            t.place = Some(Place {
                aside: desk.aside(),
                set_up: true,
                ..place
            });
        })?;
        Ok(desk)
    }

    /// Überträgt den Branch zum Git-Dienst. Scheitert das, ist die Arbeit
    /// trotzdem übernommen.
    fn push(&self, leads: &Leads, repo: &Repo, branch: &str, cancel: &AtomicBool) {
        if repo.remote_url("origin").is_none() {
            return;
        }
        let Ok(_turn) = TakingOver::wait(leads, &self.project, cancel) else {
            return;
        };
        let auth = super::forge::accounts_file(&self.app)
            .ok()
            .and_then(|file| super::git_sync::auth_for(&file, repo, "origin"));
        let spec = format!("refs/heads/{branch}:refs/heads/{branch}");
        if let Err(err) = repo.push_refs("origin", &[spec], false, auth.as_ref()) {
            let text = format!("Übernommen, aber nicht zum Git-Dienst übertragen: {err}");
            note_down(&self.app, &self.project, |board| board.warn(&text, now()));
        }
    }
}

/// Die Umgebung eines Threads in der App.
struct Desktop<'a> {
    app: &'a AppHandle,
    project: &'a Path,
    id: u64,
    cancel: &'a AtomicBool,
}

impl Desktop<'_> {
    fn change<T>(&self, work: impl FnOnce(&mut Board) -> T) -> Result<T, FlowError> {
        change(self.app, self.project, work).map_err(FlowError::Workspace)
    }
}

impl Office for Desktop<'_> {
    fn stage(&self, stage: Stage) {
        let leads = self.app.state::<Leads>();
        let key = (self.project.to_path_buf(), self.id);
        if let Some(worker) = lock(&leads.workers).get_mut(&key) {
            worker.stage = Some(stage);
            worker.tool.clear();
            worker.detail.clear();
        }
        changed(self.app, self.project);
    }

    fn activity(&self, tool: &str, detail: &str) {
        activity(self.app, self.project, self.id, tool, detail);
    }

    fn claim(&self, files: &[String], newer: &[String]) -> Result<Vec<Taken>, FlowError> {
        self.change(|board| board.claim(self.id, files, newer))
    }

    fn notes(&self) -> Result<Vec<String>, FlowError> {
        let board = store(self.app)
            .and_then(|s| s.board(self.project).map_err(|e| e.to_string()))
            .map_err(FlowError::Workspace)?;
        if board.thread(self.id).is_none_or(|t| t.notes.is_empty()) {
            return Ok(Vec::new());
        }
        self.change(|board| {
            board
                .thread_mut(self.id)
                .map(|t| std::mem::take(&mut t.notes))
                .unwrap_or_default()
        })
    }

    fn others(&self) -> Vec<(String, Area)> {
        store(self.app)
            .ok()
            .and_then(|s| s.board(self.project).ok())
            .map(|board| board.others(self.id))
            .unwrap_or_default()
    }

    fn moved(&self, start: &str, aside: &[String]) {
        note_down(self.app, self.project, |board| {
            let place = board.thread_mut(self.id).and_then(|t| t.place.as_mut());
            if let Some(place) = place {
                (place.start, place.aside) = (start.to_string(), aside.to_vec());
            }
        });
    }

    fn red_before(
        &self,
        commit: &str,
        look: &mut dyn FnMut() -> Result<Vec<String>, FlowError>,
    ) -> Result<Vec<String>, FlowError> {
        let key = (self.project.to_path_buf(), commit.to_string());
        self.app.state::<Leads>().red_before(key, self.cancel, look)
    }

    fn keep_red(&self, red: &[String]) -> Result<(), FlowError> {
        self.change(|board| {
            if let Some(thread) = board.thread_mut(self.id) {
                thread.red = Some(red.to_vec());
            }
        })
    }

    fn turn(&self) -> Result<Turn<'_>, FlowError> {
        let leads = self.app.state::<Leads>().inner();
        let turn = TakingOver::wait(leads, self.project, self.cancel)?;
        let agents = self.app.state::<Arc<Agents>>();
        let since = Instant::now();
        let held = wait(self.cancel, || {
            match agents.hold(self.project, Use::Writes) {
                Ok(claim) => Some(Ok(claim)),
                Err(reason) if since.elapsed() > PATIENCE => Some(Err(reason)),
                Err(_) => None,
            }
        })?;
        Ok(held.map(|claim| Box::new((turn, claim)) as _))
    }
}

/// Wer gerade arbeitet und woran.
#[derive(Serialize)]
pub struct AtWork {
    stage: Option<Stage>,
    tool: String,
    detail: String,
}

#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    board: Board,
    /// Worauf wartende Threads warten.
    waits: HashMap<u64, Vec<u64>>,
    /// Die Leitung steht unter 0.
    at_work: HashMap<u64, AtWork>,
}

#[tauri::command]
pub async fn lead_board(app: AppHandle, project: PathBuf) -> Result<View, String> {
    blocking(move || {
        let board = store(&app)?.board(&project).map_err(|e| e.to_string())?;
        let waiting = board.threads.iter().filter(|t| t.state == State::Waiting);
        let waits = waiting.map(|t| (t.id, board.waits_for(t.id))).collect();
        let leads = app.state::<Leads>();
        let at_work = lock(&leads.workers)
            .iter()
            .filter(|((of, _), _)| *of == project)
            .map(|((_, id), worker)| {
                let at_work = AtWork {
                    stage: worker.stage,
                    tool: worker.tool.clone(),
                    detail: worker.detail.clone(),
                };
                (*id, at_work)
            })
            .collect();
        Ok::<_, String>(View {
            board,
            waits,
            at_work,
        })
    })
    .await
}

/// Der Mensch schreibt der Leitung.
#[tauri::command]
pub async fn lead_say(
    app: AppHandle,
    project: PathBuf,
    text: String,
    over_budget: Option<bool>,
) -> Result<(), String> {
    blocking(move || {
        if text.trim().is_empty() {
            return Err("Schreib zuerst, was du möchtest.".to_string());
        }
        let known = store(&app)?.board(&project).map_err(|e| e.to_string())?;
        if known.settings.harness.is_none() {
            return Err(no_agent().to_string());
        }
        // Ohne Git gibt es keine Kopien, dann hilft auch kein Plan.
        Repo::open(&project).map_err(|e| e.to_string())?;
        trust::check(&project).map_err(|e| e.to_string())?;
        change(&app, &project, |board| board.say(&text, now()))?;
        super::inbox::forget(&app, &sources::lead_id(&project));
        advance(&app, &project, rule(over_budget)).map(drop)
    })
    .await
}

#[tauri::command]
pub async fn lead_settings(
    app: AppHandle,
    project: PathBuf,
    settings: Settings,
) -> Result<(), String> {
    blocking(move || {
        change(&app, &project, |board| board.configure(settings))?;
        // Vielleicht ist jetzt mehr Platz.
        advance(&app, &project, BudgetRule::Strict).map(drop)
    })
    .await
}

/// Eine Nachricht an einen Thread.
#[tauri::command]
pub async fn lead_note(
    app: AppHandle,
    project: PathBuf,
    id: u64,
    text: String,
    over_budget: Option<bool>,
) -> Result<(), String> {
    blocking(move || {
        if !change(&app, &project, |board| board.note(id, &text))? {
            return Err("Dieser Pin liest keine Nachrichten mehr.".to_string());
        }
        advance(&app, &project, rule(over_budget)).map(drop)
    })
    .await
}

/// Hält einen Thread an, ohne `id` alles. 0 ist die Leitung. Wer an einer
/// Nutzungsgrenze ruht, macht danach nicht mehr von selbst weiter.
#[tauri::command]
pub async fn lead_stop(app: AppHandle, project: PathBuf, id: Option<u64>) -> Result<(), String> {
    blocking(move || stop(&app, &project, id)).await
}

pub(super) fn stop(app: &AppHandle, project: &Path, id: Option<u64>) -> Result<(), String> {
    change(app, project, |board| match id {
        Some(id) => board.pause(id),
        None => board.halt(),
    })?;
    app.state::<Leads>().stop(project, id);
    advance(app, project, BudgetRule::Strict).map(drop)
}

/// Was das Handy in der Übersicht zeigt, je Projekt mit Projektleitung.
pub(super) fn briefs(app: &AppHandle) -> Result<HashMap<PathBuf, PinsBrief>, String> {
    let boards = store(app)?.all().map_err(|e| e.to_string())?;
    let brief = |board: Board| {
        let glance = board.glance()?;
        let brief = PinsBrief {
            open: glance.open,
            running: glance.running,
            waits: glance.waits,
        };
        Some((board.project, brief))
    };
    Ok(boards.into_iter().filter_map(brief).collect())
}

/// Das Brett fürs Handy, `name` steht dort statt des Ordners.
pub(super) fn from_afar(
    app: &AppHandle,
    project: &Path,
    name: &str,
) -> Result<serde_json::Value, String> {
    let board = store(app)?.board(project).map_err(|e| e.to_string())?;
    let leads = app.state::<Leads>();
    let stages = lock(&leads.workers)
        .iter()
        .filter(|((of, _), _)| of == project)
        .map(|((_, id), worker)| (*id, worker.stage))
        .collect();
    Ok(board.from_afar(name, &stages))
}

/// Eine Nachricht vom Handy an einen Pin.
pub(super) fn note_from_afar(
    app: &AppHandle,
    project: &Path,
    id: u64,
    text: &str,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("Schreib zuerst, was du möchtest.".into());
    }
    steer(app, project, |board| board.note_from_afar(id, text))
}

pub(super) fn go_on_from_afar(
    app: &AppHandle,
    project: &Path,
    id: Option<u64>,
) -> Result<(), String> {
    steer(app, project, |board| board.go_on_from_afar(id))
}

/// Was sich gleich sagen lässt, erfährt das Handy als Antwort, bevor sich etwas
/// ändert. Budget und Freigabe gelten danach noch einmal, für jeden Start.
fn steer(
    app: &AppHandle,
    project: &Path,
    work: impl FnOnce(&mut Board) -> Result<(), &'static str>,
) -> Result<(), String> {
    let settings = store(app)?
        .board(project)
        .map_err(|e| e.to_string())?
        .settings;
    let harness = settings.harness.ok_or_else(|| no_agent().to_string())?;
    // Pins arbeiten in eigenen Kopien, wer sonst im Projekt schreibt, stört nicht.
    super::sessions::phone_may_start(app, harness, project, Use::Reads)?;
    change(app, project, work)??;
    super::inbox::forget(app, &sources::lead_id(project));
    advance(app, project, BudgetRule::Strict).map(drop)
}

/// Setzt einen Thread fort oder erlaubt ihm das Übernehmen. Ohne `id` geht alles
/// Angehaltene weiter.
#[tauri::command]
pub async fn lead_go_on(
    app: AppHandle,
    project: PathBuf,
    id: Option<u64>,
    over_budget: Option<bool>,
) -> Result<(), String> {
    blocking(move || {
        let found = change(&app, &project, |board| {
            let paused = board.threads.iter().filter(|t| t.state == State::Paused);
            let ids: Vec<u64> = match id {
                Some(id) => vec![id],
                None => paused.map(|t| t.id).collect(),
            };
            ids.into_iter().filter(|id| board.resume(*id)).count()
        })?;
        if found == 0 {
            return Err("Hier ist nichts angehalten.".to_string());
        }
        super::inbox::forget(&app, &sources::lead_id(&project));
        advance(&app, &project, rule(over_budget)).map(drop)
    })
    .await
}

/// Verwirft einen Thread samt seiner Arbeitskopie.
#[tauri::command]
pub async fn lead_drop(app: AppHandle, project: PathBuf, id: u64) -> Result<(), String> {
    blocking(move || {
        let Some(thread) = change(&app, &project, |board| board.abandon(id, now()))? else {
            return Err("Der Pin läuft noch. Halte ihn zuerst an.".to_string());
        };
        let repo = Repo::open(&project).map_err(|e| e.to_string())?;
        let gone = discard(&copies(&app)?, &repo, &thread).map_err(|e| e.to_string());
        advance(&app, &project, BudgetRule::Strict)?;
        gone
    })
    .await
}

/// Räumt das Gespräch und beendete Threads weg.
#[tauri::command]
pub async fn lead_clear(app: AppHandle, project: PathBuf) -> Result<(), String> {
    blocking(move || change(&app, &project, Board::clear)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uebernommen_wird_nacheinander() {
        let leads = Leads::default();
        let project = Path::new("/projekt");
        let at_once = Mutex::new((0, 0));
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let turn = TakingOver::wait(&leads, project, &AtomicBool::new(false));
                    {
                        let mut seen = lock(&at_once);
                        seen.0 += 1;
                        seen.1 = seen.1.max(seen.0);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                    lock(&at_once).0 -= 1;
                    drop(turn);
                });
            }
        });
        assert_eq!(*lock(&at_once), (0, 1));
        assert!(lock(&leads.taking_over).is_empty());
    }

    #[test]
    fn wer_angehalten_wird_wartet_nicht_weiter() {
        let leads = Leads::default();
        let project = Path::new("/projekt");
        let _first = TakingOver::wait(&leads, project, &AtomicBool::new(false)).ok();
        let second = TakingOver::wait(&leads, project, &AtomicBool::new(true));
        assert!(matches!(second, Err(FlowError::Cancelled)));
        assert!(lock(&leads.taking_over).contains(project));
    }

    #[test]
    fn nur_einer_sieht_nach_was_schon_rot_ist() {
        let leads = Leads::default();
        let key = || (PathBuf::from("/projekt"), "abc".to_string());
        let looked = Mutex::new(0);
        let go = AtomicBool::new(false);
        // Wer scheitert, lässt den Nächsten ran.
        let failed = leads.red_before(key(), &go, &mut || Err(FlowError::Agent("nein".into())));
        assert!(failed.is_err());
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    let red = leads.red_before(key(), &go, &mut || {
                        *lock(&looked) += 1;
                        std::thread::sleep(Duration::from_millis(20));
                        Ok(vec!["npm test".to_string()])
                    });
                    assert_eq!(red.unwrap(), ["npm test"]);
                });
            }
        });
        assert_eq!(*lock(&looked), 1);
    }

    #[test]
    fn anhalten_trifft_nur_die_gemeinten() {
        let leads = Leads::default();
        let (one, two) = (PathBuf::from("/eins"), PathBuf::from("/zwei"));
        let a = leads.hire((one.clone(), 1));
        let b = leads.hire((one.clone(), 2));
        let c = leads.hire((two, 1));
        leads.stop(&one, Some(1));
        let on = |flag: &Arc<AtomicBool>| flag.load(Ordering::Relaxed);
        assert!(on(&a) && !on(&b) && !on(&c));
        leads.stop(&one, None);
        assert!(on(&b) && !on(&c));
    }

    #[test]
    fn abgebrochener_oder_ueberholter_leitungszug_startet_keine_pins() {
        use devwerft_core::lead::{Draft, Plan, Sort};
        let make_plan = || Plan {
            reply: "Neue Aufgabe".into(),
            threads: vec![Draft {
                title: "Neu".into(),
                task: "Baue Neu".into(),
                sort: Sort::Feat,
                area: Area::default(),
                after: Vec::new(),
                after_known: Vec::new(),
            }],
            ..Plan::default()
        };

        // Fall 1: `cancel` gesetzt, obwohl `think` noch `Ok(plan)` lieferte.
        let mut board = Board::new("/projekt");
        board.say("Los", 1);
        assert_eq!(board.take_turn(), Some(Call::User));
        let halt_gen = board.halt_gen();
        let (stop, cancelled) =
            apply_talk(&mut board, Ok(make_plan()), Call::User, true, halt_gen, 2);
        assert!(stop.is_empty());
        assert!(cancelled);
        assert!(!board.busy);
        assert!(board.threads.is_empty());

        // Fall 2: `halt()` lief zwischen Start und `drop` (vor `cancel`-Flag).
        let mut board = Board::new("/projekt");
        board.say("Los", 1);
        assert_eq!(board.take_turn(), Some(Call::User));
        let halt_gen = board.halt_gen();
        board.halt();
        let (stop, cancelled) =
            apply_talk(&mut board, Ok(make_plan()), Call::User, false, halt_gen, 2);
        assert!(stop.is_empty());
        assert!(cancelled);
        assert!(!board.busy);
        assert!(board.threads.is_empty());

        // Fall 3: Normaler Durchlauf legt Threads an.
        let mut board = Board::new("/projekt");
        board.say("Los", 1);
        assert_eq!(board.take_turn(), Some(Call::User));
        let halt_gen = board.halt_gen();
        let (stop, cancelled) =
            apply_talk(&mut board, Ok(make_plan()), Call::User, false, halt_gen, 2);
        assert!(stop.is_empty());
        assert!(!cancelled);
        assert!(!board.busy);
        assert_eq!(board.threads.len(), 1);
    }
}
