use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;

use devwerft_core::attachments::Selection;
use devwerft_core::diagnostics;
use devwerft_core::ecc::{Readiness, Setup, SystemRunner};
use devwerft_core::harness::{
    Answer, Autonomy, CommandAccess, HarnessCommand, HarnessKind, Limit, SessionEvent,
    SessionProcess, SessionRequest, build_command_with, command_access,
};
use devwerft_core::history::{
    BudgetRule, HistoryError, HistoryStore, ItemRef, Kind, Meter, PlannedStore, Queued,
    SessionRecord, is_valid_id, message_id,
};
use devwerft_core::inbox::Place;
use devwerft_core::logins::Watch;
use devwerft_core::models::ModelStore;
use devwerft_core::project::Use;
use devwerft_core::sandbox;
use devwerft_core::trust;
use tauri::ipc::Channel;
use tauri::{Emitter, Manager, State};

use super::blocking;
use super::history::{history_dir, meter, now, project_of, rule};
use super::projects::{Agents, Claim};

/// Laufende Agenten-Sitzungen, nach ID. Das Handy greift über
/// [`super::link::SessionFeed`] auf dieselbe Liste zu, um zu antworten.
pub struct Sessions {
    running: super::link::SessionMap,
    /// Sitzungen mit Verlauf, die gerade laufen, nach Verlaufs-ID. Die
    /// Oberfläche kann sich nach einem Ansichtswechsel wieder anhängen.
    pub(super) live: Mutex<HashMap<String, SharedLive>>,
    /// Zuletzt gemeldete Kosten je Unterhaltung. Wer fortsetzt, bekommt sie vom
    /// Agenten noch einmal mitgezählt (siehe `harness::own_cost`).
    reported: Mutex<HashMap<String, f64>>,
}

/// Eine laufende Sitzung mit Verlauf: der Stand und wohin Ereignisse gehen.
/// Sie bleibt bestehen, solange Nachrichten aus der Warteschlange folgen.
pub(super) struct Live {
    pub(super) record: SessionRecord,
    pub(super) channel: Channel<Update>,
    /// Prozess-ID für `session_stop`.
    pub(super) process: u64,
    /// Womit die nächste Nachricht startet.
    setup: TurnSetup,
    /// Die Nachricht in der Warteschlange, die nur sagt, dass es weitergeht,
    /// und die Grenze, an der die Sitzung davor stand (ADR-0079).
    carried: Option<(String, Option<Limit>)>,
    /// Nach dem letzten Ende folgt von selbst der nächste Auftrag.
    goes_on: bool,
    /// Der letzte Lauf ist zu Ende, es folgt keiner mehr.
    pub(super) over: bool,
}

pub(super) type SharedLive = Arc<Mutex<Live>>;

/// Einstellungen der Sitzung, die für jede ihrer Nachrichten gelten.
#[derive(Clone)]
pub(super) struct TurnSetup {
    pub(super) autonomy: Autonomy,
    pub(super) ask: bool,
    pub(super) hooks: bool,
    /// Nach einer Vormerkung gilt das auch für die Nachrichten danach.
    pub(super) watch: Watch,
}

/// Was die Oberfläche von einer Sitzung erfährt: die Ereignisse des Agenten
/// und dazu, was die App selbst mit der Warteschlange macht (ADR-0070).
#[derive(Clone, serde::Serialize)]
#[serde(untagged)]
pub enum Update {
    Agent(SessionEvent),
    Own(OwnUpdate),
}

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OwnUpdate {
    /// Die Warteschlange, wie sie jetzt ist. `goes_on`: Nach dem Ende, das
    /// gleich folgt, startet von selbst der nächste Auftrag.
    Queue { items: Vec<Queued>, goes_on: bool },
    /// Eine Nachricht ist beim Agenten. Mit `process_id` beginnt dafür ein
    /// neuer Lauf, sonst hat er sie im laufenden gelesen.
    Task {
        text: String,
        files: Vec<String>,
        process_id: Option<u64>,
    },
    /// Der Agent ist mit der letzten Nachricht nicht gestartet, sie wartet
    /// wieder.
    Returned,
    /// Der Stand vor dem letzten Auftrag (ADR-0075).
    Checkpoint { id: String },
}

impl Live {
    /// Wie der Lauf für `item` heißt. „Mach weiter“ allein sagt niemandem, worum
    /// es geht (ADR-0103).
    fn heading(&self, item: &Queued) -> String {
        match &self.carried {
            Some((id, _)) if *id == item.id => self.record.title.clone(),
            _ => item.text.clone(),
        }
    }

    fn tell(&self, event: SessionEvent) {
        let _ = self.channel.send(Update::Agent(event));
    }

    /// Bei jeder Änderung und über denselben Kanal wie alles andere, damit die
    /// Oberfläche keinen alten Stand über einen neuen legt.
    pub(super) fn tell_queue(&self) {
        let _ = self.channel.send(Update::Own(OwnUpdate::Queue {
            items: self.record.queue.clone(),
            goes_on: self.goes_on,
        }));
    }

    /// Merkt sich beim Auftrag den Stand davor. Ohne Stand arbeitet der Agent
    /// trotzdem, und der Mensch erfährt es.
    fn checkpoint(&mut self, made: Result<Option<String>, String>) {
        match made {
            Ok(Some(id)) => {
                self.record.set_checkpoint(&id);
                let _ = self.channel.send(Update::Own(OwnUpdate::Checkpoint { id }));
            }
            Ok(None) => {}
            Err(reason) => {
                let event = SessionEvent::Notice {
                    message: format!(
                        "Zu diesem Auftrag gibt es keinen Stand zum Zurückgehen. {reason}"
                    ),
                };
                self.record.apply(&event, now());
                self.tell(event);
            }
        }
    }

