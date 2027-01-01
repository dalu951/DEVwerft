//! Geführter Feature-Ablauf (ADR-0012). Läuft in einem eigenen Thread und
//! meldet Fortschritt über einen Kanal an die Oberfläche. Jeder Ablauf mit
//! Verlaufs-ID landet im Verlauf (ADR-0024), die Oberfläche kann sich nach
//! einem Ansichtswechsel wieder anhängen.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::attachments::Attached;
use devwerft_core::care::{Cooldown, PackageGate};
use devwerft_core::checkpoint::Checkpoints;
use devwerft_core::diagnostics;
use devwerft_core::flow::{
    Delivery, Flow, FlowEvent, FlowLimits, FlowRequest, ForgeDelivery, GitWorkspace, HarnessAgent,
    Journal, LinkedIssue, Phase, PhaseState, Progress, Prover, RoadmapTask, SystemChecker,
    TaskTracker,
};
use devwerft_core::forge::{AccountStore, PoliteClient, UreqClient, client_for};
use devwerft_core::harness::{Autonomy, Tokens};
use devwerft_core::history::{
    BudgetRule, FlowRecord, FlowStore, FlowSummary, Kind, Meter, PRODUCT_RUN, Summary, is_valid_id,
};
use devwerft_core::inbox::Place;
use devwerft_core::journey::PatientRunner;
use devwerft_core::logins::Watch;
use devwerft_core::models::HarnessEnv;
use devwerft_core::project::Use;
use devwerft_core::sandbox;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::archive::archive;
use super::blocking;
use super::care::remote_account;
use super::forge::{Keyring, accounts_file};
use super::history::{now, recent};
use super::projects::{Agents, Claim};
use super::proof::FlowProver;
use super::sessions::ensure_ready;

/// Laufende Abläufe mit ihrem Anhalte-Schalter.
#[derive(Default)]
pub struct Flows {
    running: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    /// Abläufe mit Verlauf, die gerade laufen, nach Verlaufs-ID.
    live: Mutex<HashMap<String, Arc<Mutex<LiveFlow>>>>,
}

/// Ein laufender Ablauf mit Verlauf: der Stand und wohin Meldungen gehen.
struct LiveFlow {
    record: FlowRecord,
    channel: Channel<FlowEvent>,
    /// ID für `flow_stop`.
    flow: u64,
}

impl Flows {
    /// Verlaufs-IDs der Abläufe, die gerade laufen.
    pub fn live_ids(&self) -> Vec<String> {
        self.live
            .lock()
            .map(|live| live.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Setzt den Anhalte-Schalter eines laufenden Ablaufs. Gibt `true` zurück,
    /// wenn der Ablauf gefunden wurde.
    pub fn stop_by_id(&self, id: u64) -> bool {
        if let Ok(running) = self.running.lock()
            && let Some(cancel) = running.get(&id)
        {
            cancel.store(true, Ordering::Relaxed);
            return true;
        }
        false
    }
}

pub fn flows_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("flows"))
        .map_err(|err| err.to_string())
}

/// Wohin die Meldungen eines Ablaufs gehen: direkt an die Oberfläche, in den
/// Verlauf oder nur an den Mobile-Begleiter (`None`).
enum Sink {
    Direct(Channel<FlowEvent>),
    History {
        live: Arc<Mutex<LiveFlow>>,
        store: FlowStore,
    },
    None,
}

impl Sink {
    fn send(&self, event: FlowEvent) {
        // Im Verlauf bleibt der Ablauf am Laufen, bis der nächste Start ihn als
        // unterbrochen erkennt (ADR-0099).
        if sandbox::ending() {
            return;
        }
        match self {
            Sink::Direct(channel) => {
                let _ = channel.send(event);
            }
            Sink::History { live, store } => {
                // Unter derselben Sperre wie `flow_attach`, damit beim
                // Wiederanhängen keine Meldung verloren geht.
                let Ok(mut live) = live.lock() else { return };
                live.record.apply(&event, now());
                if FlowRecord::worth_saving(&event) {
                    save(store, &live.record);
                }
                let _ = live.channel.send(event);
            }
            Sink::None => {}
        }
    }

