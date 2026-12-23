//! Sicherung und Spiegel (ADR-0042): Zeitplan im Hintergrund, Wiederherstellung,
//! Kopien bei weiteren Git-Diensten und die Daten der App.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_core::backup::{
    AppData, AppDirs, BackupError, BackupState, BackupStore, DAILY_FOLDER, FOLDER_NAME, Interval,
    Mirror, MirrorOutcome, ProjectBackup, SavedProject, back_up, local_refs, restore, run_mirror,
    save_daily, saved_projects,
};
use devwerft_core::care::parse_remote;
use devwerft_core::forge::{AccountStore, MAX_LIST_LIMIT, PoliteClient, auth_for_url, client_for};
use devwerft_core::git::{Repo, slugify};
use devwerft_core::project::ProjectEntry;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use super::care::{now, today};
use super::forge::{Keyring, accounts_file};
use super::projects::{Agents, registry};
use super::{autopilot, blocking};

/// Ereignis an die Oberfläche, wenn sich an Sicherung oder Spiegeln etwas ändert.
const CHANGED: &str = "backup-changed";
const TICK: Duration = Duration::from_secs(60);

/// Was gerade läuft, damit nichts doppelt läuft: Projektpfad oder Spiegel-ID.
#[derive(Default)]
pub struct Backups {
    running: Mutex<HashSet<String>>,
}

/// Gibt den Platz beim Verlassen wieder frei, auch nach einem Fehler.
struct Turn<'a> {
    owner: &'a Backups,
    key: String,
}

impl Backups {
    fn begin(&self, key: &str) -> Option<Turn<'_>> {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        running.insert(key.to_string()).then(|| Turn {
            owner: self,
            key: key.to_string(),
        })
    }

    fn list(&self) -> Vec<String> {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        running.iter().cloned().collect()
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut running = self.owner.running.lock().unwrap_or_else(|e| e.into_inner());
        running.remove(&self.key);
    }
}

fn dirs(app: &AppHandle) -> Result<AppDirs, String> {
    let path = app.path();
    Ok(AppDirs {
        config: path.app_config_dir().map_err(|e| e.to_string())?,
        data: path.app_data_dir().map_err(|e| e.to_string())?,
    })
}

fn store(app: &AppHandle) -> Result<BackupStore, String> {
    Ok(BackupStore::new(&dirs(app)?.config.join("backup.json")))
}

fn load(app: &AppHandle) -> Result<BackupState, String> {
    store(app)?.load().map_err(|e| e.to_string())
}

/// Der Sicherungsordner. Nur der eigene Standardordner wird angelegt: Fehlt ein
/// gewählter, ist meist das Laufwerk nicht da, und die Sicherung soll nicht
/// unbemerkt woanders landen.
fn folder(app: &AppHandle, state: &BackupState) -> Result<PathBuf, String> {
    if let Some(folder) = &state.folder {
        return Ok(folder.clone());
    }
    let folder = dirs(app)?.data.join("sicherungen");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    Ok(folder)
}

#[derive(Debug, Serialize)]
pub struct ProjectState {
    pub name: String,
    pub path: PathBuf,
    pub missing: bool,
    #[serde(flatten)]
    pub backup: ProjectBackup,
}

#[derive(Debug, Serialize)]
pub struct BackupOverview {
    pub enabled: bool,
    pub interval: Interval,
    pub folder: PathBuf,
    pub custom_folder: bool,
    pub app_data_folder: PathBuf,
    /// Warum der Sicherungsordner gerade nicht nutzbar ist.
    pub problem: Option<String>,
    pub projects: Vec<ProjectState>,
    /// Alles im Sicherungsordner, auch von Projekten, die es nicht mehr gibt.
    pub saved: Vec<SavedProject>,
    pub running: Vec<String>,
    /// Der Autopilot ist angehalten: Spiegel laufen dann nur von Hand.
    pub mirrors_paused: bool,
}