    fn tell_task(&self, item: Queued, process_id: Option<u64>) {
        let _ = self.channel.send(Update::Own(OwnUpdate::Task {
            text: item.text,
            files: item.files,
            process_id,
        }));
    }
}

impl Sessions {
    pub fn new(running: super::link::SessionMap) -> Self {
        Self {
            running,
            live: Mutex::new(HashMap::new()),
            reported: Mutex::default(),
        }
    }

    /// Verlaufs-IDs der Sitzungen, die gerade laufen.
    pub fn live_ids(&self) -> Vec<String> {
        self.live
            .lock()
            .map(|live| live.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Die Sitzung mit dieser Verlaufs-ID, falls sie gerade läuft.
    pub(super) fn live(&self, history_id: &str) -> Option<SharedLive> {
        self.live.lock().ok()?.get(history_id).cloned()
    }

    /// Sichert beim Ende der App, was laufende Sitzungen bis hierhin getan haben.
    pub fn keep(&self, app: &tauri::AppHandle) {
        let live: Vec<SharedLive> = match self.live.lock() {
            Ok(live) => live.values().cloned().collect(),
            Err(_) => return,
        };
        for shared in live {
            let live = shared.lock().unwrap_or_else(|e| e.into_inner());
            match store_for(app, &live.record.project) {
                Ok(store) if !live.over => save(&store, &live.record),
                Ok(_) => {}
                Err(err) => diagnostics::fault("Verlauf nicht gefunden", err),
            }
        }
    }

    /// Sagt einem laufenden Agenten etwas (ADR-0070).
    pub(super) fn say(&self, process: u64, id: &str, text: &str) -> Result<(), String> {
        let handle = self
            .running
            .lock()
            .map_err(|e| e.to_string())?
            .get(&process)
            .ok_or("Der Agent ist schon fertig.")?
            .handle();
        handle.say(id, text).map_err(|e| e.to_string())
    }

    fn end(&self, history_id: &str) {
        if let Ok(mut map) = self.live.lock() {
            map.remove(history_id);
        }
    }
}

/// Startet eine Sitzung. Fehlt die Einrichtung, holt Devwerft sie vorher
/// selbst nach (ADR-0008). Alle Ereignisse gehen über `on_event` an die
/// Oberfläche. Mit `history_id` landet die Sitzung im Verlauf (ADR-0018);
/// eine vorhandene ID setzt den Verlauf fort. `over_budget`: Der Mensch hat dem
/// Start trotz aufgebrauchtem Budget zugestimmt (ADR-0049). `attachments` nennt
/// die neuen Bilder und Dateien; frühere der Sitzung bleiben lesbar (ADR-0065).
// Jeder Parameter ist ein Feld des Aufrufs aus der Oberfläche.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn session_start(
    app: tauri::AppHandle,
    mut request: SessionRequest,
    hooks: bool,
    on_event: Channel<Update>,
    history_id: Option<String>,
    over_budget: Option<bool>,
    attachments: Option<Selection>,
    sessions: State<'_, Sessions>,
) -> Result<u64, String> {
    if let Some(id) = &history_id {
        if !is_valid_id(id) {
            return Err("Ungültige Sitzungs-ID.".into());
        }
        if sessions.live_ids().contains(id) {
            return Err("Diese Sitzung läuft schon.".into());
        }
    }
    let store = store_for(&app, &request.workdir)?;
    let copy = is_copy(&request.workdir);
    // Lag die Sitzung schon im Papierkorb, kommt sie zurück. Sonst finge hier
    // ein leerer Verlauf ohne ihre Anhänge an.
    if let Some(id) = &history_id
        && matches!(store.load(id), Err(HistoryError::NotFound))
    {
        let _ = super::archive::archive(&app)?.restore(&ItemRef {
            kind: Kind::Session,
            id: id.clone(),
        });
    }
    let earlier = history_id
        .as_ref()
        .and_then(|id| store.load(id).ok())
        .filter(|record| record.project == request.workdir);
    let attachments = attachments.or_else(|| {
        let set = earlier.as_ref()?.attachments.clone()?;
        Some(Selection {
            set,
            files: Vec::new(),
        })
    });
    // Agenten in Arbeitskopien haben keine Warteschlange in der Oberfläche.
    request.steerable = history_id.is_some() && !copy;
    let task = request.task.clone();
    if let Some(record) = &earlier {
        request.task = record.brief_agent(&task);
    }
    let turn = prepare(
        &app,
        request,
        attachments.as_ref(),
        rule(over_budget),
        Watch::Present,
    )?;
    let request = &turn.request;

    let notify = on_event.clone();
    let (harness, workdir) = (request.harness, request.workdir.clone());
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let id = feed.next_id();
    // Noch bevor die Vorbereitung etwas im Projekt ändert.
    let claim = claim(&app, id, request, &task)?;
    blocking(move || {
        ensure_ready(harness, &workdir, hooks, || {
            let _ = notify.send(Update::Agent(preparing()));
        })
    })
    .await?;
    let checkpoint = match &history_id {
        // Eine Arbeitskopie lässt sich als Ganzes verwerfen.
        Some(id) if !copy => super::checkpoints::take(&app, &request.workdir, id).await,
        _ => Ok(None),
    };
    if let Some(id) = &history_id {
        super::resume::cancel(&app, id);
    }

    // Verlauf: vorhandene Sitzung fortsetzen oder neu anlegen.
    let mut earlier_cost = reported_cost(&sessions, request);
    let live = match &history_id {
        Some(hid) => {
            let mut record = earlier.unwrap_or_else(|| {
                SessionRecord::new(hid, request.workdir.clone(), harness, now())
            });
            record.harness = harness;
            if request.resume.is_some() && earlier_cost.is_none() {
                earlier_cost = record.cost_usd;
            }
            if record.model.is_none() {
                record.model = super::models::model_name(&app, harness);
            }
            record.begin_turn(&task, now());
            if let Some(chosen) = &attachments {
                record.attach(chosen);
            }
            let mut live = Live {
                record,
                channel: on_event.clone(),
                process: id,
                setup: TurnSetup {
                    autonomy: request.autonomy,
                    ask: request.ask,
                    hooks,
                    watch: Watch::Present,
                },
                carried: None,
                goes_on: false,
                over: false,
            };
            live.checkpoint(checkpoint);
            let mut map = sessions.live.lock().map_err(|e| e.to_string())?;
            // Während der Vorbereitung kann das Handy weitergemacht haben.
            if map.contains_key(hid) {
                return Err("Diese Sitzung läuft schon.".into());
            }
            if copy {
                // Je Arbeitskopie zählt nur ihr letzter Verlauf.
                for old in store.all() {
                    if old.project == live.record.project && old.id != *hid {
                        let _ = store.delete(&old.id);
                    }
                }
            }
            save(&store, &live.record);
            let live = Arc::new(Mutex::new(live));
            map.insert(hid.clone(), Arc::clone(&live));
            Out::Live(live)
        }
        None => Out::Plain(on_event),
    };
    announce(&app, id, &request.workdir, &task, history_id.clone());
    run(&app, id, turn, live, earlier_cost).inspect_err(|_| {
        if let Some(history) = &history_id {
            sessions.end(history);
        }
    })?;
    claim.hand_over();
    Ok(id)
}

fn preparing() -> SessionEvent {
    SessionEvent::Notice {
        message: "Der Agent wird vorbereitet …".into(),
    }
}

/// Ob dort ein paralleler Agent in seiner eigenen Arbeitskopie arbeitet.
fn is_copy(workdir: &Path) -> bool {
    project_of(workdir) != workdir
}

/// Der Verlauf paralleler Agenten. Er gehört zu ihrer Arbeitskopie und
/// verschwindet mit ihr, deshalb steht er nicht unter „Sitzungen“.
pub(super) fn copies_store(app: &tauri::AppHandle) -> Result<HistoryStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| HistoryStore::new(&dir.join("parallel")))
        .map_err(|e| e.to_string())
}

