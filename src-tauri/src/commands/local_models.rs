//! Lokales Modell in einem Schritt (ADR-0068). Das Einrichten dauert je nach
//! Leitung Minuten bis Stunden und läuft im Hintergrund weiter, wenn man den
//! Bereich verlässt; die Oberfläche fragt den Stand ab.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::diagnostics::fault;
use devwerft_core::forge::UreqClient;
use devwerft_core::harness::HarnessKind;
use devwerft_core::inbox::{Item, sources};
use devwerft_core::models::local::{
    Config, LocalError, LocalModels, Outcome, Overview, Phase, SetupEvent, SetupRequest,
};
use devwerft_core::models::{CheckEvent, CheckStep, Grade, ModelError, ModelStore, StepKind};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use super::forge::Keyring;
use super::history::now;
use super::inbox;
use super::models::{ModelChecks, look, models_file};

pub struct LocalSetup {
    models: LocalModels,
    /// Der laufende oder zuletzt beendete Durchgang.
    run: Mutex<Option<Run>>,
}

struct Run {
    status: Status,
    stop: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    model: String,
    harness: HarnessKind,
    running: bool,
    phase: Option<Phase>,
    /// Geladene Byte in dieser Phase.
    done: u64,
    total: u64,
    checking: Option<StepKind>,
    steps: Vec<CheckStep>,
    outcome: Option<Outcome>,
    error: Option<String>,
    /// Vom Nutzer angehalten, kein Fehler.
    stopped: bool,
}

impl Status {
    fn new(request: &SetupRequest) -> Self {
        Self {
            model: request.model.clone(),
            harness: request.harness,
            running: true,
            phase: None,
            done: 0,
            total: 0,
            checking: None,
            steps: Vec::new(),
            outcome: None,
            error: None,
            stopped: false,
        }
    }

    fn note(&mut self, event: SetupEvent) {
        match event {
            SetupEvent::Phase { phase } => {
                self.phase = Some(phase);
                (self.done, self.total) = (0, 0);
            }
            SetupEvent::Bytes { done, total } => (self.done, self.total) = (done, total),
            SetupEvent::Check {
                event: CheckEvent::Started { kind },
            } => self.checking = Some(kind),
            SetupEvent::Check {
                event: CheckEvent::Step { step },
            } => self.steps.push(step),
        }
    }

    fn finish(&mut self, result: Result<Outcome, LocalError>) {
        self.running = false;
        match result {
            Ok(outcome) => self.outcome = Some(outcome),
            Err(LocalError::Stopped) => self.stopped = true,
            Err(err) => self.error = Some(err.to_string()),
        }
    }
}

/// Was der Posteingang erfährt. Das Laden dauert oft Stunden, da sieht niemand zu.
fn news(status: &Status, name: &str, at: i64) -> Option<Item> {
    let problem = match (&status.outcome, &status.error) {
        // Was genau stört, steht unter „Modelle“ in der Sprache der Oberfläche.
        (Some(outcome), _) if outcome.grade == Grade::Bad => Some(""),
        (Some(_), _) => None,
        (None, Some(error)) => Some(error.as_str()),
        // Selbst angehalten, das weiß der Mensch schon.
        (None, None) => return None,
    };
    Some(sources::local_model(&status.model, name, problem, at))
}

/// Zum Ausprobieren in Entwicklungsständen: andere Modelle und ein gedachter
/// Rechner aus einer Datei.
#[cfg(debug_assertions)]
fn rehearse(config: &mut Config) {
    #[derive(serde::Deserialize)]
    struct Rehearsal {
        catalog: Option<Vec<devwerft_core::models::local::LocalModel>>,
        hardware: Option<devwerft_core::models::local::Hardware>,
        #[serde(default)]
        free_space: u64,
    }
    let Some(file) = std::env::var_os("DEVWERFT_LOCAL_REHEARSAL") else {
        return;
    };
    let read = std::fs::read_to_string(file)
        .map_err(|e| e.to_string())
        .and_then(|text| serde_json::from_str::<Rehearsal>(&text).map_err(|e| e.to_string()));
    match read {
        Ok(rehearsal) => {
            if let Some(catalog) = rehearsal.catalog {
                config.catalog = catalog;
            }
            config.machine = rehearsal.hardware.map(|h| (h, rehearsal.free_space));
        }
        Err(err) => fault("Probe-Einstellungen für lokale Modelle unlesbar", err),
    }
}