#[tauri::command]
pub async fn backup_overview(app: AppHandle) -> Result<BackupOverview, String> {
    blocking(move || {
        let state = load(&app)?;
        let folder = folder(&app, &state)?;
        let (saved, problem) = match saved_projects(&folder) {
            Ok(saved) => (saved, None),
            Err(err) => (Vec::new(), Some(err.to_string())),
        };
        let projects = registry(&app)?.view().map_err(|e| e.to_string())?.projects;
        Ok::<_, String>(BackupOverview {
            enabled: state.enabled,
            interval: state.interval,
            custom_folder: state.folder.is_some(),
            app_data_folder: folder.join(DAILY_FOLDER),
            folder,
            problem,
            projects: projects
                .into_iter()
                .map(|p| ProjectState {
                    backup: state
                        .projects
                        .get(p.path.to_string_lossy().as_ref())
                        .cloned()
                        .unwrap_or_default(),
                    name: p.name,
                    path: p.path,
                    missing: p.missing,
                })
                .collect(),
            saved,
            running: app.state::<Backups>().list(),
            mirrors_paused: autopilot::paused(&app),
        })
    })
    .await
}

fn change<T>(app: &AppHandle, edit: impl FnOnce(&mut BackupState) -> T) -> Result<T, String> {
    let out = store(app)?.update(edit).map_err(|e| e.to_string())?;
    let _ = app.emit(CHANGED, ());
    Ok(out)
}

#[tauri::command]
pub async fn backup_settings_save(
    app: AppHandle,
    enabled: bool,
    interval: Interval,
) -> Result<(), String> {
    change(&app, |state| {
        state.enabled = enabled;
        state.interval = interval;
    })
}

/// Wählt den Sicherungsordner, `None` für den Standard. Bisherige Sicherungen
/// bleiben am alten Ort liegen.
#[tauri::command]
pub async fn backup_set_folder(app: AppHandle, path: Option<String>) -> Result<(), String> {
    blocking(move || {
        let chosen = match path {
            None => None,
            Some(path) => {
                let base = PathBuf::from(path);
                if !base.is_dir() {
                    return Err(BackupError::FolderMissing(base.display().to_string()).to_string());
                }
                let real = base.canonicalize().map_err(|e| e.to_string())?;
                let projects = registry(&app)?.view().map_err(|e| e.to_string())?.projects;
                if let Some(p) = projects
                    .iter()
                    .find(|p| p.path.canonicalize().is_ok_and(|p| real.starts_with(p)))
                {
                    return Err(BackupError::FolderInProject(p.name.clone()).to_string());
                }
                // Wer den Unterordner selbst wählt, meint denselben Ort.
                let folder = if base.file_name().is_some_and(|n| n == FOLDER_NAME) {
                    base
                } else {
                    base.join(FOLDER_NAME)
                };
                std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                Some(folder)
            }
        };
        change(&app, |state| {
            state.folder = chosen;
            // Am neuen Ort beim nächsten Blick alles frisch sichern.
            for project in state.projects.values_mut() {
                project.last_try = 0;
                project.last_ok = None;
                project.error = None;
            }
        })
    })
    .await
}

#[tauri::command]
pub async fn backup_exclude(app: AppHandle, path: String, excluded: bool) -> Result<(), String> {
    change(&app, |state| {
        let project = state.projects.entry(path).or_default();
        project.excluded = excluded;
        project.error = None;
    })
}

fn notify(app: &AppHandle, title: String, body: String) {
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Sichert ein Projekt und hält das Ergebnis fest. `None`, wenn es schon läuft.
fn back_up_one(app: &AppHandle, name: &str, path: &Path) -> Option<Result<(), String>> {
    let key = path.to_string_lossy().into_owned();
    let backups = app.state::<Backups>();
    let turn = backups.begin(&key)?;
    let _ = app.emit(CHANGED, ());
    let result = load(app)
        .and_then(|state| folder(app, &state))
        .and_then(|folder| back_up(path, name, &folder, now()).map_err(|e| e.to_string()))
        .map(|_| ());
    let recorded = store(app).and_then(|s| {
        s.record_backup(&key, now(), result.clone().err())
            .map_err(|e| e.to_string())
    });
    drop(turn);
    let _ = app.emit(CHANGED, ());
    if let (Ok(true), Err(err)) = (&recorded, &result) {
        notify(app, format!("{name}: nicht gesichert"), err.clone());
    }
    Some(result.and(recorded.map(|_| ())))
}

fn save_app_data(app: &AppHandle) -> Result<(), String> {
    let folder = folder(app, &load(app)?)?;
    AppData::collect(&dirs(app)?, false, &version(app), now())
        .and_then(|data| save_daily(&folder, &data, &today()))
        .map_err(|e| e.to_string())
}

fn version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// „Jetzt sichern“ für ein Projekt oder für alle.
#[tauri::command]
pub async fn backup_run(app: AppHandle, path: Option<String>) -> Result<(), String> {
    blocking(move || {
        let state = load(&app)?;
        let projects = registry(&app)?.view().map_err(|e| e.to_string())?.projects;
        let mut problems = Vec::new();
        for project in projects {
            let key = project.path.to_string_lossy().into_owned();
            let wanted = match &path {
                Some(path) => *path == key,
                None => !project.missing && !state.projects.get(&key).is_some_and(|p| p.excluded),
            };
            if wanted && let Some(Err(err)) = back_up_one(&app, &project.name, &project.path) {
                problems.push(format!("{}: {err}", project.name));
            }
        }
        if let Err(err) = save_app_data(&app) {
            problems.push(format!("App-Daten: {err}"));
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("\n"))
        }
    })
    .await
}