fn store_for(app: &tauri::AppHandle, workdir: &Path) -> Result<HistoryStore, String> {
    if is_copy(workdir) {
        copies_store(app)
    } else {
        Ok(HistoryStore::new(&history_dir(app)?))
    }
}

/// Sucht eine Sitzung im Verlauf und bei den Arbeitskopien.
pub(super) fn load(app: &tauri::AppHandle, id: &str) -> Result<SessionRecord, HistoryError> {
    let storage = HistoryError::Storage;
    match HistoryStore::new(&history_dir(app).map_err(storage)?).load(id) {
        Err(HistoryError::NotFound) => copies_store(app).map_err(storage)?.load(id),
        found => found,
    }
}

fn save(store: &HistoryStore, record: &SessionRecord) {
    if let Err(err) = store.save(record) {
        diagnostics::fault("Verlauf nicht gespeichert", err);
    }
}

/// Was die Unterhaltung laut Agent bisher gekostet hat.
fn reported_cost(sessions: &Sessions, request: &SessionRequest) -> Option<f64> {
    let resume = request.resume.as_ref()?;
    sessions.reported.lock().ok()?.get(resume).copied()
}

/// Ein Auftrag, der starten darf.
struct Turn {
    request: SessionRequest,
    command: HarnessCommand,
    meter: Meter,
}

/// Prüft das Budget und baut den Befehl.
fn prepare(
    app: &tauri::AppHandle,
    mut request: SessionRequest,
    attachments: Option<&Selection>,
    rule: BudgetRule,
    watch: Watch,
) -> Result<Turn, String> {
    let mut meter = meter(app, &request.workdir, request.harness, "session", rule);
    meter.allow().map_err(|stop| stop.to_string())?;
    // Eigenes Modell-Backend, falls für dieses Harness eines gewählt ist.
    let mut env = super::models::session_env(app, request.harness, &request.workdir, watch)?;
    if let Some(model) = &env.model {
        meter.uses(model);
    }
    // Geheime Werte der MCP-Server nur für diesen Agenten und dieses Projekt (ADR-0022).
    env.set.extend(super::mcp::session_secrets(
        app,
        request.harness,
        std::path::Path::new(&request.workdir),
    ));
    request.attachments = super::attachments::resolve(app, request.harness, attachments)?;
    // In einer Arbeitskopie: eigener Port. Verlauf und Anzeige behalten den
    // Auftrag, wie der Mensch ihn geschrieben hat (ADR-0076).
    let mut told = request.clone();
    super::parallel::brief(app, &mut told, &mut env);
    let command = build_command_with(&told, &env).map_err(|err| err.to_string())?;
    Ok(Turn {
        request,
        command,
        meter,
    })
}

/// Art eines Agenten, der nur in seiner eigenen Arbeitskopie schreibt.
pub(super) const PARALLEL: &str = "parallel";