    /// Hält den Zwischenstand im Verlauf fest (ADR-0079).
    fn keep(&self, progress: &Progress) {
        if let Sink::History { live, store } = self
            && let Ok(mut live) = live.lock()
        {
            live.record.progress = Some(progress.clone());
            save(store, &live.record);
        }
    }

    /// Hält den Verbrauch im Verlauf fest.
    fn spent(&self, model: Option<String>, cost_usd: Option<f64>, tokens: Option<Tokens>) {
        if let Sink::History { live, .. } = self
            && let Ok(mut live) = live.lock()
        {
            live.record.spent(model, cost_usd, tokens);
        }
    }
}

struct Keeper<'a>(&'a Sink);

impl Journal for Keeper<'_> {
    fn keep(&mut self, progress: &Progress) {
        self.0.keep(progress);
    }
}

/// Der Eintrag des letzten Anlaufs dieser Produktaufgabe.
fn earlier(store: &FlowStore, request: &FlowRequest) -> Option<FlowRecord> {
    let last = store
        .list(&request.workdir, &[])
        .into_iter()
        .find(|s| s.id.starts_with(PRODUCT_RUN) && s.task == request.task)?;
    let mut record = store.load(&last.id).ok()?;
    record.reopen();
    Some(record)
}

/// Verlauf für einen Ablauf, den nicht `flow_start` steuert, sondern der Weg
/// zum Produkt (ADR-0039). Er erscheint wie jeder andere in „Sitzungen“ und auf
/// dem gekoppelten Handy und lässt sich von dort anhalten.
pub(crate) struct Recorder {
    app: AppHandle,
    id: u64,
    sink: Sink,
    /// Das Ergebnis wartet, bis der Verbrauch feststeht.
    finished: Option<FlowEvent>,
}

impl Recorder {
    pub(crate) fn start(
        app: &AppHandle,
        request: &FlowRequest,
        title: &str,
        resumed: bool,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let feed = app.state::<Arc<super::link::SessionFeed>>();
        let flows = app.state::<Flows>();
        let id = feed.next_id();
        let store = FlowStore::new(&flows_dir(app)?);
        // Der Agent zählt den Verbrauch einer fortgesetzten Aufgabe weiter.
        // In einem zweiten Eintrag stünde er doppelt.
        let earlier = resumed.then(|| earlier(&store, request)).flatten();
        let record = earlier.unwrap_or_else(|| {
            let history_id = format!("{PRODUCT_RUN}{}-{id}", now());
            let mut record = FlowRecord::new(&history_id, request, title, now());
            record.model = super::models::model_name(app, request.harness);
            record
        });
        let history_id = record.id.clone();
        save(&store, &record);
        let live = Arc::new(Mutex::new(LiveFlow {
            record,
            channel: Channel::new(|_| Ok(())),
            flow: id,
        }));
        flows
            .running
            .lock()
            .map_err(|e| e.to_string())?
            .insert(id, Arc::clone(cancel));
        flows
            .live
            .lock()
            .map_err(|e| e.to_string())?
            .insert(history_id.clone(), Arc::clone(&live));
        feed.started(
            id,
            title,
            super::link::FeedJob {
                project: request.workdir.clone(),
                place: Place::Flow,
                record: Some(history_id),
                part: true,
            },
        );
        Ok(Self {
            app: app.clone(),
            id,
            sink: Sink::History { live, store },
            finished: None,
        })
    }

    pub(crate) fn send(&mut self, event: FlowEvent) {
        if matches!(event, FlowEvent::Finished { .. }) {
            self.finished = Some(event);
        } else {
            self.publish(event);
        }
    }

    fn publish(&self, event: FlowEvent) {
        self.app
            .state::<Arc<super::link::SessionFeed>>()
            .publish_flow(self.id, &event);
        self.sink.send(event);
    }

    pub(crate) fn spent(
        &self,
        model: Option<String>,
        cost_usd: Option<f64>,
        tokens: Option<Tokens>,
    ) {
        self.sink.spent(model, cost_usd, tokens);
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if let Some(event) = self.finished.take() {
            self.publish(event);
        }
        let flows = self.app.state::<Flows>();
        if let Ok(mut running) = flows.running.lock() {
            running.remove(&self.id);
        }
        if let Sink::History { live, store } = &self.sink
            && let Ok(live) = live.lock()
        {
            save(store, &live.record);
            if let Ok(mut map) = flows.live.lock() {
                map.remove(&live.record.id);
            }
        }
    }
}

