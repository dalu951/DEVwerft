//! „Mein Produkt“ (ADR-0039): von der Idee zum gepflegten Produkt, ohne dass
//! jemand Schritte anstoßen muss. Diese Schicht startet den Weg im Hintergrund,
//! setzt ihn nach Neustart, Wartezeit und zur Pflege von selbst fort und hält
//! die Oberfläche auf dem Laufenden. Die Regeln stehen in
//! `devwerft_core::journey`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use devwerft_core::attachments::{Selection, set_for_project};
use devwerft_core::browse;
use devwerft_core::care::{LockedPackage, find_vulnerabilities};
use devwerft_core::diagnostics;
use devwerft_core::explain::Choice;
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, FlowError, FlowEvent, FlowRequest, Memory, Spent,
};
use devwerft_core::flow::{HarnessAgent, Phase, PhaseState};
use devwerft_core::forge::{PoliteClient, UreqClient};
use devwerft_core::harness::{Autonomy, HarnessKind, QuotaWindow, detect};
use devwerft_core::history::{Books, BudgetBlock, BudgetRule, BudgetStop, PhaseUse};
use devwerft_core::inbox::{Item, sources};
use devwerft_core::journey::{
    Alarm, Annex, Begun, Billing, Builder, Copying, CrewEvent, Effort, Forecast, Hours, Idea,
    Journey, JourneyStore, Limit, LogKind, Mark, MendReport, Need, NewJourney, Outcome, Outlook,
    Outset, PackageRules, PatientRunner, ProductKey, ProductPicture, Retouch, Stage, Status,
    Supplies, TaskRef, Thrift, TimeOfDay, Trip, WaitReason, Workshop, drive, drop_task, forecasts,
    keep_local, mention, outlook, prepare, published, remember, should_run, travel, unpark,
};
use devwerft_core::logins::Watch;
use devwerft_core::models::{CODEX_CATALOG, HarnessEnv, has_lighter, lighter};
use devwerft_core::project::{ProjectEntry, Use};
use devwerft_core::roadmap::{TaskStatus, store as plan_store};
use devwerft_core::sandbox;
use devwerft_core::takeover;
use devwerft_core::trial::{
    Look, Unseen, Visit, WebSource, fetch, find_browser, picture_file, visit_with,
};
use devwerft_core::upgrade::Stage as Leg;
use devwerft_core::uptime::Fault;
use devwerft_core::vault::Vault;
use devwerft_core::vault::table::Records;
use devwerft_link::ProductStep;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::flow::Recorder;
use super::history::now;
use super::projects::{Agents, Claim};
use super::sessions::{already_ready, ensure_ready};
use super::uptime::RepairView;

/// Der gespeicherte Stand eines Projekts hat sich geändert.
const CHANGED: &str = "journey-changed";
/// Ein Arbeitsschritt, für die laufende Anzeige.
const LIVE: &str = "journey-live";
const TICK: Duration = Duration::from_secs(30);
const BUSY: &str = "Gerade wird gearbeitet. Halte zuerst an.";
const NO_JOURNEY: &str = "Für dieses Projekt läuft noch kein Weg.";

/// Was gerade geschieht.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Live {
    /// Seit wann der laufende Schritt dauert (Unix-Zeit).
    #[serde(skip)]
    since: Option<i64>,
    pub task: Option<TaskRef>,
    pub phase: Option<Phase>,
    /// Wo eine große Umstellung gerade steht (ADR-0141).
    pub overhaul: Option<Leg>,
    pub tool: String,
    pub detail: String,
}

struct Running {
    cancel: Arc<AtomicBool>,
    live: Live,
}

#[derive(Default)]
pub struct Journeys {
    running: Mutex<HashMap<PathBuf, Running>>,
}

impl Journeys {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Running>> {
        self.running.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is_running(&self, project: &Path) -> bool {
        self.lock().contains_key(project)
    }

