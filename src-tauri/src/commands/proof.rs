//! Probe, ob die Tests eines Projekts etwas testen (ADR-0083). Die Kopie, in die
//! kleine Fehler kommen, liegt im Datenordner der App unter `testprobe/`, nie im
//! Projekt.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use devwerft_core::flow::Prover;
use devwerft_core::git::Repo;
use devwerft_core::hunt::Answer;
use devwerft_core::journey::PatientRunner;
use devwerft_core::project::Use;
use devwerft_core::proof::{Bench, Look, Outcome, ProofState, Reason, brief, look, prove};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::blocking;
use super::projects::Agents;

/// Ereignis an die Oberfläche, Inhalt ist der Projektordner.
const CHANGED: &str = "proof-changed";

/// So lange darf eine Probe innerhalb eines Ablaufs dauern.
const IN_FLOW: Duration = Duration::from_secs(10 * 60);
const LONGEST: u64 = 120;

/// Eine Probe, wie die Oberfläche sie sieht.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ProofView {
    state: ProofState,
    running: bool,
    /// Warum die Probe nicht zu Ende kam.
    error: Option<String>,
}

struct Entry {
    view: ProofView,
    cancel: Arc<AtomicBool>,
}

/// Laufende Proben und das letzte Ergebnis je Projekt, bis zum Ende der App.
#[derive(Default)]
pub struct Proofs(Mutex<HashMap<PathBuf, Entry>>);

impl Proofs {
    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Entry>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `None`, wenn für das Projekt schon eine Probe läuft.
    fn begin(&self, project: &Path) -> Option<Arc<AtomicBool>> {
        let mut entries = self.lock();
        if entries.get(project).is_some_and(|e| e.view.running) {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        entries.insert(
            project.to_path_buf(),
            Entry {
                view: ProofView {
                    running: true,
                    ..ProofView::default()
                },
                cancel: Arc::clone(&cancel),
            },
        );
        Some(cancel)
    }

    fn update(&self, project: &Path, change: impl FnOnce(&mut ProofView)) {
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

    fn view(&self, project: &Path) -> Option<ProofView> {
        self.lock().get(project).map(|e| e.view.clone())
    }
}

fn places(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map(|dir| dir.join("testprobe"))
        .map_err(|err| err.to_string())
}

/// Eigener Ordner je Projekt und Zweck, damit sich eine Probe von Hand und eine
/// im Ablauf nicht in die Quere kommen.
fn place(app: &AppHandle, project: &Path, purpose: &str) -> Result<PathBuf, String> {
    let mut hasher = DefaultHasher::new();
    (project, purpose).hash(&mut hasher);
    Ok(places(app)?.join(format!("{:016x}", hasher.finish())))
}

/// Räumt weg, was ein Absturz mitten in einer Probe hinterlassen hat.
pub fn sweep(app: &AppHandle) {
    let Ok(places) = places(app) else { return };
    // Vor dem ersten Start einer Probe umbenennen, damit sich beides nicht trifft.
    let old = places.with_extension("alt");
    let _ = std::fs::rename(&places, &old);
    std::thread::spawn(move || {
        if old.exists()
            && let Err(err) = std::fs::remove_dir_all(&old)
        {
            devwerft_core::diagnostics::fault("Alte Testprobe nicht entfernt", err);
        }
    });
}

struct Job<'a> {
    app: &'a AppHandle,
    project: &'a Path,
    place: &'a Path,
    base: &'a str,
    budget: Duration,
    cancel: &'a Arc<AtomicBool>,
}

fn run(job: &Job<'_>, on: &mut dyn FnMut(&ProofState)) -> Result<ProofState, String> {
    let repo = Repo::open(job.project).map_err(|e| e.to_string())?;
    // Was für Arbeitskopien eingestellt ist, passt auch hier (ADR-0076).
    let setup = super::parallel::copies(job.app)?
        .setup_commands(&repo)
        .map_err(|e| e.to_string())?;
    let bench = Bench {
        repo: &repo,
        project: job.project,
        place: job.place,
        base: job.base,
        setup,
        runner: &|limit| {
            PatientRunner::new(Arc::clone(job.cancel), limit).reading(job.place.join("stand"))
        },
        limit: super::checks::limit(job.app),
        budget: job.budget,
        cancel: job.cancel,
    };
    prove(&bench, on).map_err(|e| e.to_string())
}

/// Die Probe am Ende eines Ablaufs.
pub struct FlowProver {
    app: AppHandle,
    project: PathBuf,
    place: PathBuf,
    cancel: Arc<AtomicBool>,
}

impl FlowProver {
    pub fn new(
        app: &AppHandle,
        project: &Path,
        flow: u64,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Self, String> {
        Ok(Self {
            app: app.clone(),
            project: project.to_path_buf(),
            place: place(app, project, &format!("ablauf-{flow}"))?,
            cancel: Arc::clone(cancel),
        })
    }
}

impl Prover for FlowProver {
    fn prove(&mut self, start: &str, on: &mut dyn FnMut(&ProofState)) -> ProofState {
        let job = Job {
            app: &self.app,
            project: &self.project,
            place: &self.place,
            base: start,
            budget: IN_FLOW,
            cancel: &self.cancel,
        };
        // Der Ablauf ist fertig und geprüft, daran soll er nicht scheitern.
        run(&job, on).unwrap_or_else(|output| ProofState {
            outcome: Some(Outcome::Unusable {
                reason: Reason::Setup,
                output,
            }),
            ..ProofState::default()
        })
    }
}

/// Verlorene Tests seit Beginn der jetzigen Arbeit, ohne etwas auszuführen.
#[tauri::command]
pub async fn proof_look(project: PathBuf) -> Result<Option<Look>, String> {
    blocking(move || look(&Repo::open(&project)?, &project)).await
}

#[tauri::command]
pub fn proof_view(project: PathBuf, proofs: State<'_, Proofs>) -> Option<ProofView> {
    proofs.view(&project)
}

#[tauri::command]
pub async fn proof_start(app: AppHandle, project: PathBuf, minutes: u64) -> Result<(), String> {
    let place = place(&app, &project, "prüfen")?;
    let checked = project.clone();
    // Tests des Projekts laufen erst nach der Freigabe (ADR-0051).
    blocking(move || devwerft_core::trust::check(&checked)).await?;
    let cancel = app
        .state::<Proofs>()
        .begin(&project)
        .ok_or("Für dieses Projekt läuft schon eine Probe.")?;
    let _ = app.emit(CHANGED, &project);
    std::thread::spawn(move || {
        // Auch ohne Eintrag in der Seitenleiste bleibt der Rechner wach (ADR-0116).
        let _busy = app.state::<Arc<Agents>>().hold(&project, Use::Reads);
        let proofs = app.state::<Proofs>();
        let _done = Done {
            app: &app,
            project: &project,
        };
        let result = Repo::open(&project)
            .and_then(|repo| repo.work_base())
            .map_err(|e| e.to_string())
            .and_then(|base| base.ok_or_else(|| "Es gibt noch keinen Commit.".to_string()))
            .and_then(|base| {
                let job = Job {
                    app: &app,
                    project: &project,
                    place: &place,
                    base: &base.commit,
                    budget: Duration::from_secs(minutes.clamp(1, LONGEST) * 60),
                    cancel: &cancel,
                };
                run(&job, &mut |state| {
                    proofs.update(&project, |view| view.state = state.clone());
                    let _ = app.emit(CHANGED, &project);
                })
            });
        if let Err(err) = result {
            proofs.update(&project, |view| view.error = Some(err));
        }
    });
    Ok(())
}

/// Meldet das Ende, auch wenn der Lauf abstürzt. Sonst ließe sich nie wieder
/// eine Probe starten.
struct Done<'a> {
    app: &'a AppHandle,
    project: &'a Path,
}

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.app.state::<Proofs>().update(self.project, |view| {
            view.running = false;
            view.state.activity = None;
        });
        let _ = self.app.emit(CHANGED, self.project);
    }
}