fn save(store: &FlowStore, record: &FlowRecord) {
    if let Err(err) = store.save(record) {
        diagnostics::fault("Verlauf nicht gespeichert", err);
    }
}

/// Der Verlauf, in dem ein Ablauf festgehalten wird.
enum Book {
    None,
    New {
        id: String,
        title: Option<String>,
    },
    /// Ein unterbrochener Ablauf geht weiter.
    Resumed(Box<FlowRecord>),
}

impl Book {
    fn id(&self) -> Option<&str> {
        match self {
            Book::None => None,
            Book::New { id, .. } => Some(id),
            Book::Resumed(record) => Some(&record.id),
        }
    }
}

// Jeder Parameter ist ein Feld des Aufrufs aus der Oberfläche.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn flow_start(
    app: AppHandle,
    request: FlowRequest,
    hooks: bool,
    on_event: Channel<FlowEvent>,
    history_id: Option<String>,
    title: Option<String>,
    over_budget: Option<bool>,
) -> Result<u64, String> {
    let book = match history_id {
        Some(id) => Book::New { id, title },
        None => Book::None,
    };
    let rule = super::history::rule(over_budget);
    begin(&app, request, hooks, on_event, book, rule, Watch::Present)
}

/// Setzt einen unterbrochenen Ablauf am letzten geprüften Stand fort. `autonomy`
/// gilt nur für diesen Lauf, sonst zählt die Stufe des Auftrags.
pub(super) fn resume(
    app: &AppHandle,
    id: &str,
    autonomy: Option<Autonomy>,
    hooks: bool,
    on_event: Channel<FlowEvent>,
    rule: BudgetRule,
    watch: Watch,
) -> Result<u64, String> {
    let record = FlowStore::new(&flows_dir(app)?)
        .load(id)
        .map_err(|e| e.to_string())?;
    if record.resumable().is_none() {
        return Err("Hier gibt es nichts fortzusetzen. Starte den Ablauf neu.".into());
    }
    let mut request = record.request();
    request.autonomy = autonomy.unwrap_or(request.autonomy);
    begin(
        app,
        request,
        hooks,
        on_event,
        Book::Resumed(Box::new(record)),
        rule,
        watch,
    )
}

struct FlowGuard {
    claim: Option<Claim>,
    app: AppHandle,
    id: u64,
    running: bool,
    history_id: Option<String>,
    live: Option<(Arc<Mutex<LiveFlow>>, FlowStore)>,
    feed: Option<Arc<super::link::SessionFeed>>,
}

impl FlowGuard {
    fn new(app: AppHandle, id: u64, claim: Claim) -> Self {
        Self {
            claim: Some(claim),
            app,
            id,
            running: false,
            history_id: None,
            live: None,
            feed: None,
        }
    }
}

impl Drop for FlowGuard {
    fn drop(&mut self) {
        drop(self.claim.take());
        let flows = self.app.state::<Flows>();
        if self.running
            && let Ok(mut running) = flows.running.lock()
        {
            running.remove(&self.id);
        }
        if let Some((live, store)) = &self.live
            && let Ok(live) = live.lock()
        {
            save(store, &live.record);
        }
        if let Some(hid) = &self.history_id
            && let Ok(mut map) = flows.live.lock()
        {
            map.remove(hid);
        }
        if let Some(feed) = &self.feed
            && !sandbox::ending()
        {
            feed.finish_if_running(self.id, false, "Der Lauf brach unerwartet ab.");
        }
    }
}