pub fn create(app: &AppHandle) -> Result<LocalSetup, String> {
    // Der lokale Ordner, damit Windows die Modelle nicht zwischen Rechnern abgleicht.
    let root = app
        .path()
        .app_local_data_dir()
        .map_err(|err| err.to_string())?
        .join("lokale-modelle");
    #[allow(unused_mut)]
    let mut config = Config::new(root);
    #[cfg(debug_assertions)]
    rehearse(&mut config);
    Ok(LocalSetup {
        models: LocalModels::new(config),
        run: Mutex::default(),
    })
}

impl LocalSetup {
    pub fn is_running(&self) -> bool {
        self.lock().as_ref().is_some_and(|run| run.status.running)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Run>> {
        self.run.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn status(&self) -> Option<Status> {
        self.lock().as_ref().map(|run| run.status.clone())
    }

    fn update(&self, change: impl FnOnce(&mut Status)) {
        if let Some(run) = self.lock().as_mut() {
            change(&mut run.status);
        }
    }

    fn begin(&self, request: &SetupRequest) -> Result<Arc<AtomicBool>, LocalError> {
        let mut run = self.lock();
        if run.as_ref().is_some_and(|run| run.status.running) {
            return Err(LocalError::Busy);
        }
        let stop = Arc::new(AtomicBool::new(false));
        *run = Some(Run {
            status: Status::new(request),
            stop: Arc::clone(&stop),
        });
        Ok(stop)
    }

    /// Das Ergebnis eines gelöschten Modells stimmt nicht mehr.
    fn drop_result(&self, id: &str) {
        self.lock().take_if(|run| run.status.model == id);
    }

    fn idle(&self) -> Result<(), LocalError> {
        if self.is_running() {
            return Err(LocalError::Busy);
        }
        Ok(())
    }
}

/// Startet die eigene Laufzeit, wenn das Profil mit dieser Adresse sie braucht.
pub fn wake(app: &AppHandle, base_url: &str) -> Result<(), String> {
    app.state::<LocalSetup>()
        .models
        .wake(base_url, &Arc::default())
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn local_models_overview(app: AppHandle) -> Result<Overview, String> {
    blocking(move || Ok::<_, String>(app.state::<LocalSetup>().models.overview())).await
}

/// Beginnt mit dem Einrichten und kehrt sofort zurück.
#[tauri::command]
pub fn local_models_setup(
    app: AppHandle,
    request: SetupRequest,
    setup: State<'_, LocalSetup>,
    checks: State<'_, ModelChecks>,
) -> Result<(), String> {
    if checks.is_running() {
        return Err("Es wird gerade ein Modell geprüft. Bitte danach noch einmal starten.".into());
    }
    let file = models_file(&app)?;
    let stop = setup.begin(&request).map_err(|e| e.to_string())?;
    inbox::forget(&app, &sources::local_model_id(&request.model));
    std::thread::spawn(move || {
        /// Auch nach einem Absturz darf der nächste Versuch beginnen.
        struct Guard(AppHandle);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0
                    .state::<LocalSetup>()
                    .update(|status| status.running = false);
            }
        }
        let guard = Guard(app.clone());
        let setup = guard.0.state::<LocalSetup>();
        let store = ModelStore::new(&file, &Keyring);
        let result = setup.models.setup(
            &request,
            &store,
            &UreqClient::default(),
            &stop,
            &mut |event| setup.update(|status| status.note(event)),
        );
        if let Ok(outcome) = &result
            && outcome.assigned
        {
            // Bilder sind eine Zugabe: Das Ergebnis steht schon.
            let seen = store
                .key(&outcome.profile)
                .and_then(|key| look(&store, &outcome.profile, &key, &stop));
            if let Err(err) = seen
                && err != ModelError::Stopped
            {
                fault("Bilder nicht geprüft", err);
            }
        }
        setup.update(|status| status.finish(result));
        let name = setup.models.name(&request.model);
        if let Some(item) = setup.status().and_then(|s| news(&s, &name, now())) {
            inbox::finished(&app, item);
        }
    });
    Ok(())
}

#[tauri::command]
pub fn local_models_status(setup: State<'_, LocalSetup>) -> Option<Status> {
    setup.status()
}

#[tauri::command]
pub fn local_models_stop(setup: State<'_, LocalSetup>) {
    if let Some(run) = setup.lock().as_ref() {
        run.stop.store(true, Ordering::Relaxed);
    }
}

#[tauri::command]
pub async fn local_models_remove(app: AppHandle, id: String) -> Result<(), String> {
    let file = models_file(&app)?;
    blocking(move || {
        let setup = app.state::<LocalSetup>();
        setup.idle()?;
        setup
            .models
            .remove(&id, &ModelStore::new(&file, &Keyring))?;
        setup.drop_result(&id);
        inbox::forget(&app, &sources::local_model_id(&id));
        Ok::<_, LocalError>(())
    })
    .await
}

/// Löscht einen angefangenen Download.
#[tauri::command]
pub async fn local_models_discard(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let setup = app.state::<LocalSetup>();
        setup.idle()?;
        setup.models.discard()
    })
    .await
}