/// Unter diesem Namen steht eine Sitzung bei [`Agents`].
pub(super) fn agent_key(id: u64) -> String {
    format!("session-{id}")
}

/// Meldet den Agenten für Startseite und Seitenleiste an, wenn im Ordner Platz ist
/// (ADR-0098). Arbeitet er in einer Arbeitskopie (ADR-0019), zählt er zum
/// Projekt, stört dort aber niemanden.
fn claim(
    app: &tauri::AppHandle,
    id: u64,
    request: &SessionRequest,
    task: &str,
) -> Result<Claim, String> {
    let (kind, usage) = if is_copy(&request.workdir) {
        (PARALLEL, Use::Reads)
    } else {
        ("session", Use::of_session(request.autonomy))
    };
    app.state::<Arc<Agents>>().claim(
        agent_key(id),
        kind,
        &project_of(&request.workdir),
        task,
        usage,
    )
}

/// Meldet Handy und Posteingang, dass ein Auftrag läuft.
fn announce(app: &tauri::AppHandle, id: u64, workdir: &Path, task: &str, history: Option<String>) {
    let project_dir = project_of(workdir);
    // Arbeitskopien gehören zu „Parallel“ (ADR-0019).
    let own_copy = project_dir != workdir;
    // Das gekoppelte Handy sieht dieselben Ereignisse (ADR-0015).
    app.state::<Arc<super::link::SessionFeed>>().started(
        id,
        task,
        super::link::FeedJob {
            place: if own_copy {
                Place::Parallel
            } else {
                Place::Session
            },
            project: project_dir,
            record: history,
            part: false,
        },
    );
}

/// Wohin die Ereignisse eines Laufs gehen.
enum Out {
    Live(SharedLive),
    Plain(Channel<Update>),
}

/// Startet den Agenten für einen vorbereiteten, schon gemeldeten Auftrag.
fn run(
    app: &tauri::AppHandle,
    id: u64,
    turn: Turn,
    out: Out,
    earlier_cost: Option<f64>,
) -> Result<(), String> {
    let Turn {
        request,
        command,
        mut meter,
    } = turn;
    let harness = request.harness;
    let sums_cost = harness.sums_cost(request.ask);
    let store = store_for(app, &request.workdir)?;
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let agents = app.state::<Arc<super::projects::Agents>>().inner().clone();
    let key = agent_key(id);
    let (tracker, stops) = (Arc::clone(&agents), Arc::clone(&feed));
    let handle = app.clone();
    let process = SessionProcess::start_command(&command, move |event| {
        if let SessionEvent::Finished {
            session_id: Some(agent_id),
            cost_usd: Some(total),
            ..
        } = &event
            && let Ok(mut reported) = handle.state::<Sessions>().reported.lock()
        {
            let before = earlier_cost.filter(|_| !sums_cost).unwrap_or_default();
            reported.insert(agent_id.clone(), before + total);
        }
        let event = event.with_own_cost(sums_cost, earlier_cost);
        let after = match &out {
            Out::Live(live) => pass_on(&store, &feed, live, &event),
            Out::Plain(channel) => {
                let _ = channel.send(Update::Agent(event.clone()));
                After::Nothing
            }
        };
        if matches!(after, After::Next(_)) {
            feed.goes_on(id);
        }
        // Alte Begleiter kennen beides nicht und verlören die Verbindung.
        if !matches!(
            event,
            SessionEvent::Heard { .. } | SessionEvent::Quota { .. }
        ) {
            feed.publish(id, &event);
        }
        if let SessionEvent::Started { model: Some(m), .. } = &event {
            meter.uses(m);
        }
        if let SessionEvent::Finished {
            cost_usd, tokens, ..
        } = &event
        {
            agents.finished(&key);
            meter.add(*cost_usd, *tokens);
            meter.finish();
        }
        match after {
            After::Nothing => {}
            After::Over(history) => handle.state::<Sessions>().end(&history),
            After::Next(live) => {
                // Hier läuft noch der Leser des alten Prozesses.
                let next = feed.next_id();
                tauri::async_runtime::spawn(next_turn(
                    handle.clone(),
                    next,
                    live,
                    BudgetRule::Strict,
                ));
            }
        }
    })
    .map_err(|err| {
        tracker.finished(&agent_key(id));
        match err.kind() {
            std::io::ErrorKind::NotFound => format!(
                "{} ist nicht installiert oder nicht im PATH.",
                harness.label()
            ),
            _ => format!("Der Agent konnte nicht gestartet werden: {err}"),
        }
    })?;
    // Angehalten, bevor es den Prozess gab.
    if stops.was_stopped(id) {
        process.stop();
    }
    let sessions = app.state::<Sessions>();
    let mut running = sessions.running.lock().map_err(|e| e.to_string())?;
    running.retain(|_, p| p.is_running());
    running.insert(id, process);
    Ok(())
}

/// Was nach einem Ereignis zu tun bleibt.
enum After {
    Nothing,
    /// Die Sitzung mit dieser Verlaufs-ID ist zu Ende.
    Over(String),
    /// Die nächste Nachricht aus der Warteschlange ist dran.
    Next(SharedLive),
}

