//! Sicherheitswache im Hintergrund (ADR-0027): gleicht die OSV-Änderungslisten
//! stündlich ab, prüft bewachte Projekte nach Intervall oder bei neuen
//! Meldungen und meldet nur neue Schwachstellen oder Zugangsdaten.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use devwerft_core::care::autopilot::AutopilotStore;
use devwerft_core::care::watch::{
    CheckRecord, FeedState, Trigger, WatchSettings, WatchState, WatchStore, check_due,
    check_project, feed_due, notice_for, update_feed, watched_ecosystems,
};
use devwerft_core::care::{detect_projects, locked_packages};
use devwerft_core::forge::UreqClient;
use devwerft_core::git::Repo;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;

use super::blocking;
use super::care::now;
use super::projects::registry;

/// Ereignis an die Oberfläche, wenn sich Einstellungen, Datenbankstand oder Verlauf ändern.
pub const CHANGED: &str = "security-watch-changed";
/// Wie oft die Wache im Hintergrund prüft, ob ein Abgleich oder eine Prüfung fällig ist.
const TICK: Duration = Duration::from_secs(300);

/// Koordiniert laufende Abgleiche und Projektprüfungen, damit nichts doppelt läuft.
#[derive(Default)]
pub struct SecurityWatch {
    running: Mutex<HashSet<String>>,
    running_feed: AtomicBool,
}

impl SecurityWatch {
    fn begin_project(&self, path: &str) -> bool {
        self.running
            .lock()
            .map(|mut set| set.insert(path.to_string()))
            .unwrap_or(false)
    }

    fn end_project(&self, path: &str) {
        if let Ok(mut set) = self.running.lock() {
            set.remove(path);
        }
    }

    fn is_project_running(&self, path: &str) -> bool {
        self.running.lock().is_ok_and(|set| set.contains(path))
    }

    fn begin_feed(&self) -> bool {
        self.running_feed
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    fn end_feed(&self) {
        self.running_feed.store(false, Ordering::SeqCst);
    }

    fn is_feed_running(&self) -> bool {
        self.running_feed.load(Ordering::SeqCst)
    }
}

/// Stand der Sicherheitswache für ein Projekt.
#[derive(Debug, Clone, Serialize)]
pub struct WatchProjectStatus {
    pub settings: WatchSettings,
    pub feed: FeedState,
    pub history: Vec<CheckRecord>,
    pub next_check: Option<i64>,
    pub running: bool,
    pub feed_running: bool,
    pub paused: bool,
    pub watched: bool,
}

/// Ergebnis eines sofortigen Abgleichs der OSV-Änderungslisten.
#[derive(Debug, Clone, Serialize)]
pub struct FeedSyncResult {
    pub feed: FeedState,
    pub new_count: usize,
    pub errors: Vec<(String, String)>,
}

fn store(app: &AppHandle) -> Result<WatchStore, String> {
    app.path()
        .app_config_dir()
        .map(|dir| WatchStore::new(&dir.join("security-watch.json")))
        .map_err(|err| err.to_string())
}

fn load_state(app: &AppHandle) -> Result<WatchState, String> {
    store(app)?.load().map_err(|e| e.to_string())
}

fn is_autopilot_paused(app: &AppHandle) -> bool {
    app.path()
        .app_config_dir()
        .ok()
        .and_then(|dir| AutopilotStore::new(&dir.join("autopilot.json")).load().ok())
        .is_some_and(|s| s.paused)
}

fn project_name(app: &AppHandle, path: &str) -> String {
    registry(app)
        .ok()
        .and_then(|reg| reg.view().ok())
        .and_then(|list| {
            list.projects
                .into_iter()
                .find(|p| p.path == Path::new(path))
                .map(|p| p.name)
        })
        .unwrap_or_else(|| {
            Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string())
        })
}

fn registered_paths(app: &AppHandle) -> Vec<PathBuf> {
    registry(app)
        .ok()
        .and_then(|reg| reg.view().ok())
        .map(|list| list.projects.into_iter().map(|p| p.path).collect())
        .unwrap_or_default()
}

/// Berechnet, wann die nächste regelmäßige Prüfung fällig ist.
pub(crate) fn next_check_ts(
    settings: &WatchSettings,
    repo: &str,
    last: Option<&CheckRecord>,
    paused: bool,
    now_ts: i64,
) -> Option<i64> {
    if paused || !settings.watches(repo) {
        return None;
    }
    let interval = i64::from(settings.interval_hours.clamp(1, 24 * 31)) * 3600;
    match last {
        Some(record) => Some(record.started.saturating_add(interval)),
        None => Some(now_ts),
    }
}

/// Baut den Status eines Projekts aus Zustand und Laufzeitflags.
pub(crate) fn build_project_status(
    state: &WatchState,
    repo: &str,
    running: bool,
    feed_running: bool,
    paused: bool,
    now_ts: i64,
) -> WatchProjectStatus {
    let history = state.projects.get(repo).cloned().unwrap_or_default();
    let watched = state.settings.watches(repo);
    let next_check = next_check_ts(&state.settings, repo, history.first(), paused, now_ts);
    WatchProjectStatus {
        settings: state.settings.clone(),
        feed: state.feed.clone(),
        history,
        next_check,
        running,
        feed_running,
        paused,
        watched,
    }
}

