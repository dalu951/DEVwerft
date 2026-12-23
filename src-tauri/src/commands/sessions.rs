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
    BudgetRule, HistoryError, HistoryStore, ItemRef, Kind, Meter, Queued, SessionRecord,
    is_valid_id,
};
use devwerft_core::inbox::Place;
use devwerft_core::models::ModelStore;
use devwerft_core::trust;
use tauri::ipc::Channel;
use tauri::{Manager, State};

use super::blocking;
use super::history::{history_dir, meter, now, project_of, rule};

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

    /// Sagt einem laufenden Agenten etwas (ADR-0070).
    pub(super) fn say(&self, process: u64, id: &str, text: &str) -> Result<(), String> {
        let running = self.running.lock().map_err(|e| e.to_string())?;
        running
            .get(&process)
            .ok_or("Der Agent ist schon fertig.")?
            .say(id, text)
            .map_err(|e| e.to_string())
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
    let turn = prepare(&app, request, attachments.as_ref(), rule(over_budget))?;
    let request = &turn.request;

    let notify = on_event.clone();
    let (harness, workdir) = (request.harness, request.workdir.clone());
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

    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let id = feed.next_id();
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
                },
                carried: None,
                goes_on: false,
                over: false,
            };
            live.checkpoint(checkpoint);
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
            sessions
                .live
                .lock()
                .map_err(|e| e.to_string())?
                .insert(hid.clone(), Arc::clone(&live));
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
) -> Result<Turn, String> {
    let meter = meter(app, &request.workdir, request.harness, "session", rule);
    meter.allow().map_err(|stop| stop.to_string())?;
    // Eigenes Modell-Backend, falls für dieses Harness eines gewählt ist.
    let mut env = super::models::session_env(app, request.harness)?.unwrap_or_default();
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

/// Meldet Handy, Posteingang und Startseite, dass ein Auftrag läuft.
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
            project: project_dir.clone(),
            record: history,
            part: false,
        },
    );
    // Für Startseite und Seitenleiste: wer arbeitet gerade in welchem Projekt.
    // Arbeitet der Agent in einer Arbeitskopie (ADR-0019), zählt er zum Projekt.
    app.state::<Arc<super::projects::Agents>>().started(
        format!("session-{id}"),
        if own_copy { PARALLEL } else { "session" },
        project_dir,
        task,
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
    let store = store_for(app, &request.workdir)?;
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let agents = app.state::<Arc<super::projects::Agents>>().inner().clone();
    let key = format!("session-{id}");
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
            reported.insert(agent_id.clone(), *total);
        }
        let event = event.with_own_cost(harness, earlier_cost);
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
        if !matches!(event, SessionEvent::Heard { .. }) {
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
                tauri::async_runtime::spawn(next_turn(handle.clone(), live, BudgetRule::Strict));
            }
        }
    })
    .map_err(|err| {
        tracker.finished(&format!("session-{id}"));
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
            if matches!(event, SessionEvent::Started { .. }) {
                save(store, &live.record);
            }
            live.tell(event.clone());
            After::Nothing
        }
    }
}

