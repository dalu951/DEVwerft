//! Geführte Fehlersuche über Commits (ADR-0080). Die alten Stände liegen im
//! Datenordner der App unter `fehlersuche/`, nie im Projekt.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use devwerft_core::git::Repo;
use devwerft_core::hunt::{Answer, Hunt, HuntRequest, HuntState, Options, brief, hunt, options};
use devwerft_core::project::Use;
use devwerft_core::sandbox::{self, Level};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::projects::Agents;

/// Ereignis an die Oberfläche, Inhalt ist der Projektordner.
const CHANGED: &str = "hunt-changed";

/// Eine Suche, wie die Oberfläche sie sieht.
#[derive(Debug, Clone, Serialize)]
pub struct HuntView {
    request: HuntRequest,
    state: HuntState,
    running: bool,
    /// Warum die Suche nicht zu Ende kam.
    error: Option<String>,
}

struct Entry {
    view: HuntView,
    cancel: Arc<AtomicBool>,
}

/// Laufende Suchen und das letzte Ergebnis je Projekt, bis zum Ende der App.
#[derive(Default)]
pub struct Hunts(Mutex<HashMap<PathBuf, Entry>>);

impl Hunts {
    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Entry>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `None`, wenn für das Projekt schon eine Suche läuft.
    fn begin(&self, project: &Path, request: &HuntRequest) -> Option<Arc<AtomicBool>> {
        let mut entries = self.lock();
        if entries.get(project).is_some_and(|e| e.view.running) {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        entries.insert(
            project.to_path_buf(),
            Entry {
                view: HuntView {
                    request: request.clone(),
                    state: HuntState::default(),
                    running: true,
                    error: None,
                },
                cancel: Arc::clone(&cancel),
            },
        );
        Some(cancel)
    }

    fn update(&self, project: &Path, change: impl FnOnce(&mut HuntView)) {
        if let Some(entry) = self.lock().get_mut(project) {
            change(&mut entry.view);
        }
    }

    fn stop(&self, project: &Path) {
        if let Some(entry) = self.lock().get(project) {
            entry.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn clear(&self, project: &Path) {
        self.lock().retain(|p, e| p != project || e.view.running);
    }

    fn view(&self, project: &Path) -> Option<HuntView> {
        self.lock().get(project).map(|e| e.view.clone())
    }
}

fn places(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|dir| dir.join("fehlersuche"))
        .map_err(|err| err.to_string())
}

fn place(app: &AppHandle, project: &Path) -> Result<PathBuf, String> {
    let mut hasher = DefaultHasher::new();
    project.hash(&mut hasher);
    Ok(places(app)?.join(format!("{:016x}", hasher.finish())))
}

/// Räumt weg, was ein Absturz mitten in einer Suche hinterlassen hat.
pub fn sweep(app: &AppHandle) {
    let Ok(places) = places(app) else { return };
    // Vor dem ersten Start einer Suche umbenennen, damit sich beides nicht trifft.
    let old = places.with_extension("alt");
    let _ = std::fs::rename(&places, &old);
    std::thread::spawn(move || {
        if old.exists()
            && let Err(err) = std::fs::remove_dir_all(&old)
        {
            devwerft_core::diagnostics::fault("Alte Fehlersuche nicht entfernt", err);
        }
    });
}

/// Womit das Formular beginnt.
#[derive(Debug, Serialize)]
pub struct HuntOptions {
    #[serde(flatten)]
    found: Options,
    setup: String,
    carry: Vec<String>,
    level: Level,
}

#[tauri::command]
pub async fn hunt_options(app: AppHandle, project: PathBuf) -> Result<HuntOptions, String> {
    let copies = super::parallel::copies(&app)?;
    blocking(move || {
        let repo = Repo::open(&project).map_err(|e| e.to_string())?;
        // Was für Arbeitskopien eingestellt ist, passt auch hier (ADR-0076).
        let (setup, carry) = match copies.settings(&repo).map_err(|e| e.to_string())? {
            Some(saved) => (saved.setup, saved.carry),
            None => (
                copies.suggest(&repo).map_err(|e| e.to_string())?.setup,
                Vec::new(),
            ),
        };
        Ok::<_, String>(HuntOptions {
            found: options(&repo, &project).map_err(|e| e.to_string())?,
            setup,
            carry,
            level: sandbox::detect(),
        })
    })
    .await
}

#[tauri::command]
pub fn hunt_view(project: PathBuf, hunts: State<'_, Hunts>) -> Option<HuntView> {
    hunts.view(&project)
}

#[tauri::command]
pub async fn hunt_start(
    app: AppHandle,
    project: PathBuf,
    request: HuntRequest,
) -> Result<(), String> {
    let place = place(&app, &project)?;
    let checked = project.clone();
    // Tests und Skripte des Projekts laufen erst nach der Freigabe (ADR-0051).
    blocking(move || devwerft_core::trust::check(&checked)).await?;
    let cancel = app
        .state::<Hunts>()
        .begin(&project, &request)
        .ok_or("Für dieses Projekt läuft schon eine Fehlersuche.")?;
    let _ = app.emit(CHANGED, &project);
    std::thread::spawn(move || {
        // Auch ohne Eintrag in der Seitenleiste bleibt der Rechner wach (ADR-0116).
        let _busy = app.state::<Arc<Agents>>().hold(&project, Use::Reads);
        let hunts = app.state::<Hunts>();
        let _done = Done {
            app: &app,
            project: &project,
        };
        let runner = super::checks::runner(&app, &cancel).reading(place.join("stand"));
        let result = Repo::open(&project)
            .map_err(|e| e.to_string())
            .and_then(|repo| {
                let job = Hunt {
                    repo: &repo,
                    project: &project,
                    place: &place,
                    runner: &runner,
                    cancel: &cancel,
                };
                hunt(&job, &request, &mut |state| {
                    hunts.update(&project, |view| view.state = state.clone());
                    let _ = app.emit(CHANGED, &project);
                })
                .map_err(|e| e.to_string())
            });
        if let Err(err) = result {
            hunts.update(&project, |view| view.error = Some(err));
        }
    });
    Ok(())
}

/// Meldet das Ende, auch wenn der Lauf abstürzt. Sonst ließe sich nie wieder
/// eine Suche starten.
struct Done<'a> {
    app: &'a AppHandle,
    project: &'a Path,
}

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.app.state::<Hunts>().update(self.project, |view| {
            view.running = false;
            view.state.activity = None;
            view.state.current = None;
        });
        let _ = self.app.emit(CHANGED, self.project);
    }
}

