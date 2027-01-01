//! Hält den Rechner wach, solange Agenten arbeiten (ADR-0116) oder ein Bau
//! vorgemerkt ist (ADR-0149).

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use devwerft_core::awake::{AwakeStore, Computer, Keeper, Settings, State};
use devwerft_core::diagnostics::fault;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::link::SessionFeed;
use super::projects::Agents;

const CHANGED: &str = "awake-changed";

#[derive(Default)]
pub struct Awake {
    state: Mutex<State>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    enabled: bool,
    #[serde(flatten)]
    state: State,
}

fn store(app: &AppHandle) -> Result<AwakeStore, String> {
    app.path()
        .app_config_dir()
        .map(|dir| AwakeStore::new(dir.join("wachhalten.json")))
        .map_err(|err| err.to_string())
}

fn settings(app: &AppHandle) -> Settings {
    store(app).map(|store| store.load()).unwrap_or_default()
}

/// Ein eigener Thread hält die Sperre. Mit der App endet auch sie.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let agents = app.state::<Arc<Agents>>().inner().clone();
        let feed = app.state::<Arc<SessionFeed>>().inner().clone();
        let mut keeper = Keeper::new(Computer);
        loop {
            let working = agents.working(&feed.asking()) || super::journey::awaits_start(&app);
            let state = keeper.settle(settings(&app).enabled, working, SystemTime::now());
            let next = keeper.next_look(&state, working);
            show(&app, state);
            agents.watch(next);
        }
    });
}

fn show(app: &AppHandle, state: State) {
    let awake = app.state::<Awake>();
    let mut current = awake.state.lock().unwrap_or_else(|e| e.into_inner());
    if *current == state {
        return;
    }
    if let State::Failed { reason } = &state {
        fault("Der Rechner lässt sich nicht wach halten", reason);
    }
    *current = state;
    drop(current);
    let _ = app.emit(CHANGED, ());
}

#[tauri::command]
pub async fn awake_status(app: AppHandle) -> Result<Status, String> {
    blocking(move || {
        let awake = app.state::<Awake>();
        let state = awake.state.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(Status {
            enabled: settings(&app).enabled,
            state: state.clone(),
        })
    })
    .await
}

#[tauri::command]
pub async fn awake_save(app: AppHandle, enabled: bool) -> Result<(), String> {
    blocking(move || {
        store(&app)?
            .save(Settings { enabled })
            .map_err(|err| err.to_string())?;
        app.state::<Arc<Agents>>().stir();
        Ok::<_, String>(())
    })
    .await
}