/// Nimmt ein Ereignis in den Verlauf auf und zeigt es an.
fn pass_on(
    store: &HistoryStore,
    feed: &super::link::SessionFeed,
    shared: &SharedLive,
    event: &SessionEvent,
) -> After {
    // Unter derselben Sperre wie `session_attach`, damit beim Wiederanhängen
    // kein Ereignis verloren geht, und wie `queue::edit`, damit keine Nachricht
    // zwischen Ende und nächstem Start verschwindet.
    let mut live = shared.lock().unwrap_or_else(|e| e.into_inner());
    // Mit der App enden alle Agenten. Der Verlauf bleibt, wie er war, damit der
    // nächste Start die Sitzung als unterbrochen erkennt (ADR-0099).
    if sandbox::ending() {
        return After::Nothing;
    }
    let heard = match event {
        SessionEvent::Heard { id } => live.record.queue.iter().find(|q| q.id == *id).cloned(),
        _ => None,
    };
    live.record.apply(event, now());
    match event {
        SessionEvent::Heard { .. } => {
            if let Some(item) = heard {
                save(store, &live.record);
                live.tell_queue();
                live.tell_task(item, None);
            }
            After::Nothing
        }
        SessionEvent::Finished { success, .. } => {
            // Nach einem Fehler oder „Anhalten“ entscheidet der Mensch, und ohne
            // Unterhaltung zum Fortsetzen fehlte dem Agenten der Zusammenhang.
            let next = *success
                && !feed.was_stopped(live.process)
                && live.record.resume_id.is_some()
                && !live.record.queue.is_empty();
            live.goes_on = next;
            live.over = !next;
            save(store, &live.record);
            live.tell_queue();
            live.tell(event.clone());
            if next {
                After::Next(Arc::clone(shared))
            } else {
                After::Over(live.record.id.clone())
            }
        }
        _ => {
            // Offene Fragen müssen auch ein plötzliches Ende der App überstehen.
            if matches!(
                event,
                SessionEvent::Started { .. }
                    | SessionEvent::Approval { .. }
                    | SessionEvent::Question { .. }
                    | SessionEvent::Answered { .. }
            ) {
                save(store, &live.record);
            }
            live.tell(event.clone());
            After::Nothing
        }
    }
}

/// Startet die vorderste Nachricht der Warteschlange als nächsten Auftrag.
/// Startet der Agent nicht, wartet sie wieder, und der Grund steht im Verlauf.
/// `id` ist die Nummer des neuen Laufs.
async fn next_turn(app: tauri::AppHandle, id: u64, shared: SharedLive, rule: BudgetRule) {
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let workdir = {
        let live = shared.lock().unwrap_or_else(|e| e.into_inner());
        live.record.project.clone()
    };
    let copy = is_copy(&workdir);
    let store = match store_for(&app, &workdir) {
        Ok(store) => store,
        Err(err) => return diagnostics::fault("Verlauf nicht gefunden", err),
    };
    let (item, heading, mut request, told, setup, attachments, history) = {
        let mut live = shared.lock().unwrap_or_else(|e| e.into_inner());
        let history = live.record.id.clone();
        // Was der Agent wissen muss, steht vor dem neuen Auftrag im Verlauf.
        let told = live
            .record
            .queue
            .first()
            .map(|next| live.record.brief_agent(&next.text));
        // Inzwischen kann alles zurückgezogen oder angehalten worden sein.
        let next = if feed.was_stopped(live.process) {
            None
        } else {
            live.record.begin_queued(now())
        };
        let Some(item) = next else {
            live.goes_on = false;
            live.over = true;
            live.tell_queue();
            drop(live);
            app.state::<Sessions>().end(&history);
            return;
        };
        let heading = live.heading(&item);
        live.process = id;
        save(&store, &live.record);
        live.tell_queue();
        live.tell_task(item.clone(), Some(id));
        let request = SessionRequest {
            harness: live.record.harness,
            workdir: live.record.project.clone(),
            task: item.text.clone(),
            autonomy: if item.from_phone {
                Autonomy::Careful
            } else {
                live.setup.autonomy
            },
            resume: live.record.resume_id.clone(),
            ask: live.setup.ask || item.from_phone,
            steerable: !copy,
            attachments: Default::default(),
        };
        // Ohne neue Dateien bleiben die früheren der Sitzung lesbar.
        let attachments = live.record.attachments.clone().map(|set| Selection {
            set,
            files: item.files.clone(),
        });
        (
            item,
            heading,
            request,
            told,
            live.setup.clone(),
            attachments,
            history,
        )
    };
    announce(&app, id, &request.workdir, &heading, Some(history.clone()));
    let claim = claim(&app, id, &request, &heading);
    request.task = told.unwrap_or(request.task);

    let started = async {
        // Belegt inzwischen „Mein Produkt“ den Ordner, wartet die Nachricht wieder.
        let claim = claim?;
        let earlier = reported_cost(&app.state::<Sessions>(), &request).or_else(|| {
            let live = shared.lock().unwrap_or_else(|e| e.into_inner());
            live.record.cost_usd.filter(|_| request.resume.is_some())
        });
        let (harness, workdir) = (request.harness, request.workdir.clone());
        let turn = prepare(&app, request, attachments.as_ref(), rule, setup.watch)?;
        let notify = Arc::clone(&shared);
        blocking(move || {
            ensure_ready(harness, &workdir, setup.hooks, || {
                if let Ok(live) = notify.lock() {
                    live.tell(preparing());
                }
            })
        })
        .await?;
        let made = if copy {
            Ok(None)
        } else {
            super::checkpoints::take(&app, &turn.request.workdir, &history).await
        };
        {
            let mut live = shared.lock().unwrap_or_else(|e| e.into_inner());
            live.checkpoint(made);
            save(&store, &live.record);
        }
        if feed.was_stopped(id) {
            return Err("Angehalten.".to_string());
        }
        run(&app, id, turn, Out::Live(Arc::clone(&shared)), earlier)?;
        claim.hand_over();
        Ok(())
    }
    .await;

    if let Err(message) = started {
        let failed = SessionEvent::Finished {
            success: false,
            summary: message,
            session_id: None,
            cost_usd: None,
            tokens: None,
        };
        {
            let mut live = shared.lock().unwrap_or_else(|e| e.into_inner());
            // Ein Wunsch weiterzumachen wartet nicht als Nachricht: Der Mensch
            // äußert ihn neu, und die Grenze steht wieder da.
            let carried = live.carried.take().filter(|(id, _)| *id == item.id);
            if let Some((_, limit)) = &carried {
                if let Some(limit) = limit {
                    let event = SessionEvent::Limit { until: limit.until };
                    live.record.apply(&event, now());
                    live.tell(event);
                }
            } else {
                live.record.give_back(item);
                let _ = live.channel.send(Update::Own(OwnUpdate::Returned));
            }
            live.record.apply(&failed, now());
            live.goes_on = false;
            live.over = true;
            save(&store, &live.record);
            live.tell_queue();
            live.tell(failed.clone());
        }
        let sessions = app.state::<Sessions>();
        sessions.end(&history);
        feed.publish(id, &failed);
    }
}

