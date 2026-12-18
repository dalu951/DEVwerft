//! Git-Befehle für die Oberfläche. Jeder Aufruf öffnet das Repository neu, so
//! hält die App keinen Zustand und sieht immer den aktuellen Stand auf der Platte.

use std::path::PathBuf;

use devwerft_core::git::{BranchInfo, CommitInfo, FileChange, Repo, RepoInfo};

use super::blocking;

fn with_repo<T, F>(repo: String, work: F) -> impl Future<Output = Result<T, String>>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> Result<T, devwerft_core::git::GitError> + Send + 'static,
{
    blocking(move || {
        let repo = Repo::open(&PathBuf::from(repo))?;
        work(&repo)
    })
}

#[tauri::command]
pub async fn git_open(repo: String) -> Result<RepoInfo, String> {
    with_repo(repo, Repo::info).await
}

#[tauri::command]
pub async fn git_status(repo: String) -> Result<Vec<FileChange>, String> {
    with_repo(repo, Repo::status).await
}

#[tauri::command]
pub async fn git_diff(repo: String, file: String, staged: bool) -> Result<String, String> {
    with_repo(repo, move |r| r.diff(&file, staged)).await
}

#[tauri::command]
pub async fn git_stage(repo: String, files: Vec<String>) -> Result<(), String> {
    with_repo(repo, move |r| {
        r.stage(&files.iter().map(String::as_str).collect::<Vec<_>>())
    })
    .await
}

#[tauri::command]
pub async fn git_unstage(repo: String, files: Vec<String>) -> Result<(), String> {
    with_repo(repo, move |r| {
        r.unstage(&files.iter().map(String::as_str).collect::<Vec<_>>())
    })
    .await
}

#[tauri::command]
pub async fn git_commit(repo: String, message: String) -> Result<String, String> {
    with_repo(repo, move |r| r.commit(&message)).await
}

#[tauri::command]
pub async fn git_log(repo: String, limit: usize) -> Result<Vec<CommitInfo>, String> {
    with_repo(repo, move |r| r.log(limit.min(500))).await
}

#[tauri::command]
pub async fn git_branches(repo: String) -> Result<Vec<BranchInfo>, String> {
    with_repo(repo, Repo::branches).await
}

#[tauri::command]
pub async fn git_create_branch(repo: String, name: String, checkout: bool) -> Result<(), String> {
    with_repo(repo, move |r| r.create_branch(&name, checkout)).await
}

#[tauri::command]
pub async fn git_switch_branch(repo: String, name: String) -> Result<(), String> {
    with_repo(repo, move |r| r.switch_branch(&name)).await
}