/// Sammelt genutzte Ökosysteme aus bisherigen Prüfungen und aus den Lockfiles
/// bewachter Projekte (damit schon vor der ersten Prüfung abgeglichen wird).
pub(crate) fn collect_ecosystems(state: &WatchState, projects: &[PathBuf]) -> BTreeSet<String> {
    let mut ecos = watched_ecosystems(&state.settings, &state.projects);
    for path in projects {
        let key = path.to_string_lossy();
        if !state.settings.watches(&key) {
            continue;
        }
        if let Ok(repo) = Repo::open(path) {
            let root = repo.info().map(|i| i.root).unwrap_or_else(|_| path.clone());
            for pkg in locked_packages(&root, &detect_projects(&root)) {
                ecos.insert(pkg.ecosystem);
            }
        }
    }
    ecos
}

fn status_for(app: &AppHandle, repo: &str) -> Result<WatchProjectStatus, String> {
    let state = load_state(app)?;
    let guard = app.state::<SecurityWatch>();
    Ok(build_project_status(
        &state,
        repo,
        guard.is_project_running(repo),
        guard.is_feed_running(),
        is_autopilot_paused(app),
        now(),
    ))
}

#[tauri::command]
pub async fn security_watch_status(
    app: AppHandle,
    repo: String,
) -> Result<WatchProjectStatus, String> {
    status_for(&app, &repo)
}

#[tauri::command]
pub async fn security_watch_save(
    app: AppHandle,
    repo: String,
    settings: WatchSettings,
) -> Result<WatchProjectStatus, String> {
    store(&app)?
        .update(|state| state.settings = settings)
        .map_err(|e| e.to_string())?;
    let _ = app.emit(CHANGED, "");
    status_for(&app, &repo)
}

#[tauri::command]
pub async fn security_watch_run_now(
    app: AppHandle,
    repo: String,
) -> Result<WatchProjectStatus, String> {
    let _ = run_project_guarded(app.clone(), repo.clone(), Trigger::Manual).await?;
    status_for(&app, &repo)
}

#[tauri::command]
pub async fn security_watch_sync_feed(
    app: AppHandle,
    watch: State<'_, SecurityWatch>,
) -> Result<FeedSyncResult, String> {
    if !watch.begin_feed() {
        return Err("Der Datenbank-Abgleich läuft bereits.".into());
    }
    let _ = app.emit(CHANGED, "");
    let result = sync_feed_inner(&app).await;
    watch.end_feed();
    let _ = app.emit(CHANGED, "");
    result
}

async fn sync_feed_inner(app: &AppHandle) -> Result<FeedSyncResult, String> {
    let state = load_state(app)?;
    let projects = registered_paths(app);
    let mut feed = state.feed.clone();
    let (feed, update) = blocking(move || {
        let mut ecos = collect_ecosystems(&state, &projects);
        // Für den manuellen Abgleich ohne aktivierte Projekte zumindest bekannte
        // Einträge aus dem Feed oder aus den registrierten Projekten nutzen.
        if ecos.is_empty() {
            for key in state.feed.ecosystems.keys() {
                ecos.insert(key.clone());
            }
            for path in &projects {
                if let Ok(repo) = Repo::open(path) {
                    let root = repo.info().map(|i| i.root).unwrap_or_else(|_| path.clone());
                    for pkg in locked_packages(&root, &detect_projects(&root)) {
                        ecos.insert(pkg.ecosystem);
                    }
                }
            }
        }
        let update = update_feed(&mut feed, &ecos, &UreqClient::default(), now());
        Ok::<_, String>((feed, update))
    })
    .await?;
    store(app)?
        .update(|s| s.feed = feed.clone())
        .map_err(|e| e.to_string())?;
    Ok(FeedSyncResult {
        feed,
        new_count: update.new.len(),
        errors: update.errors,
    })
}

async fn run_project_guarded(
    app: AppHandle,
    repo: String,
    trigger: Trigger,
) -> Result<Option<CheckRecord>, String> {
    if !app.state::<SecurityWatch>().begin_project(&repo) {
        return Ok(None);
    }
    let _ = app.emit(CHANGED, &repo);
    let result = run_project_and_record(&app, &repo, trigger).await;
    app.state::<SecurityWatch>().end_project(&repo);
    let _ = app.emit(CHANGED, &repo);
    result.map(Some)
}