/// Stellt einen Stand in einem neuen Ordner unter `parent` her und nimmt ihn
/// als Projekt auf.
#[tauri::command]
pub async fn backup_restore(
    app: AppHandle,
    dir: PathBuf,
    time: i64,
    parent: String,
) -> Result<ProjectEntry, String> {
    blocking(move || {
        let folder = folder(&app, &load(&app)?)?;
        // Nur was wirklich im Sicherungsordner liegt.
        let saved = saved_projects(&folder)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|p| p.dir == dir)
            .ok_or_else(|| BackupError::UnknownStand.to_string())?;
        let dest = free_folder(Path::new(&parent), &saved.path);
        restore(&saved.dir, time, &dest).map_err(|e| e.to_string())?;
        let name = if dest == saved.path {
            saved.name
        } else {
            format!("{} (wiederhergestellt)", saved.name)
        };
        registry(&app)?
            .add(&dest, Some(&name), now())
            .map_err(|e| e.to_string())
    })
    .await
}

/// Freier Ordnername nach dem Vorbild des alten, der auch von einem anderen
/// Betriebssystem stammen kann.
fn free_folder(parent: &Path, old: &Path) -> PathBuf {
    let old = old.to_string_lossy();
    let base = old
        .rsplit(['/', '\\'])
        .find(|p| !p.is_empty())
        .unwrap_or("projekt");
    std::iter::once(base.to_string())
        .chain(std::iter::once(format!("{base}-wiederhergestellt")))
        .chain((2..).map(|n| format!("{base}-wiederhergestellt-{n}")))
        .map(|name| parent.join(name))
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .unwrap_or_else(|| parent.join(base))
}

/// Gleicht einen Spiegel ab, ohne das Ergebnis festzuhalten.
fn sync(app: &AppHandle, path: &str, mirror: &Mirror) -> Result<MirrorOutcome, BackupError> {
    let git = |e: String| BackupError::Git(e);
    let file = accounts_file(app).map_err(git)?;
    let accounts = AccountStore::new(&file, &Keyring);
    let account = accounts
        .find(&mirror.account_id)
        .map_err(|e| git(e.to_string()))?;
    let token = accounts.token(&account).map_err(|e| git(e.to_string()))?;
    let auth = auth_for_url(&account, &token, &mirror.url).ok_or_else(|| {
        git("Die Adresse des Ziels passt nicht zum Konto oder ist unverschlüsselt.".into())
    })?;
    run_mirror(Path::new(path), &mirror.url, Some(&auth), &mirror.pushed)
}

/// Gleicht einen eingerichteten Spiegel ab. `None`, wenn er schon läuft.
fn sync_one(app: &AppHandle, path: &str, id: &str) -> Option<Result<(), String>> {
    let backups = app.state::<Backups>();
    let turn = backups.begin(id)?;
    // Erst jetzt lesen: Ein anderer Lauf kann den Stand gerade geändert haben.
    let mirror = match load(app) {
        Ok(state) => state
            .projects
            .get(path)?
            .mirrors
            .iter()
            .find(|m| m.id == id)?
            .clone(),
        Err(err) => return Some(Err(err)),
    };
    let _ = app.emit(CHANGED, ());
    let result = sync(app, path, &mirror).map_err(|e| e.to_string());
    let recorded = store(app).and_then(|s| {
        s.record_mirror(path, id, now(), result.clone())
            .map_err(|e| e.to_string())
    });
    drop(turn);
    let _ = app.emit(CHANGED, ());
    if let Ok(true) = recorded {
        let body = match &result {
            Err(err) => err.clone(),
            Ok(out) => format!("Im Ziel anders als hier: {}", out.conflicts.join(", ")),
        };
        notify(app, format!("Spiegel {} braucht dich", mirror.repo), body);
    }
    Some(result.map(|_| ()).and(recorded.map(|_| ())))
}