fn begin(
    app: &AppHandle,
    request: FlowRequest,
    hooks: bool,
    on_event: Channel<FlowEvent>,
    book: Book,
    rule: BudgetRule,
    watch: Watch,
) -> Result<u64, String> {
    let flows = app.state::<Flows>();
    if let Some(hid) = book.id() {
        if !is_valid_id(hid) {
            return Err("Ungültige Ablauf-ID.".into());
        }
        if flows.live_ids().iter().any(|id| id == hid) {
            return Err("Dieser Ablauf läuft schon.".into());
        }
    }
    if request.goal.trim().is_empty() && request.task.is_none() && request.issue.is_none() {
        return Err("Beschreibe zuerst, was entstehen soll.".into());
    }
    if !request.workdir.is_dir() {
        return Err(format!(
            "Der Projektordner existiert nicht: {}",
            request.workdir.display()
        ));
    }
    // Die Planung läuft nur lesend (ADR-0012). Wer das nicht kann, arbeitet in
    // der freien Sitzung.
    if !request.harness.supports(Autonomy::ReadOnly) {
        return Err(format!(
            "{} kann im Hintergrund nicht nur lesend planen. Nutze ihn in der freien Sitzung oder wähle einen anderen Agenten.",
            request.harness.label()
        ));
    }
    if !request.harness.supports(request.autonomy) {
        return Err(format!(
            "{} unterstützt diese Freiheitsstufe nicht.",
            request.harness.label()
        ));
    }
    let meter = super::history::meter(app, &request.workdir, request.harness, "flow", rule);
    meter.allow().map_err(|stop| stop.to_string())?;
    let attached = super::attachments::resolve(app, request.harness, request.attachments.as_ref())?;
    let accounts = accounts_file(app)?;
    // Eigenes Modell-Backend wie bei Sitzungen (ADR-0014).
    let mut env = super::models::session_env(app, request.harness, &request.workdir, watch)?;
    let profile_model = env.model.clone();
    // Geheime Werte der MCP-Server nur für diesen Agenten und dieses Projekt (ADR-0022).
    env.set.extend(super::mcp::session_secrets(
        app,
        request.harness,
        &request.workdir,
    ));
    let cancel = Arc::new(AtomicBool::new(false));
    let checks = super::checks::runner(app, &cancel);
    // Das gekoppelte Handy sieht Fortschritt und Ergebnis (ADR-0026).
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let id = feed.next_id();
    let issue_title = request
        .issue
        .as_ref()
        .map(|i| format!("#{}: {}", i.number, i.title));
    let task = request
        .task
        .clone()
        .or_else(|| issue_title.clone())
        .unwrap_or_else(|| request.goal.clone());
    // Alles Fehlbare vor dem Belegen und Registrieren erledigen.
    let cooldown = super::packages::cooldown(app);
    let flow_store = book
        .id()
        .is_some()
        .then(|| flows_dir(app).map(|dir| FlowStore::new(&dir)))
        .transpose()?;
    let stands = Some(super::checkpoints::store(app)?);
    let prover = prober(app, &request, id, &cancel)?;
    // Vor allem, was den Verlauf ändert: Ist der Ordner belegt, bleibt alles wie
    // es war.
    let claim = claim(app, id, &request, &task)?;
    let mut guard = FlowGuard::new(app.clone(), id, claim);

    let history = book.id().map(str::to_string);
    let from = match &book {
        Book::Resumed(record) => record.progress.clone(),
        _ => None,
    };
    let record = match book {
        Book::None => None,
        Book::New { id, title } => {
            let title = title
                .filter(|t| !t.trim().is_empty())
                .or_else(|| request.task.clone())
                .or_else(|| issue_title.clone())
                .unwrap_or_else(|| request.goal.clone());
            let mut record = FlowRecord::new(&id, &request, &title, now());
            record.model.clone_from(&profile_model);
            Some(record)
        }
        Book::Resumed(mut record) => {
            record.reopen();
            Some(*record)
        }
    };
    let sink = match (record, flow_store) {
        (Some(record), Some(store)) => {
            let hid = record.id.clone();
            let live = Arc::new(Mutex::new(LiveFlow {
                record,
                channel: on_event,
                flow: id,
            }));
            // Prüfung und Reservierung atomar unter der Sperre.
            {
                let mut map = flows.live.lock().map_err(|e| e.to_string())?;
                if map.contains_key(&hid) {
                    return Err("Dieser Ablauf läuft schon.".into());
                }
                map.insert(hid.clone(), Arc::clone(&live));
            }
            guard.history_id = Some(hid.clone());
            super::resume::cancel(app, &hid);
            if let Ok(live) = live.lock() {
                save(&store, &live.record);
            }
            guard.live = Some((Arc::clone(&live), store.clone()));
            Sink::History { live, store }
        }
        _ => Sink::Direct(on_event),
    };
    flows
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id, Arc::clone(&cancel));
    guard.running = true;

    feed.started(
        id,
        &task,
        super::link::FeedJob {
            project: request.workdir.clone(),
            place: Place::Flow,
            record: history,
            part: false,
        },
    );
    guard.feed = Some(Arc::clone(&feed));

    std::thread::spawn(move || {
        let _guard = guard;
        let usage = Usage {
            meter,
            model: profile_model,
            sink: &sink,
        };
        // Oberfläche, Verlauf und gekoppeltes Handy bekommen dieselben Meldungen.
        let emit = |event: FlowEvent| {
            feed.publish_flow(id, &event);
            sink.send(event);
        };
        let mut means = Means {
            hooks,
            cooldown,
            checks: &checks,
            accounts: &accounts,
            attached,
            from,
            stands,
            prover,
        };
        run(request, env, &mut means, usage, &cancel, &emit);
    });
    Ok(id)
}

