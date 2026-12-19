use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use std::path::Path;

use devwerft_core::ecc::{Readiness, Setup, SystemRunner};
use devwerft_core::harness::{
    HarnessKind, SessionEvent, SessionProcess, SessionRequest, build_command_with,
};
use tauri::ipc::Channel;
use tauri::{Manager, State};

use super::blocking;

/// Laufende Agenten-Sitzungen, nach ID.
#[derive(Default)]
pub struct Sessions {
    next: AtomicU64,
    running: Mutex<HashMap<u64, SessionProcess>>,
}

/// Startet eine Sitzung. Fehlt die Einrichtung, holt Devwerft sie vorher
/// selbst nach (ADR-0008). Alle Ereignisse gehen über `on_event` an die
/// Oberfläche.
#[tauri::command]
pub async fn session_start(
    app: tauri::AppHandle,
    request: SessionRequest,
    hooks: bool,
    on_event: Channel<SessionEvent>,
    sessions: State<'_, Sessions>,
) -> Result<u64, String> {
    // Eigenes Modell-Backend, falls für dieses Harness eines gewählt ist.
    let env = super::models::session_env(&app, request.harness)?.unwrap_or_default();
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

    let id = sessions.next.fetch_add(1, Ordering::Relaxed);
    // Das gekoppelte Handy sieht dieselben Ereignisse (ADR-0015).
    let feed = app
        .state::<std::sync::Arc<super::link::SessionFeed>>()
        .inner()
        .clone();
    feed.started(id, &request.task);
    // Für Startseite und Seitenleiste: wer arbeitet gerade in welchem Projekt.
    let agents = app
        .state::<std::sync::Arc<super::projects::Agents>>()
        .inner()
        .clone();
    let key = format!("session-{id}");
    // Arbeitet der Agent in einer Arbeitskopie (ADR-0019), zählt er zum Projekt.
    let project_dir = devwerft_core::git::Repo::open(&request.workdir)
        .and_then(|repo| repo.main_root())
        .unwrap_or_else(|_| request.workdir.clone());
    agents.started(key.clone(), "session", project_dir, &request.task);
    let tracker = std::sync::Arc::clone(&agents);
    let process = SessionProcess::start_command(&command, move |event| {
        feed.publish(id, &event);
        if matches!(event, SessionEvent::Finished { .. }) {
            agents.finished(&key);
        }
        let _ = on_event.send(event);
    })
    .map_err(|err| {
        tracker.finished(&format!("session-{id}"));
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

#[tauri::command]
pub fn session_stop(id: u64, sessions: State<'_, Sessions>) -> Result<(), String> {
    let running = sessions.running.lock().map_err(|e| e.to_string())?;
    if let Some(process) = running.get(&id) {
        process.stop();
    }
    Ok(())
}

/// Prüft die Einrichtung des Harness für `workdir` und holt sie bei Bedarf
/// selbst nach (ADR-0008, ADR-0017). `preparing` wird aufgerufen, bevor
/// eingerichtet wird.
pub fn ensure_ready(
    harness: HarnessKind,
    workdir: &Path,
    hooks: bool,
    preparing: impl FnOnce(),
) -> Result<(), String> {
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