/// Richtet einen Spiegel ein und überträgt sofort. Ohne `repo` entsteht ein
/// neues, privates Repository.
#[tauri::command]
pub async fn mirror_add(
    app: AppHandle,
    path: String,
    account_id: String,
    repo: Option<String>,
) -> Result<(), String> {
    blocking(move || {
        let file = accounts_file(&app)?;
        let accounts = AccountStore::new(&file, &Keyring);
        let account = accounts.find(&account_id).map_err(|e| e.to_string())?;
        let token = accounts.token(&account).map_err(|e| e.to_string())?;
        let http = PoliteClient::default();
        let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
        let project = Repo::open(Path::new(&path)).map_err(|e| e.to_string())?;
        let target = match repo {
            Some(name) => forge
                .load_repos(MAX_LIST_LIMIT)
                .map_err(|e| e.to_string())?
                .items
                .into_iter()
                .find(|r| r.full_name == name)
                .ok_or_else(|| format!("Repository nicht gefunden: {name}"))?,
            None => {
                let name = Path::new(&path)
                    .file_name()
                    .map(|n| slugify(&n.to_string_lossy()))
                    .unwrap_or_default();
                forge.create_repo(&name).map_err(|e| e.to_string())?
            }
        };
        let known = load(&app)?.projects.remove(&path).unwrap_or_default();
        let place = parse_remote(&target.clone_url);
        let own = project.remotes().map_err(|e| e.to_string())?;
        if own.iter().any(|r| parse_remote(&r.url) == place) {
            return Err("Dieses Repository ist schon ein Remote des Projekts. \
                 Ein Spiegel braucht ein eigenes Ziel."
                .into());
        }
        if known.mirrors.iter().any(|m| m.url == target.clone_url) {
            return Err("Dieser Spiegel ist schon eingerichtet.".into());
        }
        let mut mirror = Mirror {
            id: format!("{account_id}:{}", target.full_name),
            account_id,
            repo: target.full_name,
            url: target.clone_url,
            enabled: true,
            last_try: now(),
            ..Mirror::default()
        };
        // Die ID gilt je Projekt, laufen kann sie aber nur einmal insgesamt.
        mirror.id = format!("{path}:{}", mirror.id);
        match sync(&app, &path, &mirror) {
            Ok(out) => {
                mirror.last_ok = Some(now());
                mirror.pushed = out.pushed;
                mirror.conflicts = out.conflicts;
            }
            // In ein fremdes Repository wird nie geschrieben, auch später nicht.
            Err(err @ BackupError::ForeignTarget(_)) => return Err(err.to_string()),
            // Alles andere lässt sich beheben: eingerichtet lassen, Grund zeigen.
            Err(err) => mirror.error = Some(err.to_string()),
        }
        change(&app, |state| {
            state.projects.entry(path).or_default().mirrors.push(mirror)
        })
    })
    .await
}

fn edit_mirrors(
    app: &AppHandle,
    path: &str,
    edit: impl FnOnce(&mut Vec<Mirror>),
) -> Result<(), String> {
    change(app, |state| {
        if let Some(project) = state.projects.get_mut(path) {
            edit(&mut project.mirrors);
        }
    })
}

#[tauri::command]
pub async fn mirror_set_enabled(
    app: AppHandle,
    path: String,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    edit_mirrors(&app, &path, |list| {
        for mirror in list.iter_mut().filter(|m| m.id == id) {
            mirror.enabled = enabled;
        }
    })
}

/// Entfernt nur die Einrichtung. Das Repository beim Dienst bleibt.
#[tauri::command]
pub async fn mirror_remove(app: AppHandle, path: String, id: String) -> Result<(), String> {
    edit_mirrors(&app, &path, |list| list.retain(|m| m.id != id))
}

#[tauri::command]
pub async fn mirror_run(app: AppHandle, path: String, id: String) -> Result<(), String> {
    blocking(move || sync_one(&app, &path, &id).unwrap_or(Ok(()))).await
}

