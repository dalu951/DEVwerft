//! Parallele Agenten in eigenen Arbeitskopien (ADR-0019). Jeder Agent
//! arbeitet in einem Git-Worktree mit eigenem Branch; fertige Arbeit wird
//! in den Branch des Projekts zusammengeführt.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use devwerft_core::git::{MergeOutcome, Repo, Worktree};
use tauri::{AppHandle, Manager};

use super::blocking;

/// Ordner für die Arbeitskopien eines Projekts, außerhalb des Projektordners,
/// damit sie dort weder in `git status` noch in Suchen auftauchen.
pub(super) fn worktree_base(app: &AppHandle, root: &Path) -> Result<PathBuf, String> {
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|err| err.to_string())?;
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    canonical.hash(&mut hasher);
    let name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "projekt".into());
    Ok(data
        .join("arbeitskopien")
        .join(format!("{name}-{:08x}", hasher.finish() as u32)))
}

fn open(repo: &str) -> Result<Repo, String> {
    Repo::open(Path::new(repo)).map_err(|err| err.to_string())
}

/// Commit-Nachricht für Arbeit, die der Agent nicht selbst gesichert hat.
fn save_message(task: &str) -> String {
    let short: String = task.chars().take(72).collect();
    format!("feat: {short}")
}

#[tauri::command]
pub async fn parallel_list(repo: String) -> Result<Vec<Worktree>, String> {
    blocking(move || open(&repo)?.worktrees().map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn parallel_create(
    app: AppHandle,
    repo: String,
    task: String,
    agent: String,
) -> Result<Worktree, String> {
    blocking(move || {
        let repo = open(&repo)?;
        let root = repo.main_root().map_err(|e| e.to_string())?;
        let base = worktree_base(&app, &root)?;
        repo.add_worktree(&base, &task, &agent)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Sichert offene Änderungen, führt zusammen und räumt bei Erfolg die
/// Arbeitskopie samt Branch auf.
#[tauri::command]
pub async fn parallel_merge(repo: String, name: String) -> Result<MergeOutcome, String> {
    blocking(move || {
        let repo = open(&repo)?;
        let wt = repo.worktree(&name).map_err(|e| e.to_string())?;
        repo.commit_worktree(&name, &save_message(&wt.task))
            .map_err(|e| e.to_string())?;
        let outcome = repo.merge_worktree(&name).map_err(|e| e.to_string())?;
        if !matches!(outcome, MergeOutcome::Conflicts { .. }) {
            repo.remove_worktree(&name, true)
                .map_err(|e| e.to_string())?;
        }
        Ok::<_, String>(outcome)
    })
    .await
}

/// Verwirft eine Arbeitskopie. Mit `keep_branch` bleibt die Arbeit im Branch.
#[tauri::command]
pub async fn parallel_remove(repo: String, name: String, keep_branch: bool) -> Result<(), String> {
    blocking(move || {
        open(&repo)?
            .remove_worktree(&name, !keep_branch)
            .map_err(|e| e.to_string())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::save_message;

    #[test]
    fn nachricht_wird_gekuerzt() {
        assert_eq!(save_message("Suche"), "feat: Suche");
        assert_eq!(save_message(&"x".repeat(100)).len(), 6 + 72);
    }
}