    /// Reserviert das Projekt. `None`, wenn dort schon gearbeitet wird.
    fn begin(&self, project: &Path) -> Option<Arc<AtomicBool>> {
        let mut running = self.lock();
        if running.contains_key(project) {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        running.insert(
            project.to_path_buf(),
            Running {
                cancel: Arc::clone(&cancel),
                live: Live::default(),
            },
        );
        Some(cancel)
    }

    fn stop(&self, project: &Path) -> bool {
        match self.lock().get(project) {
            Some(running) => {
                running.cancel.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    fn update(&self, project: &Path, change: impl FnOnce(&mut Live)) -> Option<Live> {
        let mut running = self.lock();
        let entry = running.get_mut(project)?;
        change(&mut entry.live);
        Some(entry.live.clone())
    }
}

/// Von selbst nach Ideen suchen? Ist der Stand nicht lesbar, lieber nicht.
pub fn open_for_ideas(app: &AppHandle, project: &Path) -> bool {
    store(app)
        .and_then(|s| s.get(project).map_err(|e| e.to_string()))
        .is_ok_and(|found| found.is_none_or(|j| devwerft_core::journey::open_for_ideas(&j)))
}

fn store(app: &AppHandle) -> Result<JourneyStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| JourneyStore::new(&dir.join("journeys.json")))
        .map_err(|e| e.to_string())
}

/// Alle begleiteten Produkte.
pub fn all(app: &AppHandle) -> Result<Vec<Journey>, String> {
    store(app)?.list().map_err(|e| e.to_string())
}

/// Der Branch, auf dem nur Geprüftes liegt, falls es ein „Mein Produkt“ ist.
pub fn base(app: &AppHandle, project: &Path) -> Option<String> {
    store(app).ok()?.get(project).ok()?.map(|j| j.base)
}

/// Arbeitet oder pflegt DEVwerft gerade ein Produkt? Dann läuft es beim
/// Schließen des Fensters im Hintergrund weiter.
pub fn cares(app: &AppHandle) -> bool {
    store(app)
        .and_then(|s| s.list().map_err(|e| e.to_string()))
        .is_ok_and(|all| {
            all.iter()
                .any(|j| !matches!(j.status, Status::Paused | Status::NeedsYou { .. }))
        })
}

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub id: String,
    pub title: String,
    pub status: TaskStatus,
}

/// Alles, was „Mein Produkt“ zeigt.
#[derive(Debug, Clone, Serialize)]
pub struct JourneyView {
    pub journey: Journey,
    pub running: bool,
    pub live: Live,
    /// Es gibt aufgehobene Datenkopien (ADR-0069).
    pub has_copies: bool,
    /// Das Produkt hat eine Datenbank mit Einträgen (ADR-0134).
    pub has_records: bool,
    /// Es ginge weiter, aber jemand anders arbeitet gerade im Projekt. Danach
    /// geht es von selbst los.
    pub waits_for: Option<&'static str>,
    pub steps: Vec<Step>,
    /// Fehlt bei Wegen aus der Zeit vor ADR-0111.
    pub effort: Option<EffortView>,
    /// Zugangsschlüssel, die das Produkt braucht (ADR-0129), ohne Werte.
    pub keys: Vec<ProductKey>,
}

/// Dauer und Kosten der ersten Fassung (ADR-0111).
#[derive(Debug, Clone, Serialize)]
pub struct EffortView {
    /// Bisher, samt laufendem Schritt. Am Ende, was die erste Fassung brauchte.
    pub spent: Effort,
    /// Die erste Fassung ist fertig, `spent` ändert sich nicht mehr.
    pub done: bool,
    pub forecast: Option<Forecast>,
    pub limit: Option<Limit>,
    pub wishes: u32,
    /// Solange das Bild offen ist: je Zahl der Funktionen eine Schätzung.
    pub choices: Vec<Forecast>,
    /// Womit nach den fertigen Schritten am Ende zu rechnen ist.
    pub outlook: Option<Outcome>,
    pub quota: Vec<QuotaWindow>,
    /// Wofür bisher, je Schritt und Modell.
    pub parts: Vec<PhaseUse>,
    pub sparing: Sparing,
}

/// Aufgabenart im Verbrauch.
const KIND: &str = "product";

/// Bisherige Kosten in Cent.
fn cents(app: &AppHandle, journey: &Journey) -> Option<u64> {
    let project = super::history::project_of(&journey.project);
    let books = app.state::<Arc<Books>>();
    let cost = books.cost_of(&project, KIND, journey.created)?;
    Some((cost * 100.0).round() as u64)
}

/// Aufwand der ersten Fassung bis jetzt.
fn spent(app: &AppHandle, journey: &Journey) -> Effort {
    let Some(tally) = &journey.tally else {
        return Effort::default();
    };
    if let Some(first) = tally.first {
        return first;
    }
    let journeys = app.state::<Arc<Journeys>>();
    let since = journeys
        .lock()
        .get(&journey.project)
        .and_then(|r| r.live.since);
    let running = since.map_or(0, |at| u64::try_from(now() - at).unwrap_or_default());
    Effort {
        seconds: tally.seconds + running,
        cents: cents(app, journey),
    }
}

/// Fehler, wenn die eigene Grenze des Produkts erreicht ist.
fn within_limit(app: &AppHandle, project: &Path) -> Result<(), BudgetStop> {
    let unreadable = |e: String| BudgetStop::Unreadable(e);
    let journey = store(app)
        .and_then(|s| s.get(project).map_err(|e| e.to_string()))
        .map_err(unreadable)?;
    match journey {
        Some(journey) => match &journey.tally {
            Some(tally) if tally.limit.is_some() => tally.check(spent(app, &journey)),
            _ => Ok(()),
        },
        None => Ok(()),
    }
}

/// Darf DEVwerft einfache Schritte einem kleineren Modell geben (ADR-0137)?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sparing {
    /// Dieser Agent hat keine solche Wahl.
    Never,
    /// Der Mensch hat selbst ein Modell gewählt, dabei bleibt es.
    OwnModel,
    Possible,
}

fn sparing(app: &AppHandle, harness: HarnessKind, project: &Path) -> Sparing {
    if !has_lighter(harness) {
        return Sparing::Never;
    }
    let own = super::models::model_name(app, harness).is_some()
        // Im Zweifel nichts umstellen.
        || super::logins::own_model(app, harness, project).unwrap_or(true);
    if own {
        Sparing::OwnModel
    } else {
        Sparing::Possible
    }
}

/// Was sich dieses Konto bei Codex aussuchen darf.
fn codex_catalog() -> Option<String> {
    use devwerft_core::ecc::{CommandRunner, SystemRunner};
    let out = SystemRunner
        .run(HarnessKind::Codex.program(), &CODEX_CATALOG)
        .ok()?;
    out.success.then_some(out.stdout)
}

fn builder(app: &AppHandle, journey: &Journey) -> Builder {
    let possible = || sparing(app, journey.harness, &journey.project) == Sparing::Possible;
    Builder {
        thrift: match journey.thrift {
            Thrift::Balanced if possible() => Thrift::Balanced,
            _ => Thrift::Thorough,
        },
        harness: journey.harness,
        model: super::models::model_name(app, journey.harness),
        billing: super::logins::login(app, journey.harness, &journey.project)
            .map_or(Billing::Unknown, Billing::from),
    }
}

/// Alle Wege, aus denen eine Schätzung lernen kann.
pub(super) fn earlier(app: &AppHandle) -> Vec<Journey> {
    store(app)
        .and_then(|s| s.list().map_err(|e| e.to_string()))
        .unwrap_or_default()
}

/// Mit wem gebaut würde, solange die Schätzung noch auf eine Zusage wartet.
fn asked_builder(app: &AppHandle, journey: &Journey) -> Option<Builder> {
    (journey.stage == Stage::Confirm).then(|| builder(app, journey))
}

fn effort(
    app: &AppHandle,
    journey: &Journey,
    by: Option<Builder>,
    open: u32,
) -> Option<EffortView> {
    let tally = journey.tally.as_ref()?;
    let choices = by.map_or_else(Vec::new, |by| forecasts(journey, &by, &earlier(app)));
    Some(EffortView {
        spent: spent(app, journey),
        done: tally.first.is_some(),
        forecast: tally.forecast.clone(),
        limit: tally.limit,
        wishes: tally.wishes,
        choices,
        outlook: tally.outlook(open),
        quota: app.state::<Arc<Books>>().quota(journey.harness),
        parts: app.state::<Arc<Books>>().work_of(
            &super::history::project_of(&journey.project),
            KIND,
            journey.created,
        ),
        sparing: sparing(app, journey.harness, &journey.project),
    })
}

fn view(app: &AppHandle, project: &Path) -> Result<Option<JourneyView>, String> {
    let read = || store(app)?.get(project).map_err(|e| e.to_string());
    let Some(journey) = read()? else {
        return Ok(None);
    };
    // Die Anmeldung zu erfragen kann Sekunden dauern. Den Stand erst danach
    // lesen, sonst überschreibt ein alter in der Oberfläche den neuen.
    let by = asked_builder(app, &journey);
    let Some(journey) = read()? else {
        return Ok(None);
    };
    let by = by.or_else(|| asked_builder(app, &journey));
    let running = app.state::<Arc<Journeys>>();
    let live = running.lock().get(project).map(|r| r.live.clone());
    // Ein unlesbarer Plan soll die Ansicht nicht verhindern.
    let steps: Vec<Step> = plan_store::load(project)
        .ok()
        .flatten()
        .map(|plan| {
            plan.leaves()
                .map(|t| Step {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    status: t.status,
                })
                .collect()
        })
        .unwrap_or_default();
    let open = steps.iter().filter(|s| s.status != TaskStatus::Done);
    let open = open.count() as u32;
    let ready = live.is_none()
        && should_run(&journey, now())
        && !(journey.status == Status::Idle && only_care(&journey));
    Ok(Some(JourneyView {
        waits_for: ready.then(|| obstacle(app, project)).flatten(),
        running: live.is_some(),
        live: live.unwrap_or_default(),
        has_copies: !vault(app, project)?.list().is_empty(),
        has_records: Records::of(project).is_some(),
        effort: effort(app, &journey, by, open),
        keys: super::keys::list(app, project),
        journey,
        steps,
    }))
}

/// Der Stand nach einer Änderung an den Zugangsschlüsseln.
pub fn shown(app: &AppHandle, project: &Path) -> Result<Option<JourneyView>, String> {
    changed(app, project);
    view(app, project)
}

/// Nach einer Entscheidung geht es weiter.
pub fn go_on(app: &AppHandle, project: &Path) -> Result<(), String> {
    change_now(app, project, true, |store, project| {
        edit(store, project, Journey::resume)
    })
}

fn changed(app: &AppHandle, project: &Path) {
    let _ = app.emit(CHANGED, project);
    super::inbox::poke(app);
    // Ein vorgemerkter Bau hält den Rechner wach (ADR-0149).
    app.state::<Arc<Agents>>().stir();
}

/// Beginnt irgendwo später ein Bau von selbst?
pub fn awaits_start(app: &AppHandle) -> bool {
    store(app)
        .and_then(|s| s.list().map_err(|e| e.to_string()))
        .is_ok_and(|all| all.iter().any(Journey::awaits_start))
}

/// Lieber jetzt sagen als zur vereinbarten Zeit nicht beginnen.
fn may_begin_alone(app: &AppHandle, project: &Path) -> Result<(), String> {
    match super::logins::barred(app, known(app, project)?.harness, project)? {
        Some(no) => Err(no.to_string()),
        None => Ok(()),
    }
}

/// Beim Ende eines Auftrags landet der Verbrauch im Verlauf, wie bei jedem
/// anderen Ablauf (ADR-0018). Die Übersicht füllt der Agent selbst.
struct Metered {
    inner: HarnessAgent,
    app: AppHandle,
    recorder: Arc<Mutex<Option<Recorder>>>,
    /// Hier legt ein kleineres Modell seinen Verbrauch ab, bevor das starke den
    /// der ganzen Aufgabe aufschreibt (ADR-0137).
    aside: Arc<Mutex<Spent>>,
    light: bool,
}

impl Agent for Metered {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.inner.run(step, activity)
    }

    fn memory(&self) -> Memory {
        self.inner.memory()
    }

    fn recall(&mut self, memory: &Memory) {
        self.inner.recall(memory);
    }

    fn forget(&mut self) {
        self.inner.forget();
    }
}

impl Drop for Metered {
    fn drop(&mut self) {
        let mut spent = self.inner.spent().clone();
        let mut aside = self.aside.lock().unwrap_or_else(|e| e.into_inner());
        if self.light {
            *aside = spent;
            return;
        }
        spent.join(&std::mem::take(&mut *aside));
        let model = spent
            .model
            .or_else(|| super::models::model_name(&self.app, self.inner.harness));
        if let Ok(mut recorder) = self.recorder.lock()
            && let Some(recorder) = recorder.take()
        {
            recorder.spent(model.clone(), spent.cost_usd, spent.tokens);
        }
    }
}

fn environment(
    app: &AppHandle,
    harness: HarnessKind,
    project: &Path,
    watch: Watch,
) -> Result<HarnessEnv, String> {
    let mut env = super::models::session_env(app, harness, project, watch)?;
    env.set
        .extend(super::mcp::session_secrets(app, harness, project));
    Ok(env)
}

/// Ein Projekt, das nur für diesen einen Zugriff frei ist. Endet mit dem Wert,
/// auch nach einem Absturz.
pub(super) struct Slot {
    app: AppHandle,
    project: PathBuf,
    cancel: Arc<AtomicBool>,
    /// `None` nur, bis der Ordner belegt ist.
    claim: Option<Claim>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.claim = None;
        self.app
            .state::<Arc<Journeys>>()
            .lock()
            .remove(&self.project);
        changed(&self.app, &self.project);
    }
}