/// Öffnet Lizenz oder Nutzungsregeln eines Modells aus der Liste.
#[tauri::command]
pub fn local_models_open(
    app: AppHandle,
    id: String,
    policy: bool,
    setup: State<'_, LocalSetup>,
) -> Result<(), String> {
    let url = setup
        .models
        .page(&id, policy)
        .ok_or("Dazu gibt es keine Seite.")?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> SetupRequest {
        SetupRequest {
            model: "winzig".into(),
            harness: HarnessKind::Codex,
            accept_slow: false,
        }
    }

    #[test]
    fn stand_folgt_den_meldungen() {
        let mut status = Status::new(&request());
        status.note(SetupEvent::Phase {
            phase: Phase::Engine,
        });
        status.note(SetupEvent::Bytes { done: 5, total: 10 });
        assert_eq!((status.done, status.total), (5, 10));
        status.note(SetupEvent::Phase {
            phase: Phase::Check,
        });
        assert_eq!((status.done, status.total), (0, 0));
        status.note(SetupEvent::Check {
            event: CheckEvent::Started {
                kind: StepKind::Tools,
            },
        });
        assert_eq!(status.checking, Some(StepKind::Tools));
        status.finish(Err(LocalError::Stopped));
        assert!(status.stopped && !status.running && status.error.is_none());
        assert!(news(&status, "Winzig", 1).is_none());
        status.finish(Err(LocalError::Checksum));
        let item = news(&status, "Winzig", 1).unwrap();
        assert_eq!(item.subject, "Winzig");
        assert!(!item.detail.is_empty());
    }

    #[test]
    fn nur_ein_durchgang_gleichzeitig() {
        let dir = tempfile::tempdir().unwrap();
        let setup = LocalSetup {
            models: LocalModels::new(Config::new(dir.path().into())),
            run: Mutex::default(),
        };
        assert!(setup.idle().is_ok());
        setup.begin(&request()).unwrap();
        assert_eq!(setup.begin(&request()).unwrap_err(), LocalError::Busy);
        assert_eq!(setup.idle(), Err(LocalError::Busy));
        setup.update(|status| status.finish(Err(LocalError::Checksum)));
        assert!(setup.status().unwrap().error.is_some());
        setup.drop_result("anderes");
        assert!(setup.status().is_some());
        setup.drop_result("winzig");
        assert!(setup.status().is_none());
        assert!(setup.begin(&request()).is_ok());
    }
}
