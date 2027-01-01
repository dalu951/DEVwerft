//! Sicherung und Spiegel (ADR-0042): Zeitplan im Hintergrund, Wiederherstellung,
//! Kopien bei weiteren Git-Diensten und die Daten der App. Dazu das Passwort für
//! die Sicherung und die monatliche Probe des Rückwegs (ADR-0132).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD as BASE64};
use devwerft_core::backup::{
    AppData, AppDirs, BackupError, BackupState, BackupStore, DAILY_FOLDER, FOLDER_NAME, Interval,
    Key, Mirror, MirrorOutcome, ProjectBackup, Protection, Rehearsal, SavedProject, back_up,
    back_up_sealed, local_refs, locks, open_text, place_lock, project_dir, rehearse, restore,
    restore_sealed, run_mirror, same_drive, save_daily, saved_project, saved_projects, seal_folder,
    sealed_dir, sealed_project, sealed_projects, set_aside, unsealed,
};
use devwerft_core::care::parse_remote;
use devwerft_core::forge::{
    AccountStore, MAX_LIST_LIMIT, PoliteClient, SecretStore, auth_for_url, client_for,
};
use devwerft_core::git::{Repo, slugify};
use devwerft_core::project::ProjectEntry;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::care::{now, today};
use super::forge::{Keyring, accounts_file};
use super::projects::{Agents, registry};
use super::{autopilot, blocking};

/// Ereignis an die Oberfläche, wenn sich an Sicherung oder Spiegeln etwas ändert.
const CHANGED: &str = "backup-changed";
/// Platz in [`Backups`], solange Vorhandenes verschlüsselt wird.
const SEALING: &str = "verschluesseln";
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

/// Arbeitsordner für geschützte Sicherungen und Proben, außerhalb des
/// Sicherungsordners. Er liegt im Datenordner, den Agenten nicht sehen.
fn work_folder(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(dirs(app)?.data.join("sicherung-arbeit"))
}

/// Name im Schlüsselbund.
fn entry(id: &str) -> String {
    format!("sicherung:{id}")
}

fn known_key(id: &str) -> Result<Option<Key>, String> {
    let secret = Keyring.get(&entry(id)).map_err(|e| e.to_string())?;
    Ok(secret.as_deref().and_then(Key::from_secret))
}

/// Der Schlüssel für neue Sicherungen, `None` ohne Schutz. Fehlt er im
/// Schlüsselbund, wird nie ersatzweise unverschlüsselt gesichert.
fn current_key(state: &BackupState) -> Result<Option<Key>, String> {
    let Some(protection) = &state.protection else {
        return Ok(None);
    };
    known_key(&protection.id)?
        .map(Some)
        .ok_or_else(|| BackupError::Locked.to_string())
}

/// Alle Schlüssel, die dieser Rechner für den Ordner kennt.
fn known_keys(state: &BackupState, folder: &Path) -> Vec<Key> {
    let mut ids: HashSet<String> = locks(folder).into_keys().collect();
    ids.extend(state.protection.iter().map(|p| p.id.clone()));
    ids.iter()
        .filter_map(|id| known_key(id).ok().flatten())
        .collect()
}

/// Legt den verschlossenen Schlüssel in den Sicherungsordner. Ohne ihn hülfe auf
/// einem anderen Rechner auch das richtige Passwort nicht.
fn keep_lock(state: &BackupState, folder: &Path) -> Result<(), String> {
    let Some(protection) = &state.protection else {
        return Ok(());
    };
    if !folder.is_dir() {
        return Err(BackupError::FolderMissing(folder.display().to_string()).to_string());
    }
    let locked = BASE64
        .decode(&protection.locked)
        .map_err(|e| e.to_string())?;
    place_lock(folder, &protection.id, &locked).map_err(|e| e.to_string())
}