/// Belegt das Projekt mit `claim`. Der Fehler sagt, wer dort gerade arbeitet.
fn reserve(
    app: &AppHandle,
    project: &Path,
    claim: impl FnOnce(&Arc<Agents>) -> Result<Claim, String>,
) -> Result<Slot, String> {
    let cancel = app.state::<Arc<Journeys>>().begin(project).ok_or(BUSY)?;
    let mut slot = Slot {
        app: app.clone(),
        project: project.to_path_buf(),
        cancel,
        claim: None,
    };
    slot.claim = Some(claim(&app.state::<Arc<Agents>>())?);
    Ok(slot)
}

/// Belegt das Projekt, damit der Weg weitergehen kann.
fn reserve_way(app: &AppHandle, project: &Path) -> Result<Slot, String> {
    reserve(app, project, |agents| {
        let key = format!("journey-{}", project.display());
        // Heißt das Projekt noch nicht, reicht der Ordner als Name.
        let name = known(app, project).map_or_else(
            |_| {
                let folder = project.file_name().unwrap_or_default();
                folder.to_string_lossy().into_owned()
            },
            |journey| journey.name,
        );
        agents.claim(key, "journey", project, &name, Use::Alone)
    })
}

/// Belegt das Projekt für einen kurzen Eingriff, damit nicht gerade jetzt die
/// Pflege beginnt oder ein Agent dazwischen schreibt.
pub(super) fn reserve_briefly(app: &AppHandle, project: &Path) -> Result<Slot, String> {
    reserve(app, project, |agents| agents.hold(project, Use::Alone))
}

/// Startet den Weg im Hintergrund, wenn dort Platz ist. Sonst holt ihn der
/// Zeitplaner nach, sobald es geht.
fn launch(app: &AppHandle, project: &Path, watch: Watch) {
    if let Ok(slot) = reserve_way(app, project) {
        go(slot, watch);
    }
}

/// Geht den Weg im Hintergrund weiter.
fn go(slot: Slot, watch: Watch) {
    std::thread::spawn(move || {
        let (app, project) = (slot.app.clone(), slot.project.clone());
        let again = match work(&app, &project, &slot.cancel, watch) {
            Ok(again) => again,
            Err(err) => {
                diagnostics::private_fault("Mein Produkt unterbrochen", err);
                false
            }
        };
        drop(slot);
        if again {
            launch(&app, &project, watch);
        }
    });
}

/// Ein Lauf. `true`, wenn währenddessen noch ein Wunsch eingegangen ist.
fn work(
    app: &AppHandle,
    project: &Path,
    cancel: &Arc<AtomicBool>,
    watch: Watch,
) -> Result<bool, String> {
    let store = store(app)?;
    let Some(mut journey) = store.get(project).map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let was_released = journey
        .log
        .iter()
        .filter(|e| e.kind == LogKind::Finished)
        .count();
    journey.status = Status::Working;
    store.sync(&mut journey).map_err(|e| e.to_string())?;
    changed(app, project);

    let stop_early = |mut journey: Journey, need: Need| {
        journey.status = Status::NeedsYou { need };
        store.sync(&mut journey).map_err(|e| e.to_string())?;
        Ok(false)
    };
    if !project.is_dir() {
        let message = format!(
            "Der Ordner fehlt: {}. Schiebe ihn dorthin zurück oder stelle ihn unter „Sicherung“ wieder her.",
            project.display()
        );
        return stop_early(journey, Need::Problem { message });
    }
    if let Err(blocked) = devwerft_core::trust::check(project) {
        let message = blocked.to_string();
        return stop_early(journey, Need::Trust { message });
    }
    if let Err(message) = ensure_ready(journey.harness, project, journey.hooks, || {}) {
        return stop_early(journey, Need::Agent { message });
    }
    // Die Vertretung wird jetzt eingerichtet, mitten im Schritt ginge es nicht.
    // Klappt das nicht, geht es ohne sie weiter.
    if let Some(helper) = journey.helper
        && let Err(err) = ensure_ready(helper, project, journey.hooks, || {})
    {
        diagnostics::private_fault("Vertretung nicht eingerichtet", err);
    }
    let env = match environment(app, journey.harness, project, watch) {
        Ok(env) => env,
        Err(message) => return stop_early(journey, Need::Agent { message }),
    };

    let recorder: Arc<Mutex<Option<Recorder>>> = Arc::default();
    let harness = journey.harness;
    let limit = {
        let (app, project) = (app.clone(), project.to_path_buf());
        move || within_limit(&app, &project)
    };
    let aside: Arc<Mutex<Spent>> = Arc::default();
    let build_in = |root: &Path,
                    harness: HarnessKind,
                    autonomy: Autonomy,
                    env: HarnessEnv,
                    light: bool|
     -> Box<dyn Agent> {
        Box::new(Metered {
            inner: HarnessAgent::new(
                harness,
                autonomy,
                root.to_path_buf(),
                Arc::clone(cancel),
                super::history::meter(app, project, harness, KIND, BudgetRule::Strict)
                    .guarded(limit.clone()),
            )
            .with_env(env)
            .with_attachments(super::attachments::of_product(app, harness, project)),
            app: app.clone(),
            recorder: Arc::clone(&recorder),
            aside: Arc::clone(&aside),
            light,
        })
    };
    let build = |harness, autonomy, env, light| build_in(project, harness, autonomy, env, light);
    let agent = |autonomy: Autonomy| build(harness, autonomy, env.clone(), false);
    // Eine Vertretung hält sich an dieselben Regeln: Einrichtung, Anmeldung und
    // was ohne Aufsicht erlaubt ist (ADR-0081).
    let helper = |kind: HarnessKind, autonomy: Autonomy| {
        already_ready(kind, project)?;
        let env = environment(app, kind, project, watch)?;
        Ok(build(kind, autonomy, env, false))
    };
    let light = |kind: HarnessKind, autonomy: Autonomy, strong: Option<&str>| {
        if sparing(app, kind, project) != Sparing::Possible {
            return None;
        }
        let env = environment(app, kind, project, watch).ok()?;
        // Ohne Aufsicht kann ein eingerichtetes Modell an die Stelle des
        // eigenen Kontos treten (ADR-0081).
        if env.model.is_some() {
            return None;
        }
        let model = lighter(kind, strong, codex_catalog)?;
        let agent = build(kind, autonomy, env.with_model(&model), true);
        Some((model, agent))
    };
    // Eine große Umstellung läuft neben dem Produkt (ADR-0141). So lange bleibt
    // die Kopie für alles andere gesperrt.
    let copies = super::parallel::copies(app)?;
    let setups = app.state::<super::parallel::Setups>();
    let busy = RefCell::new(None);
    let beside = |kind: HarnessKind, root: &Path| {
        busy.take();
        let hold = setups
            .begin_with(root, Arc::clone(cancel))
            .ok_or("Diese Arbeitskopie wird gerade eingerichtet.")?;
        busy.replace(Some(hold));
        ensure_ready(kind, root, false, || {})?;
        let mut env = super::models::session_env(app, kind, root, watch)?;
        if let Some(port) = copies.port(root) {
            env.put("PORT", &port.to_string());
        }
        Ok(build_in(root, kind, Autonomy::Careful, env, false))
    };
    let guides = PoliteClient::default();
    let http = UreqClient::default();
    let ludmanager = super::research::ludmanager(&http);
    let journeys = app.state::<Arc<Journeys>>().inner().clone();
    let mut emit = |event: CrewEvent| {
        let live = journeys.update(project, |live| match &event {
            CrewEvent::Task { task, .. } => {
                *live = Live {
                    since: live.since,
                    task: Some(task.clone()),
                    ..Live::default()
                };
            }
            CrewEvent::Flow { event } => match event {
                FlowEvent::Phase {
                    phase,
                    state: PhaseState::Running,
                    ..
                } => live.phase = Some(*phase),
                FlowEvent::Activity { tool, detail, .. } => {
                    live.tool.clone_from(tool);
                    live.detail.clone_from(detail);
                }
                FlowEvent::Finished { .. } => {
                    *live = Live {
                        since: live.since,
                        ..Live::default()
                    }
                }
                _ => {}
            },
            CrewEvent::Overhaul { stage } => {
                live.overhaul = Some(*stage);
                live.tool.clear();
                live.detail.clear();
            }
            CrewEvent::Activity { tool, detail } => {
                live.tool.clone_from(tool);
                live.detail.clone_from(detail);
            }
        });
        let _ = app.emit(LIVE, (project, live));
        // Jeder Schritt im Ablauf kostet, die Ansicht zeigt den neuen Stand.
        if let CrewEvent::Flow {
            event: FlowEvent::Phase { .. },
        } = &event
        {
            let _ = app.emit(CHANGED, project);
        }
        let Ok(mut slot) = recorder.lock() else {
            return;
        };
        match event {
            CrewEvent::Task { task, resumed, by } => {
                let title = format!("{}: {}", task.id, task.title);
                let request = FlowRequest {
                    harness: by.unwrap_or(harness),
                    workdir: project.to_path_buf(),
                    goal: task.title.clone(),
                    autonomy: Autonomy::Careful,
                    publish: false,
                    task: Some(task.id),
                    research: None,
                    issue: None,
                    attachments: None,
                    prove: false,
                };
                *slot = match Recorder::start(app, &request, &title, resumed, cancel) {
                    Ok(recorder) => Some(recorder),
                    Err(err) => {
                        diagnostics::fault("Mein Produkt, Verlauf nicht begonnen", err);
                        None
                    }
                };
            }
            CrewEvent::Flow { event } => {
                if let Some(recorder) = slot.as_mut() {
                    recorder.send(event);
                }
            }
            CrewEvent::Activity { .. } | CrewEvent::Overhaul { .. } => {}
        }
    };
    let vulnerabilities = |packages: &[LockedPackage]| {
        find_vulnerabilities(packages, &http).map_err(|e| e.to_string())
    };
    let budget = || {
        super::history::within_budget(app, project)?;
        within_limit(app, project).map_err(|stop| stop.to_string())
    };
    let forecast =
        |journey: &Journey| Some(journey.estimate(&builder(app, journey), &earlier(app)));
    let cost = |journey: &Journey| cents(app, journey);
    let browser = browser_dir(app)?;
    let show = |look: &Look<'_>| match super::keys::env(app, project) {
        Ok(env) => visit_with(look, &env, Some(&browser), cancel),
        Err(message) => Visit {
            unseen: Some(Unseen::Browser { message }),
            ..Visit::default()
        },
    };
    let keys = super::keys::store(app)?;
    let mut crew = Workshop::new(
        project,
        PatientRunner::new(Arc::clone(cancel), super::checks::limit(app)),
        Supplies {
            agent: &agent,
            helper: &helper,
            light: &light,
            knowledge: ludmanager.as_deref(),
            vulnerabilities: &vulnerabilities,
            packages: PackageRules {
                http: &http,
                cooldown: super::packages::cooldown(app),
            },
            budget: &budget,
            forecast: &forecast,
            spent: &cost,
            today: &|| chrono::Local::now().date_naive(),
            vault: vault(app, project)?,
            draft: super::resume::product_draft(app, project)?,
            show: Some(&show),
            keys: Some(&keys),
            annex: Some(Annex {
                copies: &copies,
                agent: &beside,
                guides: &guides,
            }),
            cancel,
        },
        &mut emit,
    );
    drive(&mut journey, &mut crew, cancel, &now, &mut |journey| {
        // Mit der App scheitert nur dieser Lauf, nicht die Aufgabe. Nach dem Start
        // geht es am letzten gespeicherten Stand weiter (ADR-0099).
        if sandbox::ending() {
            return;
        }
        if let Err(err) = store.sync(journey) {
            diagnostics::fault("Mein Produkt nicht gespeichert", err);
        }
        // Was bis hier gearbeitet wurde, ist gezählt. Jetzt beginnt der nächste Schritt.
        journeys.update(project, |live| {
            live.since = Some(now());
            live.overhaul = None;
        });
        changed(app, project);
    });
    let finished = journey
        .log
        .iter()
        .filter(|e| e.kind == LogKind::Finished)
        .count();
    if finished > was_released && journey.needs().is_none() {
        super::inbox::finished(app, sources::product_ready(&journey, now()));
    }
    // Zwischen dem letzten Speichern und dem Ende kann ein Wunsch eingegangen
    // sein; sein eigener Start lief dann ins Leere.
    Ok(store
        .get(project)
        .ok()
        .flatten()
        .is_some_and(|j| j.status == Status::Idle && !(j.inbox.is_empty() && j.alarms.is_empty())))
}