/// Der Ablauf wechselt Branches und sichert alles im Ordner, deshalb braucht er
/// ihn für sich (ADR-0098).
fn claim(app: &AppHandle, id: u64, request: &FlowRequest, task: &str) -> Result<Claim, String> {
    app.state::<Arc<Agents>>().claim(
        format!("flow-{id}"),
        "flow",
        &request.workdir,
        task,
        Use::Alone,
    )
}

fn prober(
    app: &AppHandle,
    request: &FlowRequest,
    id: u64,
    cancel: &Arc<AtomicBool>,
) -> Result<Option<FlowProver>, String> {
    request
        .prove
        .then(|| FlowProver::new(app, &request.workdir, id, cancel))
        .transpose()
}

#[tauri::command]
pub fn flow_stop(
    id: u64,
    flows: State<'_, Flows>,
    feed: State<'_, Arc<super::link::SessionFeed>>,
) -> Result<(), String> {
    feed.stopped(id);
    if let Some(cancel) = flows.running.lock().map_err(|e| e.to_string())?.get(&id) {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(())
}

/// Startet einen geführten Ablauf ohne Desktop-Kanal (für den Mobile-Begleiter).
pub(crate) fn start_headless(app: AppHandle, request: FlowRequest) -> Result<u64, String> {
    if request.goal.trim().is_empty() && request.task.is_none() {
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
            "{} kann im Hintergrund nicht nur lesend planen.",
            request.harness.label()
        ));
    }
    if !request.harness.supports(request.autonomy) {
        return Err(format!(
            "{} unterstützt diese Freiheitsstufe nicht.",
            request.harness.label()
        ));
    }
    // Vom Handy aus kann niemand nachfragen, deshalb gilt das Budget streng.
    let meter = super::history::meter(
        &app,
        &request.workdir,
        request.harness,
        "flow",
        BudgetRule::Strict,
    );
    meter.allow().map_err(|stop| stop.to_string())?;
    let attached =
        super::attachments::resolve(&app, request.harness, request.attachments.as_ref())?;
    let accounts = accounts_file(&app)?;
    let mut env =
        super::models::session_env(&app, request.harness, &request.workdir, Watch::Present)?;
    let profile_model = env.model.clone();
    env.set.extend(super::mcp::session_secrets(
        &app,
        request.harness,
        &request.workdir,
    ));
    let cancel = Arc::new(AtomicBool::new(false));
    let checks = super::checks::runner(&app, &cancel);
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let id = feed.next_id();
    let task = request.task.clone().unwrap_or_else(|| request.goal.clone());
    // Alles Fehlbare vor dem Belegen und Registrieren erledigen.
    let cooldown = super::packages::cooldown(&app);
    let prover = prober(&app, &request, id, &cancel)?;
    let claim = claim(&app, id, &request, &task)?;
    let mut guard = FlowGuard::new(app.clone(), id, claim);
    app.state::<Flows>()
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .insert(id, Arc::clone(&cancel));
    guard.running = true;
    feed.started(
        id,
        &task,
        super::link::FeedJob {
            project: request.workdir.clone(),
            place: Place::Flow,
            record: None,
            part: false,
        },
    );
    guard.feed = Some(Arc::clone(&feed));

    std::thread::spawn(move || {
        let _guard = guard;
        let sink = Sink::None;
        let usage = Usage {
            meter,
            model: profile_model,
            sink: &sink,
        };
        let emit = |event: FlowEvent| {
            feed.publish_flow(id, &event);
        };
        let mut means = Means {
            hooks: false,
            cooldown,
            checks: &checks,
            accounts: &accounts,
            attached,
            from: None,
            stands: None,
            prover,
        };
        run(request, env, &mut means, usage, &cancel, &emit);
    });
    Ok(id)
}

