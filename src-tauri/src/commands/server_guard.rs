//! Der kleine Wächter auf dem eigenen Server (ADR-0164): einrichten, auslesen,
//! ausschalten, Probe schicken. Sein Stand liegt beim Wächter dieses Rechners in
//! `uptime.json`. Eingerichtet wird er nur auf Klick.

use std::path::{Path, PathBuf};

use devwerft_core::diagnostics::fault;
use devwerft_core::publish::{
    guard_off as remove, guard_read as read, guard_set as set, guard_test_mail,
};
use devwerft_core::uptime::{Guard, GuardOrder, Guarding, MailTest, Watch};
use tauri::AppHandle;

use super::blocking;
use super::history::now;
use super::own_server::access;
use super::publish::text;
use super::uptime::{UptimeView, changed, store, view};

/// Läuft das Produkt gerade über DEVwerft auf dem eigenen Server?
pub(super) fn possible(app: &AppHandle, project: &Path) -> Result<bool, String> {
    Ok(super::publish::online(app, project)?.is_some_and(|page| page.server))
}

fn title(app: &AppHandle, project: &Path) -> Result<String, String> {
    let title = super::publish::online(app, project)?.and_then(|page| page.title);
    let folder = || {
        project
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
    };
    Ok(title.or_else(folder).unwrap_or_default())
}

fn keep(app: &AppHandle, project: &Path, guard: Option<Guard>) -> Result<(), String> {
    store(app)?.update(project, |watch| {
        watch.guard = guard.map(|guard| Guarding::new(guard, now()));
    })?;
    changed(app, project);
    Ok(())
}

/// Holt seinen Stand. Klappt es nicht, bleibt der letzte bekannte.
fn fetch(app: &AppHandle, project: &Path) -> Result<(), String> {
    let (target, password) = access(app, project)?;
    match read(&target, &password) {
        Ok(Some(guard)) => keep(app, project, Some(guard)),
        // Weg ist er nur, wenn der Mensch ihn hier ausschaltet. Sonst ginge sein
        // Wunsch verloren, etwa kurz nach dem erneuten Veröffentlichen.
        Ok(None) => {
            let known = store(app)?.get(project)?.guard;
            let asleep = known.map(|known| Guard {
                awake: false,
                ..known.guard
            });
            keep(app, project, asleep)
        }
        Err(err) => {
            store(app)?.update(project, |watch| {
                if let Some(guarding) = &mut watch.guard {
                    guarding.missed(err.is_refusal(), now());
                }
            })?;
            changed(app, project);
            Err(text(err))
        }
    }
}

/// Im Hintergrund, solange DEVwerft läuft. Dabei wird auf dem Server nur gelesen.
pub(super) fn read_due(app: &AppHandle, project: &Path, watch: &Watch) {
    let due = watch.guard.as_ref().is_some_and(|g| g.is_due(now()));
    if due
        && possible(app, project).unwrap_or(false)
        && let Err(err) = fetch(app, project)
    {
        fault("Wächter auf dem Server", err);
    }
}

/// Der Zugang ist erneuert, jetzt lohnt sich ein neuer Versuch.
pub(super) fn reconnected(app: &AppHandle, project: &Path) {
    let (app, project) = (app.clone(), project.to_path_buf());
    std::thread::spawn(move || {
        if possible(&app, &project).unwrap_or(false)
            && let Err(err) = fetch(&app, &project)
        {
            fault("Wächter auf dem Server", err);
        }
    });
}

/// Nach dem Übertragen: Er bekommt das Programm dieser Fassung von DEVwerft. Hat
/// ihn ein anderer Rechner eingerichtet, erfährt es dieser hier.
pub(super) fn renew(app: &AppHandle, project: &Path) {
    let (app, project) = (app.clone(), project.to_path_buf());
    std::thread::spawn(move || {
        if !possible(&app, &project).unwrap_or(false) {
            return;
        }
        let work = || {
            let Some(old) = store(&app)?.get(&project)?.guard else {
                return fetch(&app, &project);
            };
            let order = GuardOrder {
                title: title(&app, &project)?,
                ..old.guard.order
            };
            let (target, password) = access(&app, &project)?;
            let guard = set(&target, &password, &order).map_err(text)?;
            keep(&app, &project, Some(guard))
        };
        if let Err(err) = work() {
            fault("Wächter auf dem Server", err);
        }
    });
}

/// Das Ziel ist vergessen. Auf dem Server räumt das Offline-Nehmen auf.
pub(super) fn forget(app: &AppHandle, project: &Path) {
    let done = store(app).and_then(|s| s.update(project, |watch| watch.guard = None));
    if let Err(err) = done {
        fault("Wächter auf dem Server", err);
    }
}

/// Richtet ihn ein oder ändert, wem er schreibt. Ohne `to` startet er nur neu.
#[tauri::command]
pub async fn guard_set(
    app: AppHandle,
    project: PathBuf,
    to: Option<String>,
    language: String,
    zone: String,
) -> Result<UptimeView, String> {
    blocking(move || {
        if !possible(&app, &project)? {
            return Err("Dein Produkt ist gerade nicht auf deinem Server online.".to_string());
        }
        let (target, password) = access(&app, &project)?;
        let to = to.map(|to| to.trim().to_string());
        let order = GuardOrder {
            title: title(&app, &project)?,
            to: to.filter(|to| !to.is_empty()),
            language,
            zone,
            ..GuardOrder::default()
        };
        let guard = set(&target, &password, &order).map_err(text)?;
        keep(&app, &project, Some(guard))?;
        view(&app, &project)
    })
    .await
}

#[tauri::command]
pub async fn guard_off(app: AppHandle, project: PathBuf) -> Result<UptimeView, String> {
    blocking(move || {
        let (target, password) = access(&app, &project)?;
        remove(&target, &password).map_err(text)?;
        keep(&app, &project, None)?;
        view(&app, &project)
    })
    .await
}

/// Holt seinen Stand sofort.
#[tauri::command]
pub async fn guard_read(app: AppHandle, project: PathBuf) -> Result<UptimeView, String> {
    blocking(move || {
        fetch(&app, &project)?;
        view(&app, &project)
    })
    .await
}

/// Schickt eine Probe an den eingetragenen Empfänger.
#[tauri::command]
pub async fn guard_test(app: AppHandle, project: PathBuf) -> Result<MailTest, String> {
    blocking(move || {
        let (target, password) = access(&app, &project)?;
        guard_test_mail(&target, &password).map_err(text)
    })
    .await
}