/// Begleitet „Mein Produkt“ dieses Projekt?
pub fn exists(app: &AppHandle, project: &Path) -> bool {
    store(app).is_ok_and(|s| s.get(project).is_ok_and(|j| j.is_some()))
}

/// Wege, die den Menschen brauchen, für den Posteingang.
pub fn waiting(app: &AppHandle) -> Vec<Item> {
    let running = app.state::<Arc<Journeys>>();
    store(app)
        .and_then(|s| s.list().map_err(|e| e.to_string()))
        .unwrap_or_default()
        .iter()
        .filter(|j| !running.is_running(&j.project))
        .filter_map(sources::journey)
        .collect()
}

/// Setzt Wege von selbst fort: nach einem Neustart, nach Wartezeiten und zur
/// täglichen Pflege.
pub fn start_scheduler(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        loop {
            let handle = app.clone();
            let _ = blocking(move || {
                resume_due(&handle);
                Ok::<_, String>(())
            })
            .await;
            tokio::time::sleep(TICK).await;
        }
    });
}

/// Steht außer der täglichen Pflege nichts an?
fn only_care(journey: &Journey) -> bool {
    journey.stage == Stage::Live
        && journey.wishes.is_empty()
        && journey.inbox.is_empty()
        && !journey.asked_to_mend()
        && journey.overhaul.wanted.is_none()
}

/// Wer gerade im Projekt arbeitet und deshalb zuerst fertig werden muss.
fn obstacle(app: &AppHandle, project: &Path) -> Option<&'static str> {
    app.state::<Arc<Agents>>().obstacle(project, Use::Alone)
}

/// Arbeitet hier gerade jemand am Produkt?
pub(super) fn at_work(app: &AppHandle, project: &Path) -> bool {
    app.state::<Arc<Journeys>>().is_running(project)
}

/// Kommt die Pflege hier von selbst dran?
pub(super) fn cares_alone(app: &AppHandle, journey: &Journey) -> bool {
    !super::autopilot::paused(app)
        && super::logins::barred(app, journey.harness, &journey.project)
            .is_ok_and(|no| no.is_none())
}

/// Im Netz fiel eine Lücke auf: Die Pflege soll nicht bis morgen warten (ADR-0162).
pub(super) fn hasten_care(app: &AppHandle, project: &Path) -> Result<(), String> {
    if at_work(app, project) {
        return Ok(());
    }
    edit(&store(app)?, project, |j| j.hasten_care(now()))
}

/// Pflegt das Produkt jetzt, weil der Mensch darum bittet.
pub(super) fn care_now(app: &AppHandle, project: &Path) -> Result<(), String> {
    change_now(app, project, true, |store, project| {
        if edit(store, project, |j| j.care_now(now()))? {
            Ok(())
        } else {
            Err("Das geht erst, wenn an deinem Produkt nichts anderes ansteht.".into())
        }
    })
}

/// Trägt ein, was das fertige Produkt gerade an Fehlern meldet, wenn DEVwerft sie
/// ohne Nachfrage reparieren darf (ADR-0150).
fn notice_faults(app: &AppHandle, journey: &mut Journey) -> Result<(), String> {
    if !journey.mends
        || !devwerft_core::journey::open_for_ideas(journey)
        || app.state::<Arc<Journeys>>().is_running(&journey.project)
    {
        return Ok(());
    }
    let faults = super::uptime::faults(app, &journey.project)?;
    if faults.is_empty() || !journey.would_mend(&faults, now()) {
        return Ok(());
    }
    *journey = edit(&store(app)?, &journey.project, |j| {
        j.alarmed(&faults, false, now());
        j.clone()
    })?;
    Ok(())
}

fn resume_due(app: &AppHandle) {
    let Ok(all) = store(app).and_then(|s| s.list().map_err(|e| e.to_string())) else {
        return;
    };
    let resting = super::autopilot::paused(app);
    for mut journey in all {
        if !resting && let Err(err) = notice_faults(app, &mut journey) {
            diagnostics::fault("Fehler im Betrieb nicht übernommen", err);
        }
        if journey.clone().oversleep(now()) {
            // Der Mensch kann inzwischen schneller gewesen sein, deshalb zählt der
            // gespeicherte Stand.
            let asked = store(app).and_then(|s| edit(&s, &journey.project, |j| j.oversleep(now())));
            match asked {
                Ok(_) => changed(app, &journey.project),
                Err(err) => diagnostics::fault("Vorgemerkter Bau nicht nachgefragt", err),
            }
            continue;
        }
        let care_only = only_care(&journey);
        if !should_run(&journey, now())
            || (care_only && resting)
            // Ohne Anstehendes soll das fertige Produkt nicht täglich melden,
            // dass die Anmeldung keine Pflege von selbst erlaubt (ADR-0081).
            || (care_only
                && !super::logins::barred(app, journey.harness, &journey.project)
                    .is_ok_and(|no| no.is_none()))
        {
            continue;
        }
        // Arbeitet dort noch jemand, geht es beim nächsten Mal los.
        if obstacle(app, &journey.project).is_none() {
            launch(app, &journey.project, Watch::Alone);
        }
    }
}

/// Ändert einen ruhenden Weg und liefert die neue Ansicht.
async fn change<T: Send + 'static>(
    app: AppHandle,
    project: PathBuf,
    start: bool,
    work: impl FnOnce(&JourneyStore, &Path) -> Result<T, String> + Send + 'static,
) -> Result<Option<JourneyView>, String> {
    blocking(move || {
        change_now(&app, &project, start, work)?;
        view(&app, &project)
    })
    .await
}