#[tauri::command]
pub fn hunt_stop(project: PathBuf, hunts: State<'_, Hunts>) {
    hunts.stop(&project);
}

/// Vergisst das Ergebnis, damit das Formular wieder erscheint.
#[tauri::command]
pub fn hunt_clear(project: PathBuf, hunts: State<'_, Hunts>) {
    hunts.clear(&project);
}

/// Auftrag an den Agenten, den Fund zu erklären.
#[tauri::command]
pub async fn hunt_brief(
    app: AppHandle,
    project: PathBuf,
    answer: Answer,
) -> Result<Option<String>, String> {
    let Some(view) = app.state::<Hunts>().view(&project) else {
        return Ok(None);
    };
    blocking(move || {
        let repo = Repo::open(&project)?;
        brief(&repo, &view.request, &view.state, answer)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn je_projekt_laeuft_nur_eine_suche() {
        let hunts = Hunts::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let request = HuntRequest::default();
        let cancel = hunts.begin(a, &request).unwrap();
        assert!(hunts.begin(a, &request).is_none());
        assert!(hunts.begin(b, &request).is_some());

        hunts.stop(a);
        assert!(cancel.load(Ordering::Relaxed));
        // Eine laufende Suche lässt sich nicht vergessen.
        hunts.clear(a);
        assert!(hunts.view(a).is_some());

        hunts.update(a, |view| view.running = false);
        hunts.clear(a);
        assert!(hunts.view(a).is_none());
        assert!(hunts.view(b).is_some());
        assert!(hunts.begin(a, &request).is_some());
    }
}