/// Schickt nach einer Pause die wartenden Nachrichten ab, beginnend mit der
/// vordersten (ADR-0070). `request` bringt die Einstellungen mit, sein Auftrag
/// zählt nicht.
#[tauri::command]
pub async fn session_queue_send(
    app: tauri::AppHandle,
    request: SessionRequest,
    hooks: bool,
    on_event: Channel<Update>,
    history_id: String,
    over_budget: Option<bool>,
) -> Result<(), String> {
    let setup = TurnSetup {
        autonomy: request.autonomy,
        ask: request.ask,
        hooks,
        watch: Watch::Present,
    };
    go_on(app, &history_id, setup, None, on_event, rule(over_budget)).await
}

/// Macht mit einer Sitzung weiter: mit `carry` am unterbrochenen Auftrag
/// (ADR-0079), sonst mit der vordersten wartenden Nachricht. Was danach
/// scheitert, steht im Verlauf.
pub(super) async fn go_on(
    app: tauri::AppHandle,
    history_id: &str,
    setup: TurnSetup,
    carry: Option<&str>,
    channel: Channel<Update>,
    rule: BudgetRule,
) -> Result<(), String> {
    let live = {
        let sessions = app.state::<Sessions>();
        let mut map = sessions.live.lock().map_err(|e| e.to_string())?;
        if map.contains_key(history_id) {
            return Err("Diese Sitzung läuft schon.".into());
        }
        let mut record = load(&app, history_id).map_err(|e| e.to_string())?;
        let limit = record.limit;
        let live = Arc::new(Mutex::new(Live {
            carried: carry.map(|text| (record.carry_on(text), limit)),
            record,
            channel,
            process: 0,
            setup,
            goes_on: false,
            over: false,
        }));
        map.insert(history_id.to_string(), Arc::clone(&live));
        live
    };
    super::resume::cancel(&app, history_id);
    let id = app.state::<Arc<super::link::SessionFeed>>().next_id();
    next_turn(app, id, live, rule).await;
    Ok(())
}

/// Ob „Selbstständig“ in diesem Projekt auch Befehle umfasst (ADR-0067).
#[tauri::command]
pub async fn session_command_access(
    app: tauri::AppHandle,
    harness: HarnessKind,
    project: std::path::PathBuf,
) -> Result<CommandAccess, String> {
    let file = super::models::models_file(&app)?;
    blocking(move || {
        ModelStore::new(&file, &super::forge::Keyring)
            .outline(harness)
            .map(|env| command_access(harness, &env, &project))
    })
    .await
}

/// Beantwortet eine Freigabe oder Frage des Agenten (ADR-0026).
#[tauri::command]
pub fn session_answer(
    id: u64,
    request: String,
    answer: Answer,
    feed: State<'_, Arc<super::link::SessionFeed>>,
) -> Result<(), String> {
    feed.answer(id, &request, &answer)
}

/// Hängt die Oberfläche wieder an eine laufende Sitzung an, z. B. nach einem
/// Wechsel der Ansicht. Liefert den bisherigen Verlauf und die Prozess-ID zum
/// Anhalten; ab dann gehen neue Ereignisse an `on_event`. `None`, wenn die
/// Sitzung nicht mehr läuft.
#[tauri::command]
pub fn session_attach(
    history_id: String,
    on_event: Channel<Update>,
    sessions: State<'_, Sessions>,
) -> Result<Option<Attached>, String> {
    let live = sessions
        .live
        .lock()
        .map_err(|e| e.to_string())?
        .get(&history_id)
        .cloned();
    let Some(live) = live else { return Ok(None) };
    let mut live = live.lock().map_err(|e| e.to_string())?;
    live.channel = on_event;
    Ok(Some(Attached {
        record: live.record.clone(),
        process_id: live.process,
    }))
}

#[derive(serde::Serialize)]
pub struct Attached {
    record: SessionRecord,
    process_id: u64,
}

#[tauri::command]
pub fn session_stop(
    id: u64,
    sessions: State<'_, Sessions>,
    feed: State<'_, Arc<super::link::SessionFeed>>,
) -> Result<(), String> {
    feed.stopped(id);
    let running = sessions.running.lock().map_err(|e| e.to_string())?;
    if let Some(process) = running.get(&id) {
        process.stop();
    }
    Ok(())
}