/// Hängt die Oberfläche wieder an einen laufenden Ablauf an. Liefert den
/// bisherigen Stand und die ID zum Anhalten; ab dann gehen neue Meldungen an
/// `on_event`. `None`, wenn der Ablauf nicht mehr läuft.
#[tauri::command]
pub fn flow_attach(
    history_id: String,
    on_event: Channel<FlowEvent>,
    flows: State<'_, Flows>,
) -> Result<Option<AttachedFlow>, String> {
    let live = flows
        .live
        .lock()
        .map_err(|e| e.to_string())?
        .get(&history_id)
        .cloned();
    let Some(live) = live else { return Ok(None) };
    let mut live = live.lock().map_err(|e| e.to_string())?;
    live.channel = on_event;
    Ok(Some(AttachedFlow {
        record: live.record.clone(),
        flow_id: live.flow,
    }))
}

#[derive(serde::Serialize)]
pub struct AttachedFlow {
    record: FlowRecord,
    flow_id: u64,
}

#[tauri::command]
pub async fn flow_history_list(
    app: AppHandle,
    project: PathBuf,
    flows: State<'_, Flows>,
) -> Result<Vec<FlowSummary>, String> {
    let dir = flows_dir(&app)?;
    let archive = archive(&app)?;
    let live = flows.live_ids();
    blocking(move || {
        let list = archive
            .list(Some(Kind::Flow), Some(&project), &live)
            .map(|items| {
                items
                    .into_iter()
                    .filter_map(|item| match item.summary {
                        Summary::Flow(f) => Some(*f),
                        Summary::Session(_) => None,
                    })
                    .collect()
            })
            .unwrap_or_else(|err| {
                diagnostics::fault("Verzeichnis des Verlaufs nicht nutzbar", err);
                FlowStore::new(&dir).list(&project, &live)
            });
        Ok::<_, String>(recent(list, |f| f.status))
    })
    .await
}

#[tauri::command]
pub async fn flow_history_get(app: AppHandle, id: String) -> Result<FlowRecord, String> {
    let dir = flows_dir(&app)?;
    blocking(move || FlowStore::new(&dir).load(&id)).await
}

/// Offene Issues (ohne Pull Requests) des verbundenen Git-Dienstes.
#[tauri::command]
pub async fn flow_open_issues(app: AppHandle, repo: String) -> Result<Vec<LinkedIssue>, String> {
    let accounts = accounts_file(&app)?;
    blocking(move || {
        let (account, token, forge_repo) = remote_account(&accounts, &repo)?;
        let http = PoliteClient::default();
        let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
        let issues = forge
            .list_open_issues(&forge_repo)
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(
            issues
                .into_iter()
                .filter(|i| !i.is_pull_request)
                .map(|i| LinkedIssue {
                    number: i.number,
                    title: i.title,
                    url: i.html_url,
                    labels: i.labels,
                    body: i.body,
                })
                .collect(),
        )
    })
    .await
}

/// Wohin der Verbrauch des Ablaufs geht (ADR-0018).
struct Usage<'a> {
    meter: Meter,
    /// Modell aus dem eigenen Profil, falls das Harness keins meldet.
    model: Option<String>,
    /// Der Verlauf des Ablaufs bekommt den Verbrauch ebenfalls.
    sink: &'a Sink,
}

/// Was der Ablauf auf diesem Rechner nutzt.
struct Means<'a> {
    /// Ob die Einrichtung des Agenten Hooks mitbringen darf.
    hooks: bool,
    /// Wartefrist für Pakete, die der Agent hinzufügt.
    cooldown: Cooldown,
    /// Führt Tests, Lint und Build aus.
    checks: &'a PatientRunner,
    accounts: &'a std::path::Path,
    /// Bilder und Dateien zum Ziel.
    attached: Attached,
    /// Der Stand, an dem ein unterbrochener Ablauf weitergeht (ADR-0079).
    from: Option<Progress>,
    /// Wohin die Dateien nach jedem Schritt gesichert werden.
    stands: Option<Checkpoints>,
    /// Baut zur Probe Fehler in eine Kopie ein, wenn der Mensch das will.
    prover: Option<FlowProver>,
}

