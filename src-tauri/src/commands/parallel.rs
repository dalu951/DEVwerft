//! Parallele Agenten in eigenen Arbeitskopien (ADR-0019, ADR-0076). Jeder Agent
//! arbeitet in einem Git-Worktree mit eigenem Branch und eigenem Port; fertige
//! Arbeit wird in den Branch des Projekts zusammengeführt.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::copies::{
    Copies, Copy, CopySettings, Created, SetupReport, SetupRun, Space, Suggestion,
};
use devwerft_core::git::{MergeOutcome, Repo};
use devwerft_core::harness::SessionRequest;
use devwerft_core::models::HarnessEnv;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use super::blocking;

/// Laufende Einrichtungen je Arbeitskopie, zum Anhalten.
#[derive(Default)]
pub struct Setups(Mutex<HashMap<PathBuf, Arc<AtomicBool>>>);

impl Setups {
    /// `None`, wenn dort schon eine Einrichtung läuft.
    fn begin(&self, path: &Path) -> Option<Running<'_>> {
        self.begin_with(path, Arc::new(AtomicBool::new(false)))
    }

    /// Wie [`Setups::begin`], hält aber über ein vorhandenes `cancel` an.
    pub(super) fn begin_with(&self, path: &Path, cancel: Arc<AtomicBool>) -> Option<Running<'_>> {
        let mut running = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if running.contains_key(path) {
            return None;
        }
        running.insert(path.to_path_buf(), Arc::clone(&cancel));
        Some(Running {
            setups: self,
            path: path.to_path_buf(),
            cancel,
        })
    }

    fn stop(&self, path: &Path) {
        let running = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cancel) = running.get(path) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Hält die Arbeitskopie belegt, bis es verworfen wird.
pub(super) struct Running<'a> {
    setups: &'a Setups,
    path: PathBuf,
    cancel: Arc<AtomicBool>,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut running = self.setups.0.lock().unwrap_or_else(|e| e.into_inner());
        running.remove(&self.path);
    }
}

/// Einstellungen und Ports, auch für die Vertrauensprüfung.
pub fn file(config: &Path) -> PathBuf {
    config.join("arbeitskopien.json")
}

pub(super) fn copies(app: &AppHandle) -> Result<Copies, String> {
    let path = app.path();
    let text = |err: tauri::Error| err.to_string();
    Ok(Copies::new(
        file(&path.app_config_dir().map_err(text)?),
        path.home_dir().map_err(text)?,
        path.app_local_data_dir()
            .map_err(text)?
            .join("arbeitskopien"),
    ))
}

/// Ergänzt einen Auftrag in einer Arbeitskopie um ihren Port und was der Agent
/// darüber wissen muss. Überall sonst ändert sich nichts.
pub fn brief(app: &AppHandle, request: &mut SessionRequest, env: &mut HarnessEnv) {
    let Ok(copies) = copies(app) else { return };
    let workdir = Path::new(&request.workdir);
    if let (Some(port), Some(note)) = (copies.port(workdir), copies.note(workdir)) {
        env.put("PORT", &port.to_string());
        request.task = format!("{}\n\n{note}", request.task);
    }
}

fn open(repo: &str) -> Result<Repo, String> {
    Repo::open(Path::new(repo)).map_err(|err| err.to_string())
}

/// Commit-Nachricht für Arbeit, die der Agent nicht selbst gesichert hat.
fn save_message(task: &str) -> String {
    let short: String = task.chars().take(72).collect();
    format!("feat: {short}")
}

/// Führt `work` an einer Arbeitskopie aus, in der gerade keine Einrichtung läuft.
async fn alone<T: Send + 'static>(
    app: AppHandle,
    repo: String,
    name: String,
    work: impl FnOnce(&Copies, &Repo, &str, &str) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    blocking(move || {
        let copies = copies(&app)?;
        let repo = open(&repo)?;
        let wt = repo.worktree(&name).map_err(|e| e.to_string())?;
        let setups = app.state::<Setups>();
        let _busy = setups
            .begin(&wt.path)
            .ok_or("Diese Arbeitskopie wird gerade eingerichtet.")?;
        work(&copies, &repo, &name, &save_message(&wt.task))
    })
    .await
}

