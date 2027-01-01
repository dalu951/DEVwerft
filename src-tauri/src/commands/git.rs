//! Git-Befehle für die Oberfläche. Jeder Aufruf öffnet das Repository neu, so
//! hält die App keinen Zustand und sieht immer den aktuellen Stand auf der Platte.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use devwerft_core::git::{
    Blame, BranchInfo, CommitDetail, CommitInfo, CommitRules, FileChange, FileHistory, GitError,
    GraphPage, GraphScope, Graphs, Repo, RepoInfo, StashEntry, stash_apply, stash_drop, stash_list,
    stash_pop, stash_save,
};
use devwerft_core::project::Use;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::projects::{Agents, Claim};

fn with_repo<T, F>(repo: String, work: F) -> impl Future<Output = Result<T, String>>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> Result<T, GitError> + Send + 'static,
{
    blocking(move || {
        let repo = Repo::open(&PathBuf::from(repo))?;
        work(&repo)
    })
}

/// Belegt den Ordner für einen Eingriff von Hand (ADR-0098). `Use::Alone`, wenn
/// sich der Branch oder seine Commits unter einem Agenten verschieben würden,
/// sonst `Use::Writes`. Der Fehler sagt, wer dort gerade arbeitet.
pub(super) fn occupy(app: &AppHandle, repo: &str, usage: Use) -> Result<Claim, String> {
    app.state::<Arc<Agents>>().hold(Path::new(repo), usage)
}

/// Wie [`with_repo`], aber nur, wenn im Ordner Platz für `usage` ist.
fn change_repo<T, F>(
    app: AppHandle,
    repo: String,
    usage: Use,
    work: F,
) -> impl Future<Output = Result<T, String>>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> Result<T, GitError> + Send + 'static,
{
    blocking(move || {
        let _held = occupy(&app, &repo, usage)?;
        let repo = Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())?;
        work(&repo).map_err(|e| e.to_string())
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
pub async fn git_stage(app: AppHandle, repo: String, files: Vec<String>) -> Result<(), String> {
    change_repo(app, repo, Use::Writes, move |r| {
        r.stage(&files.iter().map(String::as_str).collect::<Vec<_>>())
    })
    .await
}

#[tauri::command]
pub async fn git_unstage(app: AppHandle, repo: String, files: Vec<String>) -> Result<(), String> {
    change_repo(app, repo, Use::Writes, move |r| {
        r.unstage(&files.iter().map(String::as_str).collect::<Vec<_>>())
    })
    .await
}

#[tauri::command]
pub async fn git_commit(app: AppHandle, repo: String, message: String) -> Result<String, String> {
    change_repo(app, repo, Use::Writes, move |r| r.commit(&message)).await
}

#[tauri::command]
pub async fn git_commit_rules(repo: String) -> Result<CommitRules, String> {
    with_repo(repo, Repo::commit_rules).await
}

#[tauri::command]
pub async fn git_amend(app: AppHandle, repo: String, message: String) -> Result<String, String> {
    change_repo(app, repo, Use::Writes, move |r| r.commit_amend(&message)).await
}

#[tauri::command]
pub async fn git_discard(app: AppHandle, repo: String, file: String) -> Result<(), String> {
    change_repo(app, repo, Use::Writes, move |r| r.discard_file(&file)).await
}

#[tauri::command]
pub async fn git_commit_detail(repo: String, sha: String) -> Result<CommitDetail, String> {
    with_repo(repo, move |r| r.commit_detail(&sha)).await
}

#[tauri::command]
pub async fn git_stash_list(repo: String) -> Result<Vec<StashEntry>, String> {
    with_repo(repo, move |r| stash_list(&r.info()?.root)).await
}

#[tauri::command]
pub async fn git_stash_save(
    app: AppHandle,
    repo: String,
    message: Option<String>,
    include_untracked: bool,
) -> Result<(), String> {
    change_repo(app, repo, Use::Writes, move |r| {
        stash_save(&r.info()?.root, message.as_deref(), include_untracked)
    })
    .await
}

#[tauri::command]
pub async fn git_stash_apply(app: AppHandle, repo: String, index: usize) -> Result<(), String> {
    change_repo(app, repo, Use::Writes, move |r| {
        stash_apply(&r.info()?.root, index)
    })
    .await
}

#[tauri::command]
pub async fn git_stash_pop(app: AppHandle, repo: String, index: usize) -> Result<(), String> {
    change_repo(app, repo, Use::Writes, move |r| {
        stash_pop(&r.info()?.root, index)
    })
    .await
}

#[tauri::command]
pub async fn git_stash_drop(app: AppHandle, repo: String, index: usize) -> Result<(), String> {
    change_repo(app, repo, Use::Writes, move |r| {
        stash_drop(&r.info()?.root, index)
    })
    .await
}

#[tauri::command]
pub async fn git_log(repo: String, limit: usize) -> Result<Vec<CommitInfo>, String> {
    with_repo(repo, move |r| r.log(limit.min(500))).await
}

/// Ausschnitt des Verlaufs mit Zweigen. Die Reihenfolge merkt sich die App,
/// solange sich kein Branch bewegt.
#[tauri::command]
pub async fn git_graph(
    app: AppHandle,
    repo: String,
    scope: GraphScope,
    offset: usize,
    count: usize,
) -> Result<GraphPage, String> {
    with_repo(repo, move |r| {
        app.state::<Graphs>().page(r, scope, offset, count)
    })
    .await
}

/// Herkunft je Zeile. `project` kann ein Unterordner des Repositorys sein,
/// `file` ist relativ dazu und `text` der Stand im Editor.
#[tauri::command]
pub async fn git_blame(project: String, file: String, text: String) -> Result<Blame, String> {
    with_repo(project.clone(), move |r| {
        r.blame(&r.path_from(Path::new(&project), &file)?, &text)
    })
    .await
}

#[tauri::command]
pub async fn git_file_history(
    project: String,
    file: String,
    limit: usize,
) -> Result<FileHistory, String> {
    with_repo(project.clone(), move |r| {
        r.file_history(&r.path_from(Path::new(&project), &file)?, limit)
    })
    .await
}

/// `path` und `renamed_from` kommen aus dem Dateiverlauf, gelten also ab der
/// Wurzel des Repositorys.
#[tauri::command]
pub async fn git_file_diff(
    repo: String,
    sha: String,
    path: String,
    renamed_from: Option<String>,
) -> Result<String, String> {
    with_repo(repo, move |r| {
        r.file_diff_in(&sha, &path, renamed_from.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn git_branches(repo: String) -> Result<Vec<BranchInfo>, String> {
    with_repo(repo, Repo::branches).await
}

#[tauri::command]
pub async fn git_create_branch(
    app: AppHandle,
    repo: String,
    name: String,
    checkout: bool,
) -> Result<(), String> {
    // Nur anlegen stört niemanden.
    let usage = if checkout { Use::Alone } else { Use::Reads };
    change_repo(app, repo, usage, move |r| r.create_branch(&name, checkout)).await
}

#[tauri::command]
pub async fn git_switch_branch(app: AppHandle, repo: String, name: String) -> Result<(), String> {
    change_repo(app, repo, Use::Alone, move |r| r.switch_branch(&name)).await
}