/// Alles Lesbare im Ordner, offen und geschützt, und wie viel verschlossen ist.
fn all_saved(folder: &Path, keys: &[Key]) -> Result<(Vec<SavedProject>, usize), BackupError> {
    let mut saved = saved_projects(folder)?;
    let (sealed, locked) = sealed_projects(folder, keys)?;
    saved.extend(sealed);
    // Zu einem Projekt die neuesten Stände zuerst, Beiseitegelegtes zuletzt.
    saved.sort_by_key(|p| {
        let newest = p.stands.first().map_or(0, |s| s.time);
        (p.name.to_lowercase(), p.damaged, -newest)
    });
    Ok((saved, locked))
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
    /// Der gewählte Ordner liegt auf demselben Laufwerk wie die App.
    pub same_drive: bool,
    /// Neue Sicherungen sind mit einem Passwort geschützt.
    pub protected: bool,
    /// Der Schutz ist an, aber dieser Rechner kennt den Schlüssel nicht.
    pub key_missing: bool,
    /// Geschützte Sicherungen, für die erst das Passwort fehlt.
    pub locked: usize,
    /// Trotz Schutz noch offen lesbare Sicherungen im Ordner.
    pub unsealed: usize,
    /// Gerade wird Vorhandenes verschlüsselt.
    pub sealing: bool,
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
        let keys = known_keys(&state, &folder);
        let (saved, locked, problem) = match all_saved(&folder, &keys) {
            Ok((saved, locked)) => (saved, locked, None),
            Err(err) => (Vec::new(), 0, Some(err.to_string())),
        };
        let mut running = app.state::<Backups>().list();
        let sealing = running.iter().any(|key| key == SEALING);
        running.retain(|key| key != SEALING);
        let projects = registry(&app)?.view().map_err(|e| e.to_string())?.projects;
        Ok::<_, String>(BackupOverview {
            enabled: state.enabled,
            interval: state.interval,
            custom_folder: state.folder.is_some(),
            same_drive: same_drive(&folder, &dirs(&app)?.data),
            protected: state.protection.is_some(),
            key_missing: state
                .protection
                .as_ref()
                .is_some_and(|p| keys.iter().all(|k| k.id() != p.id)),
            locked,
            unsealed: state.protection.as_ref().map_or(0, |_| unsealed(&folder)),
            sealing,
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
            running,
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
/// bleiben am alten Ort liegen. `true`, wenn er auf demselben Laufwerk liegt.
#[tauri::command]
pub async fn backup_set_folder(app: AppHandle, path: Option<String>) -> Result<bool, String> {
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
            state.offer_answered |= chosen.is_some();
            state.folder = chosen;
            // Am neuen Ort beim nächsten Blick alles frisch sichern.
            start_over(state);
            for project in state.projects.values_mut() {
                project.last_ok = None;
            }
        })?;
        let state = load(&app)?;
        let folder = folder(&app, &state)?;
        keep_lock(&state, &folder)?;
        Ok(same_drive(&folder, &dirs(&app)?.data))
    })
    .await
}

/// Beim nächsten Blick alles neu sichern und zur Probe zurückspielen.
fn start_over(state: &mut BackupState) {
    for project in state.projects.values_mut() {
        project.last_try = 0;
        project.error = None;
        project.rehearsal = Rehearsal::default();
    }
}

/// Soll „Mein Produkt“ vorschlagen, woanders zu sichern? Nur, solange niemand
/// geantwortet und selbst einen Ordner gewählt hat.
#[tauri::command]
pub async fn backup_offer(app: AppHandle) -> Result<bool, String> {
    let state = load(&app)?;
    Ok(state.enabled && state.folder.is_none() && !state.offer_answered)
}

#[tauri::command]
pub async fn backup_offer_answer(app: AppHandle) -> Result<(), String> {
    change(&app, |state| state.offer_answered = true)
}

/// Schützt die Sicherung mit einem Passwort und verschlüsselt, was im Ordner
/// schon liegt. Gibt zurück, was dabei offen blieb.
#[tauri::command]
pub async fn backup_protect(app: AppHandle, password: String) -> Result<Vec<String>, String> {
    blocking(move || {
        let state = load(&app)?;
        if state.protection.is_some() {
            return Err("Die Sicherung ist schon geschützt.".into());
        }
        // Zuerst der Ordner: Ohne das Laufwerk entstünde ein halber Schutz.
        let folder = folder(&app, &state)?;
        if !folder.is_dir() {
            return Err(BackupError::FolderMissing(folder.display().to_string()).to_string());
        }
        let key = Key::generate();
        let protection = protection(&key, &password)?;
        remember(&key)?;
        change(&app, |state| {
            state.protection = Some(protection);
            start_over(state);
        })?;
        seal(&app, &key)
    })
    .await
}