/// Schreibt die App-Daten in eine Datei. Gibt zurück, was weggelassen wurde.
#[tauri::command]
pub async fn app_data_export(
    app: AppHandle,
    file: String,
    with_history: bool,
    ui: BTreeMap<String, String>,
) -> Result<Vec<String>, String> {
    blocking(move || {
        let mut data = AppData::collect(&dirs(&app)?, with_history, &version(&app), now())
            .map_err(|e| e.to_string())?;
        data.ui = ui;
        let text = data.to_text().map_err(|e| e.to_string())?;
        devwerft_core::storage::write_atomic(Path::new(&file), text.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(data.left_out)
    })
    .await
}

/// Spielt App-Daten ein und gibt die Einstellungen der Oberfläche zurück. Der
/// bisherige Stand liegt danach in `vor-dem-einspielen.json` im Datenordner.
#[tauri::command]
pub async fn app_data_import(
    app: AppHandle,
    agents: State<'_, Arc<Agents>>,
    file: String,
) -> Result<BTreeMap<String, String>, String> {
    if !agents.list().is_empty() {
        return Err("Gerade arbeitet noch ein Agent. Warte, bis er fertig ist.".into());
    }
    blocking(move || {
        let dirs = dirs(&app)?;
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let data = AppData::parse(&text).map_err(|e| e.to_string())?;
        let before = AppData::collect(&dirs, true, &version(&app), now())
            .and_then(|d| d.to_text())
            .map_err(|e| e.to_string())?;
        devwerft_core::storage::write_atomic(
            &dirs.data.join("vor-dem-einspielen.json"),
            before.as_bytes(),
        )
        .map_err(|e| e.to_string())?;
        data.apply(&dirs).map_err(|e| e.to_string())?;
        Ok::<_, String>(data.ui)
    })
    .await
}

/// Startet die App neu, damit eingespielte Daten überall gelten.
#[tauri::command]
pub fn app_restart(app: AppHandle) {
    app.request_restart();
}

/// Sieht jede Minute nach, was zu sichern oder zu spiegeln ist. Verpasstes
/// wird nach dem nächsten Start nachgeholt.
pub fn start_scheduler(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(45)).await;
        loop {
            let handle = app.clone();
            let _ = blocking(move || run_due(&handle)).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

fn run_due(app: &AppHandle) -> Result<(), String> {
    let state = load(app)?;
    let mirrors_paused = autopilot::paused(app);
    let projects = registry(app)?.view().map_err(|e| e.to_string())?.projects;
    let mut saved = false;
    for project in projects.iter().filter(|p| !p.missing) {
        let key = project.path.to_string_lossy();
        let entry = state
            .projects
            .get(key.as_ref())
            .cloned()
            .unwrap_or_default();
        // Das Sichern läuft auch bei angehaltenem Autopiloten: Es verlässt den
        // Rechner nicht und ändert am Projekt nichts.
        if state.enabled && entry.is_due(state.interval, now()) {
            saved |= matches!(back_up_one(app, &project.name, &project.path), Some(Ok(())));
        }
        if mirrors_paused || entry.mirrors.iter().all(|m| !m.enabled) {
            continue;
        }
        let Ok(local) = local_refs(&project.path) else {
            continue;
        };
        for mirror in entry.mirrors.iter().filter(|m| m.is_due(&local, now())) {
            let _ = sync_one(app, &key, &mirror.id);
        }
    }
    if saved {
        save_app_data(app)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jeder_platz_ist_nur_einmal_frei() {
        let backups = Backups::default();
        let turn = backups.begin("/p").unwrap();
        assert!(backups.begin("/p").is_none());
        assert_eq!(backups.list(), ["/p"]);
        drop(turn);
        assert!(backups.begin("/p").is_some());
    }

    #[test]
    fn freier_ordner_auch_fuer_pfade_anderer_systeme() {
        let dir = std::env::temp_dir().join(format!("devwerft-frei-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("app")).unwrap();
        let free = |old: &str| free_folder(&dir, Path::new(old));
        assert_eq!(free("/home/ada/neu/"), dir.join("neu"));
        assert_eq!(free("C:\\Projekte\\spiel"), dir.join("spiel"));
        assert_eq!(free("/x/app"), dir.join("app-wiederhergestellt"));
        std::fs::create_dir_all(dir.join("app-wiederhergestellt")).unwrap();
        assert_eq!(free("/x/app"), dir.join("app-wiederhergestellt-2"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