/// Das Handy hat eine Sitzung begonnen oder fortgesetzt. Wer sie am Rechner
/// offen hat, hängt sich daran an.
const FROM_PHONE: &str = "session-from-phone";

#[derive(Clone, serde::Serialize)]
struct FromPhone {
    project: std::path::PathBuf,
    id: String,
}

/// Was sich gleich sagen lässt, erfährt das Handy als Antwort und nicht erst aus
/// einem gescheiterten Lauf. Nachfragen kann dort niemand, deshalb gilt das
/// Budget streng.
pub(super) fn phone_may_start(
    app: &tauri::AppHandle,
    harness: HarnessKind,
    workdir: &Path,
    usage: Use,
) -> Result<(), String> {
    phone_may_use(harness)?;
    if !workdir.is_dir() {
        return Err("Der Projektordner existiert nicht mehr.".into());
    }
    if let Some(reason) = app.state::<Arc<Agents>>().obstacle(workdir, usage) {
        return Err(reason.into());
    }
    super::history::within_budget(app, workdir)?;
    trust::check(workdir).map_err(|e| e.to_string())
}

fn phone_may_use(harness: HarnessKind) -> Result<(), String> {
    if harness.supports(Autonomy::Careful) {
        return Ok(());
    }
    Err(format!(
        "{} kennt keine vorsichtige Stufe. Vom Handy aus geht das deshalb nicht.",
        harness.label()
    ))
}

/// Beginnt vom Handy aus eine neue Unterhaltung und nennt die Nummer des Laufs.
/// Sie steht im Verlauf wie jede andere (ADR-0078).
pub(crate) fn start_from_phone(
    app: &tauri::AppHandle,
    harness: HarnessKind,
    project: &Path,
    task: &str,
) -> Result<u64, String> {
    phone_may_start(app, harness, project, Use::of_session(Autonomy::Careful))?;
    let mut record = SessionRecord::new(&message_id(), project.to_path_buf(), harness, now());
    record.model = super::models::model_name(app, harness);
    record
        .enqueue_from_phone(&message_id(), task)
        .map_err(|e| e.to_string())?;
    let sessions = app.state::<Sessions>();
    let mut map = sessions.live.lock().map_err(|e| e.to_string())?;
    go_from_phone(app, &mut map, record)
}

