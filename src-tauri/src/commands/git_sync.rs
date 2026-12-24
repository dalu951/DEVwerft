//! Abgleich mit Remotes, Remotes verwalten sowie Merge/Rebase mit Konfliktlösung
//! (ADR-0020). Für HTTPS-Remotes eines verbundenen Dienstes reicht DEVwerft das
//! Token aus dem Schlüsselbund nur für den einen git-Aufruf weiter.

use std::path::{Path, PathBuf};

use devwerft_core::care::{GitAuth, account_for_remote};
use devwerft_core::forge::AccountStore;
use devwerft_core::git::{ConflictFile, PullMode, Remote, Repo, SyncOutcome, SyncState};
use tauri::AppHandle;

use super::blocking;
use super::forge::{Keyring, accounts_file};

fn open(repo: &str) -> Result<Repo, String> {
    Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())
}

/// Zugangsdaten für ein Remote, wenn es per HTTPS auf einen verbundenen Dienst zeigt.
/// SSH-Remotes nutzen weiter Schlüssel und Agent des Nutzers.
pub(super) fn auth_for(accounts: &Path, repo: &Repo, remote: &str) -> Option<GitAuth> {
    let url = repo.remote_url(remote)?;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let store = AccountStore::new(accounts, &Keyring);
    let list = store.list().ok()?;
    let (account, _) = account_for_remote(&list, &url)?;
    let token = store.token(account).ok()?;
    let login = account.id.rsplit('/').next().unwrap_or_default();
    Some(GitAuth::for_account(account.kind, login, &token))
}

fn upstream_auth(accounts: &Path, repo: &Repo) -> Result<Option<GitAuth>, String> {
    let state = repo.sync_state().map_err(|e| e.to_string())?;
    Ok(state.remote.and_then(|r| auth_for(accounts, repo, &r)))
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
        let r = open(&repo)?;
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
        let auth = upstream_auth(&accounts, &r)?;
        r.push(auth.as_ref()).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_merge(repo: String, target: String) -> Result<SyncOutcome, String> {
    blocking(move || open(&repo)?.merge(&target).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_rebase(repo: String, onto: String) -> Result<SyncOutcome, String> {
    blocking(move || open(&repo)?.rebase(&onto).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_cherry_pick(repo: String, commit: String) -> Result<SyncOutcome, String> {
    blocking(move || open(&repo)?.cherry_pick(&commit).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_continue(repo: String) -> Result<SyncOutcome, String> {
    blocking(move || open(&repo)?.continue_operation().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_abort(repo: String) -> Result<(), String> {
    blocking(move || open(&repo)?.abort_operation().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_conflict_file(repo: String, path: String) -> Result<ConflictFile, String> {
    blocking(move || open(&repo)?.conflict_file(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_resolve_conflict(
    repo: String,
    path: String,
    content: Option<String>,
) -> Result<(), String> {
    blocking(move || {
        open(&repo)?
            .resolve_conflict(&path, content.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_resolve_side(repo: String, path: String, theirs: bool) -> Result<(), String> {
    blocking(move || {
        open(&repo)?
            .resolve_with_side(&path, theirs)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_remotes(repo: String) -> Result<Vec<Remote>, String> {
    blocking(move || open(&repo)?.remotes().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn git_add_remote(repo: String, name: String, url: String) -> Result<(), String> {
    blocking(move || {
        open(&repo)?
            .add_remote(&name, &url)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_set_remote_url(repo: String, name: String, url: String) -> Result<(), String> {
    blocking(move || {
        open(&repo)?
            .set_remote_url(&name, &url)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_rename_remote(repo: String, name: String, new_name: String) -> Result<(), String> {
    blocking(move || {
        open(&repo)?
            .rename_remote(&name, &new_name)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn git_remove_remote(repo: String, name: String) -> Result<(), String> {
    blocking(move || open(&repo)?.remove_remote(&name).map_err(|e| e.to_string())).await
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
