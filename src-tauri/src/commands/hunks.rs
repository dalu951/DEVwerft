//! Änderungen abschnittsweise prüfen (ADR-0020). Wie bei den Git-Befehlen öffnet
//! jeder Aufruf das Repository neu und sieht so den aktuellen Stand auf der Platte.

use std::path::PathBuf;

use devwerft_core::git::{
    GitError, NewReviewNote, RejectUndo, Repo, ReviewFile, ReviewNote, ReviewSide, feedback_prompt,
};
use devwerft_core::project::Use;
use tauri::AppHandle;

use super::blocking;
use super::git::occupy;

fn with_repo<T, F>(repo: String, work: F) -> impl Future<Output = Result<T, String>>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> Result<T, GitError> + Send + 'static,
{
    blocking(move || work(&Repo::open(&PathBuf::from(repo))?))
}

fn with_repo_write<T, F>(
    app: AppHandle,
    repo: String,
    work: F,
) -> impl Future<Output = Result<T, String>>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> Result<T, GitError> + Send + 'static,
{
    blocking(move || {
        let _held = occupy(&app, &repo, Use::Writes).map_err(GitError::Git)?;
        work(&Repo::open(&PathBuf::from(repo))?)
    })
}

#[tauri::command]
pub async fn hunks_list(repo: String, side: ReviewSide) -> Result<Vec<ReviewFile>, String> {
    with_repo(repo, move |r| r.review(side)).await
}

#[tauri::command]
pub async fn hunks_accept(
    app: AppHandle,
    repo: String,
    file: String,
    hunk: String,
) -> Result<(), String> {
    with_repo_write(app, repo, move |r| r.accept_hunk(&file, &hunk)).await
}

#[tauri::command]
pub async fn hunks_reject(
    app: AppHandle,
    repo: String,
    file: String,
    hunk: String,
) -> Result<RejectUndo, String> {
    with_repo_write(app, repo, move |r| r.reject_hunk(&file, &hunk)).await
}

#[tauri::command]
pub async fn hunks_unaccept(
    app: AppHandle,
    repo: String,
    file: String,
    hunk: String,
) -> Result<(), String> {
    with_repo_write(app, repo, move |r| r.unaccept_hunk(&file, &hunk)).await
}

#[tauri::command]
pub async fn hunks_undo_reject(
    app: AppHandle,
    repo: String,
    undo: RejectUndo,
) -> Result<(), String> {
    with_repo_write(app, repo, move |r| r.undo_reject(&undo)).await
}

#[tauri::command]
pub async fn hunks_notes(repo: String) -> Result<Vec<ReviewNote>, String> {
    with_repo(repo, Repo::review_notes).await
}

#[tauri::command]
pub async fn hunks_add_note(repo: String, note: NewReviewNote) -> Result<ReviewNote, String> {
    with_repo(repo, move |r| r.add_review_note(note)).await
}

#[tauri::command]
pub async fn hunks_remove_note(repo: String, id: String) -> Result<(), String> {
    with_repo(repo, move |r| r.remove_review_note(&id)).await
}

/// Baut die Rückmeldung für den Agenten und leert danach die Kommentare.
#[tauri::command]
pub async fn hunks_take_feedback(repo: String) -> Result<String, String> {
    with_repo(repo, |r| {
        let prompt = feedback_prompt(&r.review_notes()?);
        r.clear_review_notes()?;
        Ok(prompt)
    })
    .await
}