fn run(
    request: FlowRequest,
    env: HarnessEnv,
    means: &mut Means<'_>,
    usage: Usage<'_>,
    cancel: &Arc<AtomicBool>,
    send: &dyn Fn(FlowEvent),
) {
    let fail = |message: String| {
        send(FlowEvent::Phase {
            phase: Phase::Prepare,
            state: PhaseState::Failed,
            detail: message.clone(),
        });
        send(FlowEvent::Finished {
            success: false,
            summary: message,
            branch: None,
            commit: None,
            pr_url: None,
        });
    };

    let ready = ensure_ready(request.harness, &request.workdir, means.hooks, || {
        send(FlowEvent::Phase {
            phase: Phase::Prepare,
            state: PhaseState::Running,
            detail: "Der Agent wird vorbereitet …".into(),
        });
    });
    if let Err(reason) = ready {
        return fail(reason);
    }
    let mut workspace = match GitWorkspace::open(&request.workdir) {
        Ok(ws) => ws.stoppable(cancel),
        Err(err) => return fail(format!("{err} Der Ablauf braucht ein Git-Repository.")),
    };
    // Nur wer im Verlauf steht, lässt sich später fortsetzen.
    let history = match usage.sink {
        Sink::History { live, .. } => live.lock().ok().map(|live| live.record.id.clone()),
        _ => None,
    };
    if let (Some(id), Some(stands)) = (&history, means.stands.take()) {
        workspace = workspace.with_stands(stands, id);
    }
    let root = workspace.root().to_path_buf();
    // Roadmap-Aufgabe: Ziel, Titel und Branch kommen aus der Roadmap (ADR-0013).
    let today = chrono::Local::now().date_naive();
    let mut task = match &request.task {
        Some(id) => match if means.from.is_some() {
            RoadmapTask::resume(&root, id, today)
        } else {
            RoadmapTask::load(&root, id, today)
        } {
            Ok(task) => Some(task),
            Err(err) => return fail(err.to_string()),
        },
        None => None,
    };
    let goal = match &task {
        Some(task) => task.brief().to_string(),
        None => request.goal.clone(),
    };
    // Ergebnis der Forschung geht als Kontext in jeden Schritt (ADR-0030).
    let goal = request.goal_with_research(&goal);
    let http = UreqClient::default();
    let checker = SystemChecker::new(&root, means.checks.clone()).guarded(PackageGate::new(
        &root,
        &http,
        means.cooldown,
    ));
    let mut agent = HarnessAgent::new(
        request.harness,
        request.autonomy,
        request.workdir.clone(),
        Arc::clone(cancel),
        usage.meter,
    )
    .with_env(env)
    .with_attachments(means.attached.clone());
    let keyring = Keyring;
    let mut delivery = ForgeDelivery {
        cancel: Arc::clone(cancel),
        root,
        accounts: AccountStore::new(means.accounts, &keyring),
        http: &http,
    };
    // Das Ergebnis geht erst raus, wenn der Verbrauch feststeht, damit der
    // Verlauf beim Abschluss vollständig ist.
    let mut finished = None;
    let mut prover = means.prover.take();
    let mut keeper = Keeper(usage.sink);
    Flow {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: request
            .publish
            .then_some(&mut delivery as &mut dyn Delivery),
        task: task.as_mut().map(|t| t as &mut dyn TaskTracker),
        issue: request.issue.as_ref(),
        cancel,
        limits: FlowLimits::default(),
        journal: history.is_some().then_some(&mut keeper as &mut dyn Journal),
        from: means.from.take(),
        prover: prover.as_mut().map(|p| p as &mut dyn Prover),
    }
    .run(&goal, &mut |event| match event {
        FlowEvent::Finished { .. } => finished = Some(event),
        event => send(event),
    });

    let spent = agent.spent();
    usage.sink.spent(
        spent.model.clone().or_else(|| usage.model.clone()),
        spent.cost_usd,
        spent.tokens,
    );
    if let Some(event) = finished {
        send(event);
    }
}