fn protection(key: &Key, password: &str) -> Result<Protection, String> {
    let locked = key.lock(password).map_err(|e| e.to_string())?;
    Ok(Protection {
        id: key.id().to_string(),
        locked: BASE64.encode(locked),
    })
}

/// Legt den Schlüssel in den Schlüsselbund und liest ihn zurück. Ein Schutz, den
/// der Rechner gleich wieder vergisst, hielte die nächste Sicherung an.
fn remember(key: &Key) -> Result<(), String> {
    Keyring
        .set(&entry(key.id()), &key.secret())
        .map_err(|e| e.to_string())?;
    match known_key(key.id())? {
        Some(_) => Ok(()),
        None => Err("Der Schlüsselbund hat den Schlüssel der Sicherung nicht behalten.".into()),
    }
}

/// Verschlüsselt, was im Ordner noch offen liegt.
fn seal(app: &AppHandle, key: &Key) -> Result<Vec<String>, String> {
    let state = load(app)?;
    let folder = folder(app, &state)?;
    keep_lock(&state, &folder)?;
    let backups = app.state::<Backups>();
    let Some(turn) = backups.begin(SEALING) else {
        return Ok(Vec::new());
    };
    let _ = app.emit(CHANGED, ());
    let out = seal_folder(&folder, key, &work_folder(app)?).map_err(|e| e.to_string());
    drop(turn);
    let _ = app.emit(CHANGED, ());
    Ok(out?
        .failed
        .into_iter()
        .map(|(name, err)| format!("{name}: {err}"))
        .collect())
}

/// Verschlüsselt den Rest, falls das beim ersten Mal unterbrochen wurde.
#[tauri::command]
pub async fn backup_seal(app: AppHandle) -> Result<Vec<String>, String> {
    blocking(move || {
        let key = current_key(&load(&app)?)?.ok_or("Die Sicherung ist nicht geschützt.")?;
        seal(&app, &key)
    })
    .await
}

/// Neue Sicherungen entstehen wieder offen. Die geschützten bleiben, und der
/// Schlüssel bleibt im Schlüsselbund, damit sie lesbar sind.
#[tauri::command]
pub async fn backup_unprotect(app: AppHandle) -> Result<(), String> {
    change(&app, |state| {
        state.protection = None;
        start_over(state);
    })
}

/// Neues Passwort für denselben Schlüssel. Die Sicherungen selbst bleiben.
#[tauri::command]
pub async fn backup_password(app: AppHandle, password: String) -> Result<(), String> {
    blocking(move || {
        let state = load(&app)?;
        let key = current_key(&state)?.ok_or("Die Sicherung ist nicht geschützt.")?;
        let folder = folder(&app, &state)?;
        // Erst der Ordner: Ist das Laufwerk weg, gilt überall noch das alte.
        let changed = BackupState {
            protection: Some(protection(&key, &password)?),
            ..state
        };
        keep_lock(&changed, &folder)?;
        change(&app, |state| state.protection = changed.protection)
    })
    .await
}

