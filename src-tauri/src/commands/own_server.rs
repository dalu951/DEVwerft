//! Der eigene Server als Ziel (ADR-0163): verbinden, ansehen, Docker einrichten
//! und den Link für das erste Konto holen. Übertragen wird wie überall über
//! `publish_go`.

use std::path::{Path, PathBuf};

use devwerft_core::forge::SecretStore;
use devwerft_core::publish::{
    Checkup, ServerTarget, Target, check as check_server, connect_server, greet as greet_server,
    invite as invite_server, set_up as set_up_server,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::forge::Keyring;
use super::publish::{PublishView, Publishing, choose, load, relink, store, text, view};

pub(super) fn password_key(project: &Path) -> String {
    format!("publish:server:{}", project.display())
}

/// Der eingetragene Server samt Passwort.
pub(super) fn access(app: &AppHandle, project: &Path) -> Result<(ServerTarget, String), String> {
    let Target::Server(target) = load(app, project)?.target else {
        return Err("Wähle zuerst, wo dein Produkt stehen soll.".into());
    };
    let password = Keyring
        .get(&password_key(project))
        .map_err(text)?
        .ok_or("Der Zugang fehlt. Verbinde dich neu.")?;
    Ok((target, password))
}

/// Liegen dort schon Einträge zu diesem Produkt? Ohne eigenen Server als Ziel gilt ja,
/// dann gibt es nichts mitzunehmen.
pub(super) fn has_entries(app: &AppHandle, project: &Path) -> Result<bool, String> {
    let entry = store(app)?.get(project).map_err(text)?;
    if !entry.is_some_and(|e| matches!(e.target, Target::Server(_))) {
        return Ok(true);
    }
    let (target, password) = access(app, project)?;
    Ok(check_server(&target, &password).map_err(text)?.entries)
}

#[derive(Debug, Clone, Serialize)]
pub struct Connected {
    view: PublishView,
    checkup: Checkup,
}

/// Womit sich der Server ausweist. Das Passwort bleibt dabei hier.
#[tauri::command]
pub async fn server_greet(host: String, port: u16) -> Result<String, String> {
    blocking(move || greet_server(&host, port).map_err(text)).await
}

/// Verbindet den Server, den der Mensch an seinem Schlüssel erkannt hat, und
/// sieht ihn sich an. Dort ändert sich dabei nichts.
#[tauri::command]
pub async fn server_connect(
    app: AppHandle,
    project: PathBuf,
    target: ServerTarget,
    password: String,
) -> Result<Connected, String> {
    blocking(move || {
        let entry = store(&app)?.get(&project).map_err(text)?;
        let old = entry.as_ref().and_then(|e| match &e.target {
            Target::Server(old) => Some(old),
            _ => None,
        });
        // Nur wer schon einmal lief, hat dort Einträge, die bleiben sollen.
        let settled = old.filter(|_| entry.as_ref().is_some_and(|e| !e.releases.is_empty()));
        let (target, checkup) = connect_server(target, &password, settled).map_err(text)?;
        let same = old.is_some_and(|old| old.same_server(&target));
        match entry {
            Some(entry) if same => relink(&app, entry, target)?,
            _ => {
                choose(&app, &project, Target::Server(target))?;
            }
        }
        Keyring
            .set(&password_key(&project), &password)
            .map_err(text)?;
        super::server_guard::reconnected(&app, &project);
        let view = view(&app, &project)?;
        Ok::<_, String>(Connected { view, checkup })
    })
    .await
}

/// Sieht sich den Server noch einmal an.
#[tauri::command]
pub async fn server_check(app: AppHandle, project: PathBuf) -> Result<Checkup, String> {
    blocking(move || {
        let (target, password) = access(&app, &project)?;
        check_server(&target, &password).map_err(text)
    })
    .await
}

/// Richtet Docker ein. Die Oberfläche fragt vorher.
#[tauri::command]
pub async fn server_set_up(app: AppHandle, project: PathBuf) -> Result<Checkup, String> {
    blocking(move || {
        if app.state::<Publishing>().busy_with(&project) {
            return Err("Das Veröffentlichen läuft gerade.".to_string());
        }
        let (target, password) = access(&app, &project)?;
        set_up_server(&target, &password).map_err(text)
    })
    .await
}

/// Der Link, mit dem das erste Konto entsteht.
#[tauri::command]
pub async fn server_invite(app: AppHandle, project: PathBuf) -> Result<String, String> {
    blocking(move || {
        let (target, password) = access(&app, &project)?;
        invite_server(&target, &password).map_err(text)
    })
    .await
}
