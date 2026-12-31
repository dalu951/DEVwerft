//! Speicherplatz: Übersicht, Aufräumen auf Klick und alte Pakete in ruhenden
//! Arbeitskopien von selbst (ADR-0148).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use devwerft_core::copies::Copies;
use devwerft_core::diagnostics::fault;
use devwerft_core::git::Repo;
use devwerft_core::space::{Area, Kind, Places, Room, SpaceStore, Tidied};
use devwerft_core::toolbox;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;
use super::history::now;
use super::parallel::{Setups, copies};
use super::projects::{Agents, registry};

const CHANGED: &str = "space-changed";

/// Beim Start haben andere Dinge Vorrang.
const FIRST: Duration = Duration::from_secs(3 * 60);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const EVERY_WHEN_TIGHT: Duration = Duration::from_secs(60 * 60);

#[derive(Debug, Serialize)]
pub struct Overview {
    room: Option<Room>,
    areas: Vec<Area>,
    auto: bool,
    last: Option<Tidied>,
}

fn store(app: &AppHandle) -> Result<SpaceStore, String> {
    app.path()
        .app_config_dir()
        .map(|dir| SpaceStore::new(dir.join("speicherplatz.json")))
        .map_err(|err| err.to_string())
}

fn places(app: &AppHandle) -> Result<Places, String> {
    let path = app.path();
    let text = |err: tauri::Error| err.to_string();
    Ok(Places {
        data: path.app_data_dir().map_err(text)?,
        local: path.app_local_data_dir().map_err(text)?,
        cache: path.app_cache_dir().map_err(text)?,
        tools: toolbox::Places::in_home(&path.home_dir().map_err(text)?).root,
    })
}

/// Alle Projekte der Liste, dazu die, von denen nur noch Arbeitskopien da sind.
fn projects(app: &AppHandle, copies: &Copies) -> Result<Vec<(String, PathBuf)>, String> {
    let known = registry(app)?.view().map_err(|e| e.to_string())?.projects;
    let mut list: Vec<(String, PathBuf)> = known.into_iter().map(|p| (p.name, p.path)).collect();
    for path in copies.projects() {
        if !list.iter().any(|(_, known)| real(known) == real(&path)) {
            let name = path.file_name().unwrap_or_default();
            list.push((name.to_string_lossy().into_owned(), path));
        }
    }
    Ok(list)
}

/// Nur zum Vergleichen, unter Windows taugt das Ergebnis nicht als Pfad.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Arbeitet in dieser Kopie gerade ein Agent?
fn is_busy(app: &AppHandle, copy: &Path) -> bool {
    let copy = real(copy);
    let running = app.state::<Arc<Agents>>().list();
    running.iter().any(|a| real(&a.workdir).starts_with(&copy))
}

/// Führt `work` an jeder Arbeitskopie aus, in der weder ein Agent noch eine
/// Einrichtung läuft. Eine gescheiterte hält die anderen nicht auf.
fn at_rest(
    app: &AppHandle,
    mut work: impl FnMut(&Copies, &Repo, &str) -> Result<(), String>,
) -> Result<(), String> {
    let copies = copies(app)?;
    let mut failed = None;
    for (_, project) in projects(app, &copies)? {
        let Ok(repo) = Repo::open(&project) else {
            continue;
        };
        for copy in repo.worktrees().map_err(|e| e.to_string())? {
            let setups = app.state::<Setups>();
            let Some(_held) = setups.begin(&copy.path) else {
                continue;
            };
            if !copy.missing
                && !is_busy(app, &copy.path)
                && let Err(err) = work(&copies, &repo, &copy.name)
            {
                failed = Some(err);
            }
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Räumt von selbst auf und nennt, wann es wieder an der Zeit ist.
fn tidy(app: &AppHandle) -> Result<Duration, String> {
    let room = Room::at(&[&places(app)?.local]);
    let next = match room {
        Some(room) if room.tight => EVERY_WHEN_TIGHT,
        _ => EVERY,
    };
    let store = store(app)?;
    let patience = room.map(|room| room.patience());
    let before = patience.and_then(|time| SystemTime::now().checked_sub(time));
    let Some(before) = before.filter(|_| store.load().auto) else {
        return Ok(next);
    };
    let mut freed = 0;
    let done = at_rest(app, |copies, repo, name| {
        freed += copies.tidy(repo, name, before).map_err(|e| e.to_string())?;
        Ok(())
    });
    if freed > 0 {
        let last = Some(Tidied { at: now(), freed });
        store.change(|s| s.last = last).map_err(|e| e.to_string())?;
        let _ = app.emit(CHANGED, ());
    }
    done.map(|()| next)
}

/// Sieht alle paar Stunden nach, bei wenig Platz öfter.
pub fn start(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST).await;
        loop {
            let handle = app.clone();
            let next = blocking(move || tidy(&handle)).await;
            if let Err(err) = &next {
                fault("Speicherplatz nicht aufgeräumt", err);
            }
            tokio::time::sleep(next.unwrap_or(EVERY)).await;
        }
    });
}

/// Freier Platz für die Arbeit an `project` und für die Daten der App.
#[tauri::command]
pub async fn space_room(app: AppHandle, project: Option<PathBuf>) -> Result<Option<Room>, String> {
    blocking(move || {
        let own = places(&app)?.local;
        let mut places = vec![own.as_path()];
        places.extend(project.as_deref());
        Ok::<_, String>(Room::at(&places))
    })
    .await
}

/// Misst alles. Das dauert bei vielen Dateien einige Sekunden.
#[tauri::command]
pub async fn space_overview(app: AppHandle) -> Result<Overview, String> {
    blocking(move || {
        let copies = copies(&app)?;
        let places = places(&app)?;
        let settings = store(&app)?.load();
        let busy = |copy: &Path| is_busy(&app, copy);
        Ok::<_, String>(Overview {
            areas: places.survey(&copies, &projects(&app, &copies)?, &busy),
            room: Room::at(&[&places.local]),
            auto: settings.auto,
            last: settings.last,
        })
    })
    .await
}

#[tauri::command]
pub async fn space_auto(app: AppHandle, enabled: bool) -> Result<(), String> {
    let store = store(&app)?;
    blocking(move || store.change(|s| s.auto = enabled)).await
}

/// Löscht, was in diesem Bereich entbehrlich ist, und nichts sonst.
#[tauri::command]
pub async fn space_free(app: AppHandle, kind: Kind) -> Result<(), String> {
    blocking(move || {
        let places = places(&app)?;
        let quiet = || match app.state::<Arc<Agents>>().list().is_empty() {
            true => Ok(()),
            false => Err("Das geht erst, wenn kein Agent mehr arbeitet.".to_string()),
        };
        match kind {
            Kind::Copies => at_rest(&app, |copies, repo, name| {
                copies.slim(repo, name).map_err(|e| e.to_string())
            }),
            Kind::ProductData => {
                let projects = projects(&app, &copies(&app)?)?;
                let paths: Vec<PathBuf> = projects.into_iter().map(|(_, path)| path).collect();
                places.thin_product_data(&paths).map_err(|e| e.to_string())
            }
            Kind::Browser => quiet().and_then(|()| text(places.drop_browser())),
            Kind::AgentCache => quiet().and_then(|()| text(places.drop_caches())),
            _ => Err("Hier gibt es nichts, das sich gefahrlos löschen lässt.".to_string()),
        }
    })
    .await
}

fn text<T>(done: std::io::Result<T>) -> Result<T, String> {
    done.map_err(|err| format!("Nicht alles ließ sich löschen: {err}"))
}
