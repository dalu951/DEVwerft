use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;

use devwerft_core::attachments::Selection;
use devwerft_core::diagnostics;
use devwerft_core::ecc::{Readiness, Setup, SystemRunner};
use devwerft_core::harness::{
    Answer, CommandAccess, HarnessKind, SessionEvent, SessionProcess, SessionRequest,
    build_command_with, command_access,
};
use devwerft_core::history::{
    BudgetRule, HistoryError, HistoryStore, ItemRef, Kind, SessionRecord, is_valid_id,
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
    live: Mutex<HashMap<String, Arc<Mutex<Live>>>>,
    /// Zuletzt gemeldete Kosten je Unterhaltung. Wer fortsetzt, bekommt sie vom
    /// Agenten noch einmal mitgezählt (siehe `harness::own_cost`).
    reported: Mutex<HashMap<String, f64>>,
}

/// Eine laufende Sitzung mit Verlauf: der Stand und wohin Ereignisse gehen.
struct Live {
    record: SessionRecord,
    channel: Channel<SessionEvent>,
    /// Prozess-ID für `session_stop`.
    process: u64,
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
    on_event: Channel<SessionEvent>,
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
    let mut meter = meter(
        &app,
        &request.workdir,
        request.harness,
        "session",
        rule(over_budget),
    );
    meter.allow().map_err(|stop| stop.to_string())?;
    // Eigenes Modell-Backend, falls für dieses Harness eines gewählt ist.
    let mut env = super::models::session_env(&app, request.harness)?.unwrap_or_default();
    // Geheime Werte der MCP-Server nur für diesen Agenten und dieses Projekt (ADR-0022).
    env.set.extend(super::mcp::session_secrets(
        &app,
        request.harness,
        std::path::Path::new(&request.workdir),
    ));
    let store = HistoryStore::new(&history_dir(&app)?);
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
    request.attachments = super::attachments::resolve(&app, request.harness, attachments.as_ref())?;
    let command = build_command_with(&request, &env).map_err(|err| err.to_string())?;
    let harness = request.harness;
    let workdir = request.workdir.clone();

    let notify = on_event.clone();
    blocking(move || {
        ensure_ready(harness, &workdir, hooks, || {
            let _ = notify.send(SessionEvent::Notice {
                message: "Der Agent wird vorbereitet …".into(),
            });
        })
    })
    .await?;

    // Das gekoppelte Handy sieht dieselben Ereignisse (ADR-0015).
    let feed = app.state::<Arc<super::link::SessionFeed>>().inner().clone();
    let id = feed.next_id();
    // Verlauf: vorhandene Sitzung fortsetzen oder neu anlegen.
    let profile_model = super::models::model_name(&app, harness);
    let mut earlier_cost = request
        .resume
        .as_ref()
        .and_then(|id| sessions.reported.lock().ok()?.get(id).copied());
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
                record.model.clone_from(&profile_model);
            }
            record.begin_turn(&request.task, now());
            if let Some(chosen) = &attachments {
                record.attach(chosen);
            }
            if let Err(err) = store.save(&record) {
                diagnostics::fault("Verlauf nicht gespeichert", err);
            }
            let live = Arc::new(Mutex::new(Live {
                record,
                channel: on_event.clone(),
                process: id,
            }));
            sessions
                .live
                .lock()
                .map_err(|e| e.to_string())?
                .insert(hid.clone(), Arc::clone(&live));
            Some(live)
        }
        None => None,
    };

    let project_dir = project_of(&request.workdir);
    feed.started(
        id,
        &request.task,
        super::link::FeedJob {
            // Arbeitskopien gehören zu „Parallel“ (ADR-0019).
            place: if project_dir == request.workdir {
                Place::Session
            } else {
                Place::Parallel
            },
            project: project_dir.clone(),
            record: history_id.clone(),
            part: false,
        },
    );
    // Für Startseite und Seitenleiste: wer arbeitet gerade in welchem Projekt.
    let agents = app.state::<Arc<super::projects::Agents>>().inner().clone();
    let key = format!("session-{id}");
    // Arbeitet der Agent in einer Arbeitskopie (ADR-0019), zählt er zum Projekt.
    agents.started(key.clone(), "session", project_dir, &request.task);
    let tracker = Arc::clone(&agents);
    let handle = app.clone();
    let history = history_id.clone();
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
        feed.publish(id, &event);
        if let SessionEvent::Started { model: Some(m), .. } = &event {
            meter.uses(m);
        }
        let finished = matches!(event, SessionEvent::Finished { .. });
        if let SessionEvent::Finished {
            cost_usd, tokens, ..
        } = &event
        {
            agents.finished(&key);
            meter.add(*cost_usd, *tokens);
            meter.finish();
        }
        match &live {
            Some(live) => {
                // Unter derselben Sperre wie `session_attach`, damit beim
                // Wiederanhängen kein Ereignis verloren geht.
                let Ok(mut live) = live.lock() else { return };
                live.record.apply(&event, now());
                if (finished || matches!(event, SessionEvent::Started { .. }))
                    && let Err(err) = store.save(&live.record)
                {
                    diagnostics::fault("Verlauf nicht gespeichert", err);
                }
                let _ = live.channel.send(event);
            }
            None => {
                let _ = on_event.send(event);
            }
        }
        if finished
            && let Some(history) = &history
            && let Ok(mut map) = handle.state::<Sessions>().live.lock()
        {
            map.remove(history);
        }
    })
    .map_err(|err| {
        tracker.finished(&format!("session-{id}"));
        if let Some(history) = &history_id
            && let Ok(mut map) = sessions.live.lock()
        {
            map.remove(history);
        }
        match err.kind() {
            std::io::ErrorKind::NotFound => format!(
                "{} ist nicht installiert oder nicht im PATH.",
                request.harness.label()
            ),
            _ => format!("Der Agent konnte nicht gestartet werden: {err}"),
        }
    })?;

    let mut running = sessions.running.lock().map_err(|e| e.to_string())?;
    running.retain(|_, p| p.is_running());
    running.insert(id, process);
    Ok(id)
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
    on_event: Channel<SessionEvent>,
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