async fn run_project_and_record(
    app: &AppHandle,
    repo: &str,
    trigger: Trigger,
) -> Result<CheckRecord, String> {
    let state = load_state(app)?;
    let feed = state.feed.clone();
    let previous = state.last(repo).cloned();
    let path = PathBuf::from(repo);
    let record = blocking(move || {
        Ok::<_, String>(check_project(
            &path,
            trigger,
            &feed,
            previous.as_ref(),
            &UreqClient::default(),
            &now,
        ))
    })
    .await?;
    let previous = store(app)?
        .record(repo, record.clone())
        .map_err(|e| e.to_string())?;
    if state.settings.notify
        && let Some(notice) = notice_for(&project_name(app, repo), previous.as_ref(), &record)
    {
        let _ = app
            .notification()
            .builder()
            .title(notice.title)
            .body(notice.body)
            .show();
    }
    Ok(record)
}

/// Prüft regelmäßig OSV-Änderungslisten und fällige Projekte.
pub fn start_watcher(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Erst nach dem Start der Oberfläche loslegen.
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            tick(&app).await;
            tokio::time::sleep(TICK).await;
        }
    });
}

async fn tick(app: &AppHandle) {
    if is_autopilot_paused(app) {
        return;
    }
    let Ok(state) = load_state(app) else { return };
    if !state.settings.enabled {
        return;
    }
    let now_ts = now();
    if feed_due(&state.settings, &state.feed, now_ts) {
        let watch = app.state::<SecurityWatch>();
        if watch.begin_feed() {
            let _ = app.emit(CHANGED, "");
            let _ = sync_feed_inner(app).await;
            watch.end_feed();
            let _ = app.emit(CHANGED, "");
        }
    }
    let Ok(state) = load_state(app) else { return };
    let now_ts = now();
    for path in registered_paths(app) {
        let key = path.to_string_lossy().into_owned();
        if let Some(trigger) =
            check_due(&state.settings, &key, state.last(&key), &state.feed, now_ts)
        {
            let _ = run_project_guarded(app.clone(), key, trigger).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn naechste_pruefung_respektiert_pause_und_ausnahme() {
        let mut settings = WatchSettings::default();
        assert_eq!(next_check_ts(&settings, "/p", None, false, 100), None);
        settings.enabled = true;
        settings.interval_hours = 12;
        assert_eq!(next_check_ts(&settings, "/p", None, true, 100), None);
        assert_eq!(next_check_ts(&settings, "/p", None, false, 100), Some(100));
        let last = CheckRecord {
            started: 1_000,
            ..CheckRecord::default()
        };
        assert_eq!(
            next_check_ts(&settings, "/p", Some(&last), false, 1_500),
            Some(1_000 + 12 * 3600)
        );
        settings.excluded.push("/p".into());
        assert_eq!(
            next_check_ts(&settings, "/p", Some(&last), false, 1_500),
            None
        );
    }

    #[test]
    fn projektstatus_spiegelt_zustand_und_laufzeitflags() {
        let mut state = WatchState::default();
        state.settings.enabled = true;
        state.settings.excluded.push("/aus".into());
        state.projects.insert(
            "/an".into(),
            vec![CheckRecord {
                started: 500,
                packages: 42,
                ..CheckRecord::default()
            }],
        );
        let status = build_project_status(&state, "/an", true, false, false, 600);
        assert!(status.watched);
        assert!(status.running);
        assert!(!status.feed_running);
        assert!(!status.paused);
        assert_eq!(status.history.len(), 1);
        assert_eq!(status.next_check, Some(500 + 24 * 3600));

        let excluded = build_project_status(&state, "/aus", false, true, false, 600);
        assert!(!excluded.watched);
        assert!(excluded.feed_running);
        assert_eq!(excluded.next_check, None);
    }

    #[test]
    fn laufzeitsperre_verhindert_doppelte_laeufe() {
        let watch = SecurityWatch::default();
        assert!(watch.begin_project("/p"));
        assert!(!watch.begin_project("/p"));
        assert!(watch.is_project_running("/p"));
        watch.end_project("/p");
        assert!(!watch.is_project_running("/p"));

        assert!(watch.begin_feed());
        assert!(!watch.begin_feed());
        assert!(watch.is_feed_running());
        watch.end_feed();
        assert!(!watch.is_feed_running());
    }

    #[test]
    fn oekosysteme_werden_aus_verlauf_und_lockfiles_gesammelt() {
        let root = std::env::temp_dir().join(format!(
            "devwerft-secwatch-test-{}-{}",
            std::process::id(),
            now()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Repo::init(&root).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname=\"demo\"\nversion=\"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname=\"serde\"\nversion=\"1.0.0\"\nsource=\"registry+https://github.com/rust-lang/crates.io-index\"\n",
        )
        .unwrap();
        let mut state = WatchState::default();
        state.settings.enabled = true;
        state.projects.insert(
            "/prev".into(),
            vec![CheckRecord {
                ecosystems: vec!["npm".into()],
                ..CheckRecord::default()
            }],
        );
        let ecos = collect_ecosystems(&state, std::slice::from_ref(&root));
        let _ = std::fs::remove_dir_all(&root);
        assert!(ecos.contains("npm"));
        assert!(ecos.contains("crates.io"));
    }
}