#[tauri::command]
pub async fn parallel_list(app: AppHandle, repo: String) -> Result<Vec<Copy>, String> {
    let copies = copies(&app)?;
    blocking(move || copies.list(&open(&repo)?).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn parallel_create(
    app: AppHandle,
    repo: String,
    task: String,
    agent: String,
    base: Option<String>,
) -> Result<Created, String> {
    let copies = copies(&app)?;
    blocking(move || {
        copies
            .create(&open(&repo)?, &task, &agent, base.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

/// Sichert offene Änderungen, führt zusammen und räumt bei Erfolg die
/// Arbeitskopie samt Branch auf.
#[tauri::command]
pub async fn parallel_merge(
    app: AppHandle,
    repo: String,
    name: String,
) -> Result<MergeOutcome, String> {
    alone(app, repo, name, |copies, repo, name, message| {
        copies.merge(repo, name, message).map_err(|e| e.to_string())
    })
    .await
}

/// Nimmt Geheimdateien aus den Commits einer Arbeitskopie.
#[tauri::command]
pub async fn parallel_purge(app: AppHandle, repo: String, name: String) -> Result<(), String> {
    alone(app, repo, name, |copies, repo, name, message| {
        copies.purge(repo, name, message).map_err(|e| e.to_string())
    })
    .await
}

/// Verwirft eine Arbeitskopie. Mit `keep_branch` bleibt die Arbeit im Branch.
#[tauri::command]
pub async fn parallel_remove(
    app: AppHandle,
    repo: String,
    name: String,
    keep_branch: bool,
) -> Result<(), String> {
    alone(app, repo, name, move |copies, repo, name, message| {
        copies
            .remove(repo, name, keep_branch.then_some(message))
            .map_err(|e| e.to_string())
    })
    .await
}

/// Was beim Anlegen zur Wahl steht.
#[derive(Debug, Serialize)]
pub struct Options {
    /// `None`, solange noch nichts eingestellt ist.
    settings: Option<CopySettings>,
    suggestion: Suggestion,
    branches: Vec<String>,
    /// Im Projekt ausgecheckter Branch.
    current: Option<String>,
}

#[tauri::command]
pub async fn parallel_options(app: AppHandle, repo: String) -> Result<Options, String> {
    let copies = copies(&app)?;
    blocking(move || {
        let repo = open(&repo)?;
        let root = repo.main_root().map_err(|e| e.to_string())?;
        let main = Repo::open(&root).map_err(|e| e.to_string())?;
        Ok::<_, String>(Options {
            settings: copies.settings(&repo).map_err(|e| e.to_string())?,
            suggestion: copies.suggest(&repo).map_err(|e| e.to_string())?,
            branches: main.start_points().map_err(|e| e.to_string())?,
            current: main.info().map_err(|e| e.to_string())?.head_branch,
        })
    })
    .await
}

#[tauri::command]
pub async fn parallel_save_settings(
    app: AppHandle,
    repo: String,
    settings: CopySettings,
) -> Result<CopySettings, String> {
    let copies = copies(&app)?;
    blocking(move || {
        copies
            .save(&open(&repo)?, &settings)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Führt den Einrichtungsbefehl in der Arbeitskopie aus und wartet auf das Ende.
#[tauri::command]
pub async fn parallel_setup(
    app: AppHandle,
    repo: String,
    name: String,
) -> Result<SetupReport, String> {
    let limit = super::checks::limit(&app);
    blocking(move || {
        let copies = copies(&app)?;
        let repo = open(&repo)?;
        let wt = repo.worktree(&name).map_err(|e| e.to_string())?;
        let setups = app.state::<Setups>();
        let running = setups
            .begin(&wt.path)
            .ok_or("Diese Arbeitskopie wird gerade eingerichtet.")?;
        let run = SetupRun {
            limit,
            cancel: &running.cancel,
        };
        copies.set_up(&repo, &name, &run).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub fn parallel_setup_stop(path: PathBuf, setups: State<'_, Setups>) {
    setups.stop(&path);
}

#[tauri::command]
pub async fn parallel_space(app: AppHandle, repo: String) -> Result<Vec<Space>, String> {
    let copies = copies(&app)?;
    blocking(move || copies.space(&open(&repo)?).map_err(|e| e.to_string())).await
}

/// Löscht Pakete und Bauergebnisse einer Arbeitskopie.
#[tauri::command]
pub async fn parallel_slim(app: AppHandle, repo: String, name: String) -> Result<(), String> {
    alone(app, repo, name, |copies, repo, name, _| {
        copies.slim(repo, name).map_err(|e| e.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nachricht_wird_gekuerzt() {
        assert_eq!(save_message("Suche"), "feat: Suche");
        assert_eq!(save_message(&"x".repeat(100)).len(), 6 + 72);
    }

    #[test]
    fn je_arbeitskopie_laeuft_nur_eine_einrichtung() {
        let setups = Setups::default();
        let path = Path::new("/kopie");
        let running = setups.begin(path).unwrap();
        assert!(setups.begin(path).is_none());
        assert!(setups.begin(Path::new("/andere")).is_some());
        setups.stop(path);
        assert!(running.cancel.load(Ordering::Relaxed));
        drop(running);
        assert!(setups.begin(path).is_some());
    }
}