#[tauri::command]
pub fn proof_stop(project: PathBuf, proofs: State<'_, Proofs>) {
    proofs.stop(&project);
}

/// Vergisst das Ergebnis.
#[tauri::command]
pub fn proof_clear(project: PathBuf, proofs: State<'_, Proofs>) {
    proofs.clear(&project);
}

/// Auftrag an den Agenten, die Tests nachzubessern. `None` ohne Funde.
#[tauri::command]
pub async fn proof_brief(
    app: AppHandle,
    project: PathBuf,
    answer: Answer,
) -> Result<Option<String>, String> {
    let state = app.state::<Proofs>().view(&project).map(|view| view.state);
    blocking(move || {
        let alarms = look(&Repo::open(&project)?, &project)?.map(|l| l.alarms);
        Ok::<_, devwerft_core::git::GitError>(brief(
            &alarms.unwrap_or_default(),
            state.as_ref(),
            answer,
        ))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn je_projekt_laeuft_nur_eine_probe() {
        let proofs = Proofs::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        let cancel = proofs.begin(a).unwrap();
        assert!(proofs.begin(a).is_none());
        assert!(proofs.begin(b).is_some());

        proofs.stop(a);
        assert!(cancel.load(Ordering::Relaxed));
        // Eine laufende Probe lässt sich nicht vergessen.
        proofs.clear(a);
        assert!(proofs.view(a).is_some());

        proofs.update(a, |view| view.running = false);
        proofs.clear(a);
        assert!(proofs.view(a).is_none());
        assert!(proofs.view(b).is_some());
        assert!(proofs.begin(a).is_some());
    }
}