fn change_now<T>(
    app: &AppHandle,
    project: &Path,
    start: bool,
    work: impl FnOnce(&JourneyStore, &Path) -> Result<T, String>,
) -> Result<(), String> {
    if start {
        // Erst belegen: Ist kein Platz, bleibt alles, wie es war.
        let slot = reserve_way(app, project)?;
        work(&store(app)?, project)?;
        go(slot, Watch::Present);
    } else {
        if app.state::<Arc<Journeys>>().is_running(project) {
            return Err(BUSY.to_string());
        }
        work(&store(app)?, project)?;
    }
    changed(app, project);
    Ok(())
}

fn edit<T>(
    store: &JourneyStore,
    project: &Path,
    work: impl FnOnce(&mut Journey) -> T,
) -> Result<T, String> {
    store.update(project, work).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn journey_get(app: AppHandle, project: PathBuf) -> Result<Option<JourneyView>, String> {
    blocking(move || view(&app, &project)).await
}

/// Installierte Agenten, die den Weg gehen können, der empfohlene zuerst.
#[tauri::command]
pub async fn journey_agents() -> Result<Vec<HarnessKind>, String> {
    blocking(|| Ok::<_, String>(capable())).await
}

fn capable() -> Vec<HarnessKind> {
    detect(&devwerft_core::ecc::SystemRunner)
        .into_iter()
        .filter(|i| i.installed && fits(i.autonomy))
        .map(|i| i.kind)
        .collect()
}

/// Ein Agent, der für den eigenen einspringen könnte (ADR-0120).
#[derive(Debug, Serialize)]
pub struct StandIn {
    kind: HarnessKind,
    /// Kostet er anders als der eigene, soll das vor dem Klick dastehen.
    billing: Billing,
    /// Mit seiner Anmeldung arbeitet er auch, wenn niemand dabei ist.
    alone: bool,
}

#[tauri::command]
pub async fn journey_stand_ins(app: AppHandle, project: PathBuf) -> Result<Vec<StandIn>, String> {
    blocking(move || {
        let own = known(&app, &project)?.harness;
        let others = capable().into_iter().filter(|kind| *kind != own);
        Ok::<_, String>(
            others
                .map(|kind| StandIn {
                    kind,
                    billing: super::logins::login(&app, kind, &project)
                        .map_or(Billing::Unknown, Billing::from),
                    alone: super::logins::barred(&app, kind, &project).is_ok_and(|no| no.is_none()),
                })
                .collect(),
        )
    })
    .await
}

/// Planen geht nur lesend, bauen ohne beliebige Befehle.
pub fn fits(levels: &[Autonomy]) -> bool {
    levels.contains(&Autonomy::ReadOnly) && levels.contains(&Autonomy::Careful)
}

fn able(kind: HarnessKind) -> Result<(), String> {
    if fits(kind.autonomy_levels()) {
        return Ok(());
    }
    Err(format!(
        "{} kann nicht unbeaufsichtigt und zugleich eingeschränkt arbeiten. Wähle einen anderen Agenten.",
        kind.label()
    ))
}

/// Übernimmt die Dateien eines Entwurfs ins Produkt und nennt sie im Text. So
/// weiß der Agent auch später, welche zu welchem Wunsch gehört.
fn with_files(
    app: &AppHandle,
    project: &Path,
    text: String,
    chosen: Option<Selection>,
    english: bool,
) -> Result<String, String> {
    let Some(chosen) = chosen.filter(|c| !c.files.is_empty()) else {
        return Ok(text);
    };
    let names = super::attachments::store(app)?
        .hand_over(&chosen, &set_for_project(project))
        .map_err(|e| e.to_string())?;
    Ok(mention(&text, &names, english))
}

/// Ob der Weg auf Englisch läuft. Fehler, wenn es ihn nicht gibt.
fn english(store: &JourneyStore, project: &Path) -> Result<bool, String> {
    edit(store, project, |j| j.language == "en")
}

#[tauri::command]
pub async fn journey_start(
    app: AppHandle,
    mut request: NewJourney,
    attachments: Option<Selection>,
    taste: Vec<String>,
) -> Result<Option<JourneyView>, String> {
    if !request.project.is_dir() {
        return Err(format!(
            "Der Projektordner existiert nicht: {}",
            request.project.display()
        ));
    }
    able(request.harness)?;
    if let Some(helper) = request.helper {
        able(helper)?;
    }
    let project = request.project.clone();
    let handle = app.clone();
    change(app, project, true, move |store, project| {
        if store.get(project).map_err(|e| e.to_string())?.is_some() {
            return Err("Für dieses Projekt läuft der Weg schon.".into());
        }
        // Was es schon gibt, braucht keine Idee (ADR-0127).
        let found = takeover::taken(project);
        if found.is_none() && request.idea.trim().is_empty() {
            return Err("Beschreibe zuerst, was entstehen soll.".into());
        }
        let base = prepare(project)?;
        let english = request.language == "en";
        request.idea = with_files(&handle, project, request.idea, attachments, english)?;
        // Übernommenes ist schon gestaltet, Vorlieben gelten nur für Neues.
        let journey = match found {
            Some(found) => Journey::take_over(request, found, &base, now()),
            None => {
                let mut journey = Journey::new(request, &base, now());
                journey.taste = super::taste::store(&handle)?
                    .chosen(&taste)
                    .map_err(|e| e.to_string())?;
                journey
            }
        };
        store.put(&journey).map_err(|e| e.to_string())
    })
    .await
}

/// Bestätigt das Produktbild samt gewählten Antworten und Funktionen.
#[tauri::command]
pub async fn journey_confirm(
    app: AppHandle,
    project: PathBuf,
    picture: ProductPicture,
    limit: Option<Limit>,
    tonight: Option<TimeOfDay>,
) -> Result<Option<JourneyView>, String> {
    if picture.features.is_empty() {
        return Err("Lass mindestens eine Funktion übrig.".into());
    }
    let limit = limit.map(Limit::check).transpose()?;
    let handle = app.clone();
    change(app, project, tonight.is_none(), move |store, project| {
        match tonight {
            None => confirm(store, project, |_| Ok(picture))?,
            Some(at) => {
                may_begin_alone(&handle, project)?;
                super::history::within_budget(&handle, project)?;
                confirm_by(store, project, |j, _| {
                    j.confirm_for(picture, at, now(), &chrono::Local)
                })?;
            }
        }
        set_limit(store, project, limit)
    })
    .await
}

/// Merkt einen ruhenden Bau für eine Uhrzeit vor (ADR-0149).
#[tauri::command]
pub async fn journey_tonight(
    app: AppHandle,
    project: PathBuf,
    at: TimeOfDay,
) -> Result<Option<JourneyView>, String> {
    let handle = app.clone();
    change(app, project, false, move |store, project| {
        may_begin_alone(&handle, project)?;
        edit(store, project, |j| j.plan_start(at, now(), &chrono::Local))?
    })
    .await
}

/// Setzt oder entfernt feste Arbeitszeiten (ADR-0149). Geht auch, während gebaut
/// wird, und gilt ab dem nächsten Schritt.
#[tauri::command]
pub async fn journey_hours(
    app: AppHandle,
    project: PathBuf,
    hours: Option<Hours>,
) -> Result<Option<JourneyView>, String> {
    let hours = hours.map(Hours::check).transpose()?;
    blocking(move || {
        if hours.is_some() {
            may_begin_alone(&app, &project)?;
        }
        edit(&store(&app)?, &project, |j| {
            j.set_hours(hours, now(), &chrono::Local)
        })?;
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}

fn set_limit(store: &JourneyStore, project: &Path, limit: Option<Limit>) -> Result<(), String> {
    edit(store, project, |j| {
        if let Some(tally) = &mut j.tally {
            tally.limit = limit;
        }
    })
}

/// Setzt, ändert oder entfernt die Grenze der ersten Fassung, auch während
/// gebaut wird.
#[tauri::command]
pub async fn journey_limit(
    app: AppHandle,
    project: PathBuf,
    limit: Option<Limit>,
) -> Result<Option<JourneyView>, String> {
    let limit = limit.map(Limit::check).transpose()?;
    blocking(move || {
        set_limit(&store(&app)?, &project, limit)?;
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}

/// Welche Grenze den Weg gerade aufhält: ein Monatsbudget oder die eigene.
#[tauri::command]
pub async fn journey_budget_check(
    app: AppHandle,
    project: PathBuf,
) -> Result<Option<BudgetBlock>, String> {
    if let Some(block) =
        super::history::usage_budget_check(app.clone(), Some(project.clone())).await?
    {
        return Ok(Some(block));
    }
    blocking(move || match within_limit(&app, &project) {
        Ok(()) => Ok(None),
        Err(BudgetStop::Exceeded(block)) => Ok(Some(block)),
        Err(stop) => Err(stop.to_string()),
    })
    .await
}

fn confirm(
    store: &JourneyStore,
    project: &Path,
    choose: impl FnOnce(&ProductPicture) -> Result<ProductPicture, String>,
) -> Result<(), String> {
    confirm_by(store, project, |j, picture| {
        j.confirm(choose(picture)?, now());
        Ok(())
    })
}

fn confirm_by(
    store: &JourneyStore,
    project: &Path,
    work: impl FnOnce(&mut Journey, &ProductPicture) -> Result<(), String>,
) -> Result<(), String> {
    edit(store, project, |j| match j.picture.clone() {
        Some(picture) if j.stage == Stage::Confirm => work(j, &picture),
        _ => Err("Hier gibt es nichts mehr zu bestätigen.".to_string()),
    })?
}

#[tauri::command]
pub async fn journey_revise(
    app: AppHandle,
    project: PathBuf,
    text: String,
    attachments: Option<Selection>,
) -> Result<Option<JourneyView>, String> {
    if text.trim().is_empty() {
        return Err("Schreib kurz, was anders sein soll.".into());
    }
    let handle = app.clone();
    change(app, project, true, move |store, project| {
        let english = english(store, project)?;
        let text = with_files(&handle, project, text, attachments, english)?;
        super::keys::refuse(&handle, project, &text)?;
        revise(store, project, &text)
    })
    .await
}

/// Schaltet eine Vorliebe für dieses Produkt ab. Das Bild entsteht danach neu.
#[tauri::command]
pub async fn journey_without(
    app: AppHandle,
    project: PathBuf,
    id: String,
) -> Result<Option<JourneyView>, String> {
    change(app, project, true, move |store, project| {
        edit(store, project, |j| j.without(&id))?
    })
    .await
}

fn revise(store: &JourneyStore, project: &Path, text: &str) -> Result<(), String> {
    edit(store, project, |j| {
        if j.stage != Stage::Confirm {
            return Err("Der Bau läuft schon. Äußere es als Wunsch.".to_string());
        }
        j.revise(text);
        Ok(())
    })?
}

/// Stellt auf die vorgeschlagene Hauptversion um oder verschiebt das um drei
/// Monate (ADR-0141).
#[tauri::command]
pub async fn journey_overhaul(
    app: AppHandle,
    project: PathBuf,
    yes: bool,
) -> Result<Option<JourneyView>, String> {
    change(app, project, yes, move |store, project| {
        if edit(store, project, |j| j.answer_overhaul(yes, now()))? {
            Ok(())
        } else {
            Err("Dieser Vorschlag gilt nicht mehr.".to_string())
        }
    })
    .await
}

/// Ein Wunsch geht immer, auch während gearbeitet wird.
#[tauri::command]
pub async fn journey_wish(
    app: AppHandle,
    project: PathBuf,
    text: String,
    attachments: Option<Selection>,
) -> Result<Option<JourneyView>, String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("Schreib kurz, was du dir wünschst.".into());
    }
    blocking(move || {
        let english = english(&store(&app)?, &project)?;
        let text = with_files(&app, &project, text, attachments, english)?;
        add_wish(&app, &project, text)
    })
    .await
}

/// Legt einen Wunsch in den Eingang. Ruht der Weg, geht es gleich los.
pub fn add_wish(
    app: &AppHandle,
    project: &Path,
    text: String,
) -> Result<Option<JourneyView>, String> {
    super::keys::refuse(app, project, &text)?;
    let idle = edit(&store(app)?, project, |j| {
        j.inbox.push(text);
        j.status == Status::Idle
    })?;
    if idle {
        launch(app, project, Watch::Present);
    }
    changed(app, project);
    view(app, project)
}

/// Bittet darum, diese Fehler aus dem Betrieb zu reparieren (ADR-0150). Geht
/// immer, auch während gearbeitet wird.
pub fn mend(app: &AppHandle, project: &Path, faults: Vec<Fault>) -> Result<(), String> {
    let idle = edit(&store(app)?, project, |j| {
        j.alarms.push(Alarm { at: now(), faults });
        let idle = j.status == Status::Idle;
        if idle {
            j.resume_now();
        }
        idle
    })?;
    if idle {
        launch(app, project, Watch::Present);
    }
    changed(app, project);
    Ok(())
}

/// Ob Fehler im Betrieb ohne Nachfrage repariert werden.
pub fn mend_alone(app: &AppHandle, project: &Path, alone: bool) -> Result<(), String> {
    if alone {
        may_begin_alone(app, project)?;
    }
    edit(&store(app)?, project, |j| j.mends = alone)?;
    changed(app, project);
    Ok(())
}

/// Wie es um diese Fehler steht. `None`, wenn „Mein Produkt“ das Projekt nicht
/// begleitet.
pub fn mending(app: &AppHandle, project: &Path, faults: &[Fault]) -> Option<RepairView> {
    let journey = store(app).ok()?.get(project).ok()??;
    let mut report = journey.mend_report(faults);
    if let Some(MendReport::Underway { waits }) = &mut report {
        // Ist die Automatik angehalten, beginnt gerade nichts von selbst.
        *waits |= super::autopilot::paused(app)
            && !journey.asked_to_mend()
            && !app.state::<Arc<Journeys>>().is_running(project);
    }
    Some(RepairView {
        alone: journey.mends,
        report,
    })
}

/// Sprache des Produkts (`de` oder `en`).
pub fn language(app: &AppHandle, project: &Path) -> Result<String, String> {
    edit(&store(app)?, project, |j| j.language.clone())
}

/// Eine kleine Änderung aus der Vorschau, ohne Agent (ADR-0071). Solange ist
/// das Projekt vergeben.
pub fn retouch(
    app: &AppHandle,
    project: &Path,
    change: &Retouch,
    label: &str,
) -> Result<Option<JourneyView>, String> {
    let slot = reserve_briefly(app, project)?;
    let store = store(app)?;
    let mut journey = store
        .get(project)
        .map_err(|e| e.to_string())?
        .ok_or(NO_JOURNEY)?;
    devwerft_core::journey::retouch(&mut journey, change, label, now())?;
    store.sync(&mut journey).map_err(|e| e.to_string())?;
    drop(slot);
    view(app, project)
}

#[tauri::command]
pub async fn journey_pause(
    app: AppHandle,
    project: PathBuf,
    journeys: State<'_, Arc<Journeys>>,
) -> Result<Option<JourneyView>, String> {
    if journeys.stop(&project) {
        return blocking(move || view(&app, &project)).await;
    }
    change(app, project, false, pause).await
}

fn pause(store: &JourneyStore, project: &Path) -> Result<(), String> {
    edit(store, project, |j| {
        j.status = Status::Paused;
        j.note(now(), LogKind::Paused, "");
    })
}

#[tauri::command]
pub async fn journey_resume(
    app: AppHandle,
    project: PathBuf,
) -> Result<Option<JourneyView>, String> {
    change(app, project, true, |store, project| {
        edit(store, project, Journey::resume_now)
    })
    .await
}

fn stuck(journey: &Journey) -> Vec<String> {
    match journey.needs() {
        Some(Need::Stuck { tasks }) => tasks.iter().map(|t| t.id.clone()).collect(),
        _ => Vec::new(),
    }
}

/// Gescheiterte Schritte noch einmal angehen: mit gewählten Vorschlägen, einem
/// Tipp oder einem anderen Agenten, der nur diese Schritte übernimmt.
#[tauri::command]
pub async fn journey_retry(
    app: AppHandle,
    project: PathBuf,
    hint: String,
    ways: BTreeMap<String, usize>,
    by: Option<HarnessKind>,
) -> Result<Option<JourneyView>, String> {
    let handle = app.clone();
    change(app, project, true, move |store, project| {
        super::keys::refuse(&handle, project, &hint)?;
        if let Some(kind) = by {
            able(kind)?;
            let hooks = edit(store, project, |j| j.hooks)?;
            ensure_ready(kind, project, hooks, || {})?;
        }
        retry(store, project, &hint, &ways, by)
    })
    .await
}

fn retry(
    store: &JourneyStore,
    project: &Path,
    hint: &str,
    ways: &BTreeMap<String, usize>,
    by: Option<HarnessKind>,
) -> Result<(), String> {
    let ids = edit(store, project, |j| stuck(j))?;
    for id in &ids {
        unpark(project, id)?;
    }
    edit(store, project, |j| j.retry(&ids, hint, ways, by))
}

/// Welcher Agent ohne Nachfrage übernehmen darf, wenn der eigene hängt oder an
/// seiner Nutzungsgrenze steht. Geht auch, während gebaut wird, und gilt ab dem
/// nächsten Schritt. Wartet der Weg gerade auf das Kontingent, baut er weiter.
#[tauri::command]
pub async fn journey_helper(
    app: AppHandle,
    project: PathBuf,
    helper: Option<HarnessKind>,
) -> Result<Option<JourneyView>, String> {
    helper.map_or(Ok(()), able)?;
    blocking(move || {
        let journey = known(&app, &project)?;
        let running = app.state::<Arc<Journeys>>().is_running(&project);
        let waits = matches!(
            journey.status,
            Status::Waiting {
                reason: WaitReason::Limit,
                ..
            }
        );
        let allow = |store: &JourneyStore, project: &Path| {
            edit(store, project, |j| j.cover_with(helper, now()))
        };
        match helper.filter(|kind| waits && !running && *kind != journey.harness) {
            Some(kind) => change_now(&app, &project, true, |store, project| {
                ensure_ready(kind, project, journey.hooks, || {})?;
                allow(store, project)
            })?,
            None if running => edit(&store(&app)?, &project, |j| j.helper = helper)?,
            None => {
                allow(&store(&app)?, &project)?;
            }
        }
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}

/// Ob einfache Schritte ein kleineres Modell macht (ADR-0137). Geht auch,
/// während gebaut wird, und gilt ab dem nächsten Schritt.
#[tauri::command]
pub async fn journey_thrift(
    app: AppHandle,
    project: PathBuf,
    thrift: Thrift,
) -> Result<Option<JourneyView>, String> {
    blocking(move || {
        edit(&store(&app)?, &project, |j| j.choose(thrift))?;
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}

/// Hält Dateien mit Zugangsdaten aus den gesicherten Ständen heraus und macht weiter.
#[tauri::command]
pub async fn journey_keep_local(
    app: AppHandle,
    project: PathBuf,
) -> Result<Option<JourneyView>, String> {
    change(app, project, true, |store, project| {
        let files = edit(store, project, |j| match j.needs() {
            Some(Need::Secrets { files }) => files.clone(),
            _ => Vec::new(),
        })?;
        keep_local(project, &files)?;
        edit(store, project, Journey::resume)
    })
    .await
}

/// Gescheiterte Schritte weglassen.
#[tauri::command]
pub async fn journey_skip(app: AppHandle, project: PathBuf) -> Result<Option<JourneyView>, String> {
    change(app, project, true, skip).await
}

fn skip(store: &JourneyStore, project: &Path) -> Result<(), String> {
    let ids = edit(store, project, |j| stuck(j))?;
    let today = chrono::Local::now().date_naive();
    for id in &ids {
        drop_task(project, id, today)?;
    }
    edit(store, project, |j| {
        j.note(now(), LogKind::TaskSkipped, ids.join(", "));
        j.resume();
    })
}

/// „Mein Produkt“ für das Handy (ADR-0078), in der Form von [`JourneyView`]
/// ohne alles, was dort niemand braucht.
pub fn from_afar(app: &AppHandle, project: &Path) -> Result<serde_json::Value, String> {
    let view = view(app, project)?.ok_or(NO_JOURNEY)?;
    let mark = match view.journey.needs() {
        Some(Need::Confirm) => view.journey.picture.as_ref().map(ProductPicture::mark),
        _ => None,
    };
    Ok(serde_json::json!({
        "journey": view.journey.from_afar(),
        "running": view.running,
        "live": { "task": view.live.task, "phase": view.live.phase, "tool": view.live.tool, "detail": "" },
        "steps": view.steps,
        "seen": mark,
        "effort": view.effort,
        // Ältere Handys übergehen das (ADR-0144).
        "uptime": super::uptime::view(app, project).ok(),
    }))
}

/// Beginnt ein neues Produkt mit einer Idee vom Handy (ADR-0126). Es malt nur das
/// Bild und wartet dann auf eine Antwort.
pub fn begin_from_afar(app: &AppHandle, idea: &Idea) -> Result<Begun, String> {
    let journeys = store(app)?;
    let file = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("vom-handy.json");
    let outset = Outset {
        file: &file,
        parent: &super::link::new_products(app)?,
        projects: &super::projects::registry(app)?,
        journeys: &journeys,
        attachments: &super::attachments::store(app)?,
    };
    let begun = outset.begin(idea, now(), || {
        // Wie beim letzten Produkt, samt der Zustimmung zu Prüfungen im Hintergrund.
        let last = journeys.list().map_err(|e| e.to_string())?;
        let last = last.into_iter().max_by_key(|j| j.created);
        let agent = super::toolbox::builder(app, last.as_ref().map(|j| j.harness))
            .ok_or("Am Rechner ist noch kein Agent bereit, der Produkte bauen kann. Öffne dort „Mein Produkt“ und richte einen ein.")?;
        Ok((agent, last.is_some_and(|j| j.hooks)))
    })?;
    if let Begun::There {
        project,
        fresh: true,
    } = &begun
    {
        // Am Handy lässt sich nichts abwählen, das Bild am Rechner bietet es an.
        match super::taste::store(app)?.list() {
            Ok(likings) => edit(&journeys, &project.path, |j| j.taste = likings)?,
            Err(err) => diagnostics::fault("Vorlieben nicht übernommen", err),
        }
        // Die Projektliste am Rechner zeigt es gleich.
        let _ = app.emit("projects-changed", ());
        launch(app, &project.path, Watch::Present);
        changed(app, &project.path);
    }
    Ok(begun)
}

/// Der Agent und Frage Nummer `nr` zum Bild `seen`, um sie erklären zu lassen.
pub fn question_from_afar(
    app: &AppHandle,
    project: &Path,
    seen: &str,
    nr: usize,
) -> Result<(HarnessKind, Choice), String> {
    let journey = known(app, project)?;
    let picture = match journey.needs() {
        Some(Need::Confirm) => journey.picture.as_ref(),
        _ => None,
    };
    let picture = picture.ok_or("Diese Anfrage ist schon beantwortet oder nicht mehr offen.")?;
    Ok((journey.harness, picture.question(seen, nr)?))
}

/// Eine Entscheidung vom Handy. Gebaut wird danach wie immer: vorsichtig und
/// innerhalb des Budgets.
pub fn step_from_afar(app: &AppHandle, project: &Path, step: ProductStep) -> Result<(), String> {
    match step {
        ProductStep::Confirm {
            seen,
            keep,
            answers,
        } => change_now(app, project, true, |store, project| {
            confirm(store, project, |p| p.choose(&seen, &keep, &answers))
        }),
        ProductStep::Revise { text } => {
            let text = said(&text)?;
            super::keys::refuse(app, project, text)?;
            change_now(app, project, true, |store, project| {
                revise(store, project, text)
            })
        }
        ProductStep::Wish { text } => {
            let text = said(&text)?.to_string();
            add_wish(app, project, text).map(drop)
        }
        ProductStep::Mend => super::uptime::repair(app, project),
        ProductStep::Retry { hint, ways } => change_now(app, project, true, |store, project| {
            known(app, project)?.is_stuck()?;
            super::keys::refuse(app, project, &hint)?;
            retry(store, project, &hint, &ways, None)
        }),
        ProductStep::Skip => change_now(app, project, true, |store, project| {
            known(app, project)?.is_stuck()?;
            skip(store, project)
        }),
        ProductStep::Continue => change_now(app, project, true, |store, project| {
            known(app, project)?.can_continue()?;
            edit(store, project, Journey::resume_now)
        }),
        ProductStep::Pause if app.state::<Arc<Journeys>>().stop(project) => Ok(()),
        ProductStep::Pause => change_now(app, project, false, pause),
    }
}

fn said(text: &str) -> Result<&str, String> {
    Some(text.trim())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "Schreib kurz, was anders sein soll.".into())
}

/// Was das Handy über ein begleitetes Projekt schon in der Übersicht zeigt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Accompanied {
    /// Es wartet auf eine Entscheidung.
    pub waits: bool,
    /// Dann geht es nach einer Nutzungsgrenze von selbst weiter.
    pub resumes: Option<i64>,
}

impl Accompanied {
    fn of(journey: &Journey, running: bool) -> Self {
        if running {
            return Self::default();
        }
        Self {
            waits: journey.needs().is_some(),
            resumes: match journey.status {
                Status::Waiting {
                    until,
                    reason: WaitReason::Limit,
                } => Some(until),
                _ => None,
            },
        }
    }
}

/// Alle begleiteten Projekte.
pub fn accompanied(app: &AppHandle) -> HashMap<PathBuf, Accompanied> {
    let running = app.state::<Arc<Journeys>>();
    store(app)
        .and_then(|s| s.list().map_err(|e| e.to_string()))
        .unwrap_or_default()
        .into_iter()
        .map(|j| {
            let state = Accompanied::of(&j, running.is_running(&j.project));
            (j.project, state)
        })
        .collect()
}

/// Kopien der Produktdaten. Agenten sehen diesen Ordner nie (ADR-0069).
pub(super) fn vault(app: &AppHandle, project: &Path) -> Result<Vault, String> {
    app.path()
        .app_data_dir()
        .map(|dir| Vault::new(&dir.join("produktdaten"), project))
        .map_err(|e| e.to_string())
}

pub(super) fn known(app: &AppHandle, project: &Path) -> Result<Journey, String> {
    store(app)?
        .get(project)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| NO_JOURNEY.to_string())
}

/// Was beim Zurückgehen mit Schritten und Daten geschähe. Ändert nichts.
#[tauri::command]
pub async fn journey_outlook(
    app: AppHandle,
    project: PathBuf,
    commit: String,
) -> Result<Outlook, String> {
    blocking(move || outlook(&known(&app, &project)?, &commit, &vault(&app, &project)?)).await
}

/// Zurück zu einem gesicherten Stand mit Code, Daten und Plan (ADR-0069).
#[tauri::command]
pub async fn journey_restore(
    app: AppHandle,
    project: PathBuf,
    trip: Trip,
) -> Result<Option<JourneyView>, String> {
    blocking(move || {
        let slot = reserve_briefly(&app, &project)?;
        let mut journey = known(&app, &project)?;
        let today = chrono::Local::now().date_naive();
        travel(&mut journey, &trip, &vault(&app, &project)?, today, now())?;
        store(&app)?.sync(&mut journey).map_err(|e| e.to_string())?;
        drop(slot);
        view(&app, &project)
    })
    .await
}

/// Benennt oder merkt einen Stand (ADR-0130). Geht auch, während gebaut wird.
#[tauri::command]
pub async fn journey_remember(
    app: AppHandle,
    project: PathBuf,
    mark: Mark,
) -> Result<Option<JourneyView>, String> {
    blocking(move || {
        remember(&store(&app)?, &project, &mark, &vault(&app, &project)?)?;
        changed(&app, &project);
        view(&app, &project)
    })
    .await
}

/// Woran sich Stände erkennen lassen, je Commit.
#[derive(Debug, Clone, Serialize)]
pub struct StateSigns {
    /// Zu diesen gibt es ein Startbild.
    pub pictures: Vec<String>,
    /// Veröffentlicht, mit der Zeit.
    pub published: BTreeMap<String, i64>,
    /// Dieser Stand ist gerade online.
    pub online: Option<String>,
}

#[tauri::command]
pub async fn journey_states(app: AppHandle, project: PathBuf) -> Result<StateSigns, String> {
    blocking(move || {
        let journey = known(&app, &project)?;
        let (releases, online) = super::publish::releases(&app, &project)?;
        let latest = releases.get(..1).filter(|_| online).unwrap_or_default();
        Ok::<_, String>(StateSigns {
            pictures: vault(&app, &project)?.album().list(),
            online: published(&journey, latest).into_keys().next(),
            published: published(&journey, &releases),
        })
    })
    .await
}

/// Das Startbild eines Stands als `data:`-Adresse.
#[tauri::command]
pub async fn journey_state_picture(
    app: AppHandle,
    project: PathBuf,
    commit: String,
) -> Result<String, String> {
    blocking(move || {
        let file = vault(&app, &project)?.album().find(&commit);
        data_url(&file.ok_or("Dieses Bild gibt es nicht mehr.")?)
    })
    .await
}

fn data_url(file: &Path) -> Result<String, String> {
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Öffnet ein Produkt, das nur aus einer Seite besteht, im Browser. `false`,
/// wenn es keine solche Seite gibt.
#[tauri::command]
pub async fn journey_open_page(project: PathBuf) -> Result<bool, String> {
    let Some(page) = ["index.html", "public/index.html", "dist/index.html"]
        .into_iter()
        .map(|file| project.join(file))
        .find(|file| file.is_file())
    else {
        return Ok(false);
    };
    blocking(move || browse::path(&page)).await.map(|()| true)
}

/// Hier liegt ein nachgeladener Browser für den Probelauf (ADR-0063).
pub fn browser_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|dir| dir.join("browser"))
        .map_err(|e| e.to_string())
}

/// Prüft das fertige Produkt noch einmal und führt es im Browser vor.
#[tauri::command]
pub async fn journey_show(app: AppHandle, project: PathBuf) -> Result<Option<JourneyView>, String> {
    change(app, project, true, |store, project| {
        if edit(store, project, Journey::show_again)? {
            Ok(())
        } else {
            Err("Vorführen geht erst, wenn das Produkt fertig ist.".into())
        }
    })
    .await
}

/// Ein Bild des letzten Probelaufs als `data:`-Adresse.
#[tauri::command]
pub async fn journey_picture(project: PathBuf, name: String) -> Result<String, String> {
    blocking(move || {
        let file = picture_file(&project, &name).ok_or("Dieses Bild gibt es nicht mehr.")?;
        data_url(&file)
    })
    .await
}

/// Gibt es auf diesem Rechner einen Browser für den Probelauf?
#[tauri::command]
pub async fn journey_browser(app: AppHandle) -> Result<bool, String> {
    blocking(move || Ok::<_, String>(!find_browser(Some(&browser_dir(&app)?)).is_empty())).await
}

/// Lädt einen Browser ohne Fenster nach. Nur auf Klick, rund 100 MB.
#[tauri::command]
pub async fn journey_fetch_browser(app: AppHandle) -> Result<(), String> {
    static BUSY: Mutex<()> = Mutex::new(());
    blocking(move || {
        let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        fetch(&browser_dir(&app)?, &WebSource)
            .map(drop)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Macht aus einem fertigen Produkt ein zweites (ADR-0145) und wählt es. `wish`
/// sagt, was dort anders sein soll, und darf leer sein.
#[tauri::command]
pub async fn journey_copy(
    app: AppHandle,
    project: PathBuf,
    name: String,
    wish: String,
) -> Result<ProjectEntry, String> {
    blocking(move || {
        super::keys::refuse(&app, &project, &wish)?;
        let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
        let copying = Copying {
            projects: &super::projects::registry(&app)?,
            journeys: &store(&app)?,
            attachments: &super::attachments::store(&app)?,
            publications: &super::publish::store(&app)?,
            vaults: &data.join("produktdaten"),
        };
        let made = copying
            .make(&project, &name, &wish, now())
            .map_err(|e| e.to_string())?;
        launch(&app, &made.path, Watch::Present);
        changed(&app, &made.path);
        Ok::<_, String>(made)
    })
    .await
}

/// Beendet die Begleitung. Das Produkt selbst bleibt, wie es ist.
#[tauri::command]
pub async fn journey_remove(app: AppHandle, project: PathBuf) -> Result<(), String> {
    let handle = app.clone();
    change(app, project, false, move |store, project| {
        super::keys::store(&handle)?
            .forget_all(project)
            .map_err(|e| e.to_string())?;
        store.remove(project).map_err(|e| e.to_string())?;
        // Ohne Weg gibt es keine gemerkten Stände mehr, für die etwas bleiben muss.
        if let Err(err) = vault(&handle, project)?.hold(&[]) {
            diagnostics::fault("Datenkopien nicht freigegeben", err);
        }
        super::attachments::forget(&handle, Some(set_for_project(project)));
        if let Ok(draft) = super::resume::product_draft(&handle, project) {
            // Fehlt meist, dann ist nichts zu tun.
            let _ = std::fs::remove_file(draft);
        }
        Ok(())
    })
    .await
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::harness::autonomy_levels;

    #[test]
    fn ein_projekt_wird_nie_doppelt_bearbeitet() {
        let journeys = Journeys::default();
        let project = Path::new("/p");
        let cancel = journeys.begin(project).unwrap();
        assert!(journeys.begin(project).is_none());
        assert!(journeys.stop(project));
        assert!(cancel.load(Ordering::Relaxed));
        let live = journeys
            .update(project, |l| l.tool = "Read".into())
            .unwrap();
        assert_eq!(live.tool, "Read");
        journeys.lock().remove(project);
        assert!(!journeys.stop(project));
        assert!(journeys.update(project, |_| ()).is_none());
    }

    #[test]
    fn die_uebersicht_am_handy_kennt_grenze_und_entscheidung() {
        let request = serde_json::json!({
            "project": "/p", "name": "Zähler", "idea": "Zählen",
            "harness": "claude", "language": "de", "hooks": false,
        });
        let mut journey = Journey::new(serde_json::from_value(request).unwrap(), "main", 1);
        let waiting = |reason| Status::Waiting { until: 100, reason };
        journey.status = waiting(WaitReason::Limit);
        assert_eq!(Accompanied::of(&journey, false).resumes, Some(100));
        assert_eq!(Accompanied::of(&journey, true), Accompanied::default());
        journey.status = waiting(WaitReason::Network);
        assert_eq!(Accompanied::of(&journey, false), Accompanied::default());
        journey.status = Status::NeedsYou {
            need: Need::Confirm,
        };
        assert!(Accompanied::of(&journey, false).waits);
    }

    #[test]
    fn nur_agenten_mit_engen_grenzen() {
        let kimi = |version| autonomy_levels(HarnessKind::Kimi, Some(version));
        assert!(fits(kimi("2.11.0")));
        // Hier hielte „Nur lesen“ nicht (ADR-0082).
        assert!(!fits(kimi("2.10.2")));
    }
}