/// Öffnet geschützte Sicherungen im Ordner, etwa auf einem neuen Rechner. Ist
/// hier noch kein Schutz an, gilt er ab jetzt mit demselben Passwort weiter.
#[tauri::command]
pub async fn backup_unlock(app: AppHandle, password: String) -> Result<(), String> {
    blocking(move || {
        let state = load(&app)?;
        let folder = folder(&app, &state)?;
        if !folder.is_dir() {
            return Err(BackupError::FolderMissing(folder.display().to_string()).to_string());
        }
        let mut found = locks(&folder);
        if let Some(own) = &state.protection
            && let Ok(locked) = BASE64.decode(&own.locked)
        {
            found.entry(own.id.clone()).or_default().push(locked);
        }
        let opened: Vec<(Key, Vec<u8>)> = found
            .into_iter()
            .filter(|(id, _)| known_key(id).ok().flatten().is_none())
            .filter_map(|(_, copies)| {
                copies
                    .into_iter()
                    .find_map(|locked| Some((Key::unlock(&locked, &password).ok()?, locked)))
            })
            .collect();
        if opened.is_empty() {
            return Err(BackupError::WrongPassword.to_string());
        }
        for (key, _) in &opened {
            remember(key)?;
        }
        change(&app, |state| {
            if state.protection.is_none() {
                state.protection = opened.first().map(|(key, locked)| Protection {
                    id: key.id().to_string(),
                    locked: BASE64.encode(locked),
                });
            }
            for project in state.projects.values_mut() {
                project.last_try = 0;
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
    super::system::notify(app, &title, &body);
}

/// Sichert ein Projekt und hält das Ergebnis fest. `None`, wenn es schon läuft.
fn back_up_one(app: &AppHandle, name: &str, path: &Path) -> Option<Result<(), String>> {
    let key = path.to_string_lossy().into_owned();
    let backups = app.state::<Backups>();
    let turn = backups.begin(&key)?;
    let _ = app.emit(CHANGED, ());
    let result = save_one(app, name, path);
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

fn save_one(app: &AppHandle, name: &str, path: &Path) -> Result<(), String> {
    let state = load(app)?;
    let folder = folder(app, &state)?;
    let Some(key) = current_key(&state)? else {
        return back_up(path, name, &folder, now())
            .map(|_| ())
            .map_err(|e| e.to_string());
    };
    keep_lock(&state, &folder)?;
    let work = work_folder(app)?;
    let save = || back_up_sealed(path, name, &folder, now(), &key, &work).map(|_| ());
    match save() {
        // Auf Beschädigtes lässt sich nichts aufbauen: beiseitelegen, neu beginnen.
        Err(BackupError::Damaged(_)) => {
            let dir = sealed_dir(&folder, path, &key);
            set_aside(&dir, now())
                .and_then(|_| save())
                .map_err(|e| e.to_string())?;
            tell_replaced(app, name);
            let probe = probe_dir(&dir, Some(&key), &work)
                .err()
                .map(|e| e.to_string());
            store(app)?
                .record_rehearsal(&path.to_string_lossy(), now(), probe, true)
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        other => other.map_err(|e| e.to_string()),
    }
}

fn tell_replaced(app: &AppHandle, name: &str) {
    notify(
        app,
        format!("{name}: Sicherung war beschädigt"),
        "DEVwerft hat eine neue angelegt. Nimm lieber ein anderes Laufwerk, wenn das öfter vorkommt."
            .into(),
    );
}

/// Spielt die Sicherung eines Projekts zur Probe zurück. Ist sie beschädigt,
/// kommt sie beiseite, und eine neue entsteht und wird gleich mitgeprüft.
/// `None`, wenn gerade etwas an diesem Projekt läuft.
fn rehearse_one(app: &AppHandle, name: &str, path: &Path) -> Option<Result<(), String>> {
    let key = path.to_string_lossy().into_owned();
    let backups = app.state::<Backups>();
    let turn = backups.begin(&key)?;
    let _ = app.emit(CHANGED, ());
    let result = try_back(app, name, path);
    let recorded = match &result {
        // Ohne Laufwerk gibt es nichts zu proben, das Sichern meldet es schon.
        Err(BackupError::FolderMissing(_)) => Ok(false),
        _ => store(app).and_then(|s| {
            let error = result.as_ref().err().map(|e| e.to_string());
            let replaced = matches!(result, Ok(true));
            s.record_rehearsal(&key, now(), error, replaced)
                .map_err(|e| e.to_string())
        }),
    };
    drop(turn);
    let _ = app.emit(CHANGED, ());
    if let Ok(true) = recorded {
        match &result {
            Ok(_) => tell_replaced(app, name),
            Err(err) => notify(
                app,
                format!("{name}: Sicherung nicht geprobt"),
                err.to_string(),
            ),
        }
    }
    Some(
        result
            .map(|_| ())
            .map_err(|e| e.to_string())
            .and(recorded.map(|_| ())),
    )
}

fn probe_dir(dir: &Path, key: Option<&Key>, work: &Path) -> Result<(), BackupError> {
    let saved = match key {
        Some(key) => sealed_project(dir, key)?,
        None => saved_project(dir)?,
    };
    match saved {
        Some(saved) => rehearse(&saved, key, work).map(|_| ()),
        None => Err(BackupError::UnknownStand),
    }
}

/// `true`, wenn die Sicherung ersetzt werden musste.
fn try_back(app: &AppHandle, name: &str, path: &Path) -> Result<bool, BackupError> {
    let state = store_result(load(app))?;
    let folder = store_result(folder(app, &state))?;
    let key = store_result(current_key(&state))?;
    let work = store_result(work_folder(app))?;
    let dir = match &key {
        Some(key) => sealed_dir(&folder, path, key),
        None => project_dir(&folder, path),
    };
    match probe_dir(&dir, key.as_ref(), &work) {
        Ok(()) => return Ok(false),
        Err(BackupError::Damaged(_)) => set_aside(&dir, now())?,
        Err(err) => return Err(err),
    };
    match &key {
        Some(key) => back_up_sealed(path, name, &folder, now(), key, &work)?,
        None => back_up(path, name, &folder, now())?,
    };
    probe_dir(&dir, key.as_ref(), &work)?;
    Ok(true)
}

/// Fertige Meldungen unverändert weiterreichen.
fn store_result<T>(result: Result<T, String>) -> Result<T, BackupError> {
    result.map_err(BackupError::Git)
}

/// „Rückweg proben“ für ein Projekt.
#[tauri::command]
pub async fn backup_rehearse(app: AppHandle, path: String) -> Result<(), String> {
    blocking(move || {
        let projects = registry(&app)?.view().map_err(|e| e.to_string())?.projects;
        let project = projects
            .iter()
            .find(|p| p.path.to_string_lossy() == path)
            .ok_or_else(|| BackupError::UnknownStand.to_string())?;
        rehearse_one(&app, &project.name, &project.path).unwrap_or(Ok(()))
    })
    .await
}

fn save_app_data(app: &AppHandle) -> Result<(), String> {
    let state = load(app)?;
    let folder = folder(app, &state)?;
    let key = current_key(&state)?;
    AppData::collect(&dirs(app)?, false, &version(app), now())
        .and_then(|data| save_daily(&folder, &data, &today(), key.as_ref()))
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
        let state = load(&app)?;
        let folder = folder(&app, &state)?;
        let keys = known_keys(&state, &folder);
        // Nur was wirklich im Sicherungsordner liegt.
        let saved = all_saved(&folder, &keys)
            .map_err(|e| e.to_string())?
            .0
            .into_iter()
            .find(|p| p.dir == dir)
            .ok_or_else(|| BackupError::UnknownStand.to_string())?;
        let backups = app.state::<Backups>();
        let key_name = saved.path.to_string_lossy().into_owned();
        let Some(turn) = backups.begin(&key_name) else {
            return Err(
                "Für dieses Projekt läuft gerade eine Sicherung oder Wiederherstellung.".into(),
            );
        };
        let _ = app.emit(CHANGED, ());
        let dest = free_folder(Path::new(&parent), &saved.path);
        let restored = if saved.encrypted {
            let own = saved.dir.file_name().unwrap_or_default().to_string_lossy();
            match keys.iter().find(|k| own.starts_with(k.id())) {
                Some(key) => restore_sealed(&saved.dir, key, time, &dest),
                None => Err(BackupError::Locked),
            }
        } else {
            restore(&saved.dir, time, &dest)
        };
        drop(turn);
        let _ = app.emit(CHANGED, ());
        restored.map_err(|e| e.to_string())?;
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
    let path = Path::new(path);
    let settled = super::leaks::store(app).map_err(git)?.settled(path);
    let settled = settled.map_err(|e| git(e.to_string()))?;
    run_mirror(path, &mirror.url, Some(&auth), &mirror.pushed, &settled)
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
        let state = load(&app)?;
        let keys = known_keys(&state, &folder(&app, &state)?);
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        let text = open_text(&bytes, &keys).map_err(|e| e.to_string())?;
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
    // Reste eines Laufs, den das Ende der App unterbrochen hat.
    if let Ok(work) = work_folder(&app) {
        let _ = std::fs::remove_dir_all(work);
    }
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
    // Höchstens eine Probe je Blick und nie, während ein Agent rechnet.
    let mut may_rehearse = state.enabled && app.state::<Arc<Agents>>().list().is_empty();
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
        } else if may_rehearse && entry.rehearsal_due(now()) {
            may_rehearse = false;
            let _ = rehearse_one(app, &project.name, &project.path);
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