/// Startet die vorderste Nachricht der Warteschlange als nächsten Auftrag.
/// Startet der Agent nicht, wartet sie wieder, und der Grund steht im Verlauf.
async fn next_turn(app: tauri::AppHandle, shared: SharedLive, rule: BudgetRule) {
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
    let id = feed.next_id();
    let (item, mut request, told, hooks, attachments, history) = {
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
        live.process = id;
        save(&store, &live.record);
        live.tell_queue();
        live.tell_task(item.clone(), Some(id));
        let request = SessionRequest {
            harness: live.record.harness,
            workdir: live.record.project.clone(),
            task: item.text.clone(),
            autonomy: live.setup.autonomy,
            resume: live.record.resume_id.clone(),
            ask: live.setup.ask,
            steerable: !copy,
            attachments: Default::default(),
        };
        // Ohne neue Dateien bleiben die früheren der Sitzung lesbar.
        let attachments = live.record.attachments.clone().map(|set| Selection {
            set,
            files: item.files.clone(),
        });
        (item, request, told, live.setup.hooks, attachments, history)
    };
    announce(
        &app,
        id,
        &request.workdir,
        &request.task,
        Some(history.clone()),
    );
    request.task = told.unwrap_or(request.task);

    let started = async {
        let earlier = reported_cost(&app.state::<Sessions>(), &request).or_else(|| {
            let live = shared.lock().unwrap_or_else(|e| e.into_inner());
            live.record.cost_usd.filter(|_| request.resume.is_some())
        });
        let (harness, workdir) = (request.harness, request.workdir.clone());
        let turn = prepare(&app, request, attachments.as_ref(), rule)?;
        let notify = Arc::clone(&shared);
        blocking(move || {
            ensure_ready(harness, &workdir, hooks, || {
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
        run(&app, id, turn, Out::Live(Arc::clone(&shared)), earlier)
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
        app.state::<Arc<super::projects::Agents>>()
            .finished(&format!("session-{id}"));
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
    next_turn(app, live, rule).await;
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

/// Startet eine Sitzung ohne Desktop-Kanal (für den Mobile-Begleiter).
/// Validiert synchron und führt Vorbereitung und Prozessstart in einem Thread aus.
pub(crate) fn start_headless(
    app: tauri::AppHandle,
    request: SessionRequest,
) -> Result<u64, String> {
    // Vom Handy aus kann niemand nachfragen, deshalb gilt das Budget streng.
    let mut meter = meter(
        &app,
        &request.workdir,
        request.harness,
        "session",
        BudgetRule::Strict,
    );
    meter.allow().map_err(|stop| stop.to_string())?;
    let mut env = super::models::session_env(&app, request.harness)?.unwrap_or_default();
    env.set.extend(super::mcp::session_secrets(
        &app,
        request.harness,
        std::path::Path::new(&request.workdir),
    ));
    let command = build_command_with(&request, &env).map_err(|err| err.to_string())?;
    let harness = request.harness;
    let workdir = request.workdir.clone();
    let task = request.task.clone();

    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let id = feed.next_id();
    let agents = app.state::<Arc<super::projects::Agents>>().inner().clone();
    let key = format!("session-{id}");
    let project_dir = project_of(&workdir);

    feed.started(
        id,
        &task,
        super::link::FeedJob {
            project: project_dir.clone(),
            place: Place::Session,
            record: None,
            part: false,
        },
    );
    agents.started(key.clone(), "session", project_dir, &task);

    std::thread::spawn(move || {
        let ready = ensure_ready(harness, &workdir, false, || {
            feed.publish(
                id,
                &SessionEvent::Notice {
                    message: "Der Agent wird vorbereitet …".into(),
                },
            );
        });
        if let Err(message) = ready {
            agents.finished(&key);
            feed.publish(
                id,
                &SessionEvent::Finished {
                    success: false,
                    summary: message,
                    session_id: None,
                    cost_usd: None,
                    tokens: None,
                },
            );
            return;
        }
        let feed_ev = Arc::clone(&feed);
        let agents_ev = Arc::clone(&agents);
        let key_ev = key.clone();
        let started = SessionProcess::start_command(&command, move |event| {
            feed_ev.publish(id, &event);
            if let SessionEvent::Started { model: Some(m), .. } = &event {
                meter.uses(m);
            }
            if let SessionEvent::Finished {
                cost_usd, tokens, ..
            } = &event
            {
                agents_ev.finished(&key_ev);
                meter.add(*cost_usd, *tokens);
                meter.finish();
            }
        });
        match started {
            Ok(process) => {
                let sessions = app.state::<Sessions>();
                if let Ok(mut running) = sessions.running.lock() {
                    running.retain(|_, p| p.is_running());
                    running.insert(id, process);
                }
            }
            Err(err) => {
                agents.finished(&key);
                let message = match err.kind() {
                    std::io::ErrorKind::NotFound => format!(
                        "{} ist nicht installiert oder nicht im PATH.",
                        harness.label()
                    ),
                    _ => format!("Der Agent konnte nicht gestartet werden: {err}"),
                };
                feed.publish(
                    id,
                    &SessionEvent::Finished {
                        success: false,
                        summary: message,
                        session_id: None,
                        cost_usd: None,
                        tokens: None,
                    },
                );
            }
        }
    });

    Ok(id)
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
