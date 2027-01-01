//! Abgleich mit Remotes, Remotes verwalten sowie Merge/Rebase mit Konfliktlösung
//! (ADR-0020). Für HTTPS-Remotes eines verbundenen Dienstes reicht DEVwerft das
//! Token aus dem Schlüsselbund nur für den einen git-Aufruf weiter.

use std::path::{Path, PathBuf};

use devwerft_core::care::{GitAuth, account_for_remote};
use devwerft_core::forge::AccountStore;
use devwerft_core::git::{ConflictFile, Leftover, PullMode, Remote, Repo, SyncOutcome, SyncState};
use devwerft_core::project::Use;
use tauri::AppHandle;

use super::blocking;
use super::forge::{Keyring, accounts_file};
use super::git::occupy;
use super::projects::Claim;

fn open(repo: &str) -> Result<Repo, String> {
    Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())
}

/// Zugangsdaten für eine HTTP(S)-Adresse eines verbundenen Dienstes.
fn auth_for_url_str(accounts: &Path, url: &str) -> Option<GitAuth> {
    let store = AccountStore::new(accounts, &Keyring);
    let list = store.list().ok()?;
    let (account, _) = account_for_remote(&list, url)?;
    let token = store.token(account).ok()?;
    devwerft_core::forge::auth_for_url(account, &token, url)
}

/// Zugangsdaten für ein Remote (Abruf), wenn es per HTTPS oder strengem
/// Loopback-HTTP auf einen verbundenen Dienst zeigt. SSH-Remotes nutzen weiter
/// Schlüssel und Agent des Nutzers.
pub(super) fn auth_for(accounts: &Path, repo: &Repo, remote: &str) -> Option<GitAuth> {
    let url = repo.remote_fetch_url(remote)?;
    auth_for_url_str(accounts, &url)
}

/// Zugangsdaten für einen Push. Prüft die effektive Push-Adresse (`pushurl`,
/// `pushInsteadOf`, `insteadOf`), damit kein Token an einen anderen Host abfließt.
pub(super) fn push_auth_for(accounts: &Path, repo: &Repo, remote: &str) -> Option<GitAuth> {
    let url = repo.remote_push_url(remote)?;
    auth_for_url_str(accounts, &url)
}

fn upstream_auth(accounts: &Path, repo: &Repo) -> Result<Option<GitAuth>, String> {
    let state = repo.sync_state().map_err(|e| e.to_string())?;
    Ok(state.remote.and_then(|r| auth_for(accounts, repo, &r)))
}

fn upstream_push_auth(accounts: &Path, repo: &Repo) -> Result<Option<GitAuth>, String> {
    let state = repo.sync_state().map_err(|e| e.to_string())?;
    Ok(state.remote.and_then(|r| push_auth_for(accounts, repo, &r)))
}

/// Öffnet das Repository zum Ändern, wenn dort Platz ist. Belegt bleibt es, solange
/// es die Anmeldung gibt.
fn change(app: &AppHandle, repo: &str, usage: Use) -> Result<(Claim, Repo), String> {
    let held = occupy(app, repo, usage)?;
    Ok((held, open(repo)?))
}

#[tauri::command]
pub async fn git_sync_state(repo: String) -> Result<SyncState, String> {
    blocking(move || open(&repo)?.sync_state().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_fetch(app: AppHandle, repo: String, remote: Option<String>) -> Result<(), String> {
    let accounts = accounts_file(&app)?;
    blocking(move || {
        let r = open(&repo)?;
        let remote = match remote {
            Some(name) => name,
            None => r
                .sync_state()
                .map_err(|e| e.to_string())?
                .remote
                .ok_or_else(|| "Das Repository hat noch kein Remote.".to_string())?,
        };
        let auth = auth_for(&accounts, &r, &remote);
        r.fetch(&remote, auth.as_ref()).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_pull(app: AppHandle, repo: String, mode: PullMode) -> Result<SyncOutcome, String> {
    let accounts = accounts_file(&app)?;
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Alone)?;
        let auth = upstream_auth(&accounts, &r)?;
        r.pull(mode, auth.as_ref()).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_push(app: AppHandle, repo: String) -> Result<String, String> {
    let accounts = accounts_file(&app)?;
    blocking(move || {
        let r = open(&repo)?;
        let auth = upstream_push_auth(&accounts, &r)?;
        r.push(auth.as_ref()).map_err(|e| e.to_string())
    })
    .await
}

/// Ohne `accepted` wird nicht nach Konfliktzeichen gesucht.
#[tauri::command]
pub async fn git_merge(
    app: AppHandle,
    repo: String,
    target: String,
    accepted: Option<Vec<Leftover>>,
) -> Result<SyncOutcome, String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Alone)?;
        match accepted {
            Some(accepted) => r.merge_accepting(&target, &accepted),
            None => r.merge(&target),
        }
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_rebase(app: AppHandle, repo: String, onto: String) -> Result<SyncOutcome, String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Alone)?;
        r.rebase(&onto).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_cherry_pick(
    app: AppHandle,
    repo: String,
    commit: String,
    accepted: Option<Vec<Leftover>>,
) -> Result<SyncOutcome, String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Alone)?;
        r.cherry_pick_accepting(&commit, &accepted.unwrap_or_default())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_continue(
    app: AppHandle,
    repo: String,
    accepted: Option<Vec<Leftover>>,
) -> Result<SyncOutcome, String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Alone)?;
        r.continue_accepting(&accepted.unwrap_or_default())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_abort(app: AppHandle, repo: String) -> Result<(), String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Alone)?;
        r.abort_operation().map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_conflict_file(repo: String, path: String) -> Result<ConflictFile, String> {
    blocking(move || open(&repo)?.conflict_file(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_resolve_conflict(
    app: AppHandle,
    repo: String,
    path: String,
    content: Option<String>,
) -> Result<(), String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Writes)?;
        r.resolve_conflict(&path, content.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_resolve_side(
    app: AppHandle,
    repo: String,
    path: String,
    theirs: bool,
) -> Result<(), String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Writes)?;
        r.resolve_with_side(&path, theirs)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_remotes(repo: String) -> Result<Vec<Remote>, String> {
    blocking(move || open(&repo)?.remotes().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_add_remote(
    app: AppHandle,
    repo: String,
    name: String,
    url: String,
) -> Result<(), String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Writes)?;
        r.add_remote(&name, &url).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_set_remote_url(
    app: AppHandle,
    repo: String,
    name: String,
    url: String,
) -> Result<(), String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Writes)?;
        r.set_remote_url(&name, &url).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_rename_remote(
    app: AppHandle,
    repo: String,
    name: String,
    new_name: String,
) -> Result<(), String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Writes)?;
        r.rename_remote(&name, &new_name).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_remove_remote(app: AppHandle, repo: String, name: String) -> Result<(), String> {
    blocking(move || {
        let (_held, r) = change(&app, &repo, Use::Writes)?;
        r.remove_remote(&name).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_conflict_brief(repo: String) -> Result<String, String> {
    blocking(move || {
        let state = open(&repo)?.sync_state().map_err(|e| e.to_string())?;
        Ok::<_, String>(devwerft_core::git::conflict_agent_brief(
            &state.conflicts,
            state.operation,
        ))
    })
    .await
}