/// Schickt eine Nachricht in eine bestehende Unterhaltung. Arbeitet der Agent
/// noch, wartet sie, sonst geht es gleich weiter. Ohne `text` geht es mit dem
/// weiter, was schon wartet.
pub(crate) fn follow_from_phone(
    app: &tauri::AppHandle,
    history_id: &str,
    text: Option<&str>,
) -> Result<(), String> {
    let store = HistoryStore::new(&history_dir(app)?);
    let sessions = app.state::<Sessions>();
    // Ein Lauf, der eben endet, gibt die Sitzung gleich frei.
    for _ in 0..40 {
        let mut map = sessions.live.lock().map_err(|e| e.to_string())?;
        let Some(live) = map.get(history_id) else {
            let mut record = store.load(history_id).map_err(|e| e.to_string())?;
            let usage = Use::of_session(Autonomy::Careful);
            phone_may_start(app, record.harness, &record.project, usage)?;
            match text {
                Some(_) if record.resume_id.is_none() && record.queue.is_empty() => {
                    return Err("Der Agent kann diese Unterhaltung nicht fortsetzen.".into());
                }
                Some(text) => record
                    .enqueue_from_phone(&message_id(), text)
                    .map_err(|e| e.to_string())?,
                None if record.queue.is_empty() => return Err("Es wartet nichts mehr.".into()),
                None => {}
            }
            return go_from_phone(app, &mut map, record).map(|_| ());
        };
        let mut live = live.lock().map_err(|e| e.to_string())?;
        if !live.over {
            if let Some(text) = text {
                phone_may_use(live.record.harness)?;
                live.record
                    .enqueue_from_phone(&message_id(), text)
                    .map_err(|e| e.to_string())?;
                store.save(&live.record).map_err(|e| e.to_string())?;
                live.tell_queue();
            }
            return Ok(());
        }
        drop(live);
        drop(map);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("Die Sitzung wird gerade beendet. Versuch es gleich noch einmal.".into())
}

/// Startet mit der vordersten Nachricht, ohne dass am Rechner jemand zusieht.
fn go_from_phone(
    app: &tauri::AppHandle,
    map: &mut HashMap<String, SharedLive>,
    record: SessionRecord,
) -> Result<u64, String> {
    let told = FromPhone {
        project: record.project.clone(),
        id: record.id.clone(),
    };
    let history = HistoryStore::new(&history_dir(app)?);
    let live = taken_by_phone(&history, &super::resume::store(app)?, record)?;
    let live = Arc::new(Mutex::new(live));
    map.insert(told.id.clone(), Arc::clone(&live));
    let id = app.state::<Arc<super::link::SessionFeed>>().next_id();
    tauri::async_runtime::spawn(next_turn(app.clone(), id, live, BudgetRule::Strict));
    let _ = app.emit(FROM_PHONE, told);
    Ok(id)
}

/// Hält fest, dass es vom Handy aus weitergeht. Eine Vormerkung gilt dann nicht
/// mehr, sonst ginge dieselbe Arbeit später noch einmal los (ADR-0079).
fn taken_by_phone(
    history: &HistoryStore,
    planned: &PlannedStore,
    record: SessionRecord,
) -> Result<Live, String> {
    history.save(&record).map_err(|e| e.to_string())?;
    planned.cancel(&record.id).map_err(|e| e.to_string())?;
    Ok(Live {
        record,
        channel: Channel::new(|_| Ok(())),
        process: 0,
        setup: TurnSetup {
            autonomy: Autonomy::Careful,
            ask: true,
            hooks: false,
            watch: Watch::Present,
        },
        carried: None,
        goes_on: false,
        over: false,
    })
}

/// Für Läufe, die niemand angestoßen hat: prüft nur und richtet nichts ein.
pub fn already_ready(harness: HarnessKind, workdir: &Path) -> Result<(), String> {
    match Setup::new(&SystemRunner).check_harness(harness, Some(workdir)) {
        Readiness::Ready | Readiness::PerProject => Ok(()),
        Readiness::Blocked { reason } => Err(reason),
        Readiness::NeedsSetup { .. } => Err(format!(
            "{} ist noch nicht eingerichtet. Öffne „Einrichtung“.",
            harness.label()
        )),
    }
}

/// Prüft die Einrichtung des Harness für `workdir` und holt sie bei Bedarf
/// selbst nach (ADR-0008, ADR-0017). Fehlt für Neues im Projekt die Freigabe,
/// geschieht nichts davon. `preparing` wird aufgerufen, bevor
/// eingerichtet wird.
pub fn ensure_ready(
    harness: HarnessKind,
    workdir: &Path,
    hooks: bool,
    preparing: impl FnOnce(),
) -> Result<(), String> {
    // Noch vor der Einrichtung und bevor Geheimnisse geladen werden (ADR-0051).
    trust::check(workdir).map_err(|e| e.to_string())?;
    if harness == HarnessKind::Qwen
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
        && let Err(err) = devwerft_core::mcp::ensure_qwen_privacy(Path::new(&home))
    {
        diagnostics::fault("Qwen-Datenschutz konnte nicht gesetzt werden", err);
    }
    let setup = Setup::new(&SystemRunner);
    match setup.check_harness(harness, Some(workdir)) {
        Readiness::Ready | Readiness::PerProject => Ok(()),
        Readiness::Blocked { reason } => Err(reason),
        Readiness::NeedsSetup { .. } => {
            preparing();
            match setup
                .prepare_harness(harness, Some(workdir), hooks)
                .map_err(|e| e.to_string())?
            {
                Readiness::Ready | Readiness::PerProject => Ok(()),
                Readiness::Blocked { reason } => Err(reason),
                Readiness::NeedsSetup { .. } => {
                    Err("Die Einrichtung ist nicht vollständig. Öffne „Einrichtung“.".to_string())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devwerft_core::history::{Entry, Planned, Work};

    #[test]
    fn eine_nachricht_vom_handy_hebt_die_vormerkung_auf() {
        let dir = tempfile::tempdir().unwrap();
        let history = HistoryStore::new(&dir.path().join("verlauf"));
        let planned = PlannedStore::new(&dir.path().join("geplant.json"));
        let mut record = SessionRecord::new("s1", "/projekt".into(), HarnessKind::Claude, 1);
        record.begin_turn("Baue die Suche", 1);
        record.apply(&SessionEvent::Limit { until: Some(100) }, 2);
        for id in ["s1", "andere"] {
            let work = Planned {
                work: Work::Session,
                id: id.into(),
                workdir: "/projekt".into(),
                harness: HarnessKind::Claude,
                at: 100,
                autonomy: Autonomy::Autonomous,
                ask: false,
                hooks: true,
                text: "Mach weiter.".into(),
            };
            planned.set(work, 2).unwrap();
        }

        record
            .enqueue_from_phone("n1", "Lieber mit Filter")
            .unwrap();
        let mut live = taken_by_phone(&history, &planned, record).unwrap();

        // Zur vorgemerkten Zeit startet nur noch die andere Sitzung.
        let ready = planned.take_due(100).unwrap().ready;
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].id, "andere");
        // Es geht mit der Nachricht weiter, vorsichtig und mit Rückfragen, auch
        // wenn für später „Selbstständig“ vorgemerkt war.
        assert!(live.setup.autonomy == Autonomy::Careful && live.setup.ask && !live.setup.hooks);
        assert!(live.carried.is_none());
        let next = live.record.begin_queued(3).unwrap();
        assert_eq!((next.id.as_str(), next.from_phone), ("n1", true));
        assert!(live.record.limit.is_none() && live.record.queue.is_empty());
        let tasks = live.record.entries.iter();
        let tasks = tasks.filter(|e| matches!(e, Entry::Task { .. })).count();
        assert_eq!(tasks, 2);
        assert_eq!(live.heading(&next), "Lieber mit Filter");
        // Bräche die App jetzt ab, läge die Nachricht noch im Verlauf.
        assert_eq!(history.load("s1").unwrap().queue.len(), 1);
    }

    #[test]
    fn weitergehende_arbeit_heisst_wie_die_sitzung() {
        let dir = tempfile::tempdir().unwrap();
        let history = HistoryStore::new(&dir.path().join("verlauf"));
        let planned = PlannedStore::new(&dir.path().join("geplant.json"));
        let mut record = SessionRecord::new("s1", "/projekt".into(), HarnessKind::Claude, 1);
        record.begin_turn("Baue die Suche", 1);
        let mut live = taken_by_phone(&history, &planned, record).unwrap();
        live.carried = Some((live.record.carry_on("Mach weiter."), None));
        let next = live.record.begin_queued(2).unwrap();
        assert_eq!(live.heading(&next), "Baue die Suche");
    }
}
