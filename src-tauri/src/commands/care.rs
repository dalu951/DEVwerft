//! Befehle der Repo-Pflege. Alles läuft lokal auf dem Gerät des Nutzers.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use devwerft_core::git::{BranchCleanup, DeletedBranch, Repo};
use serde::Serialize;

use super::blocking;

#[derive(Debug, Serialize)]
pub struct BranchReport {
    pub base: String,
    pub candidates: Vec<BranchCleanup>,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

#[tauri::command]
pub async fn care_branches(
    repo: String,
    base: Option<String>,
    stale_days: u32,
) -> Result<BranchReport, String> {
    blocking(move || {
        let repo = Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())?;
        let base = base
            .filter(|b| !b.trim().is_empty())
            .or_else(|| repo.default_branch())
            .ok_or_else(|| "Kein Basis-Branch gefunden".to_string())?;
        let candidates = repo
            .cleanup_candidates(&base, stale_days, now())
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(BranchReport { base, candidates })
    })
    .await
}

#[tauri::command]
pub async fn care_delete_branches(
    repo: String,
    names: Vec<String>,
    base: String,
    allow_unmerged: bool,
) -> Result<Vec<DeletedBranch>, String> {
    blocking(move || {
        let repo = Repo::open(&PathBuf::from(repo))?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        repo.delete_branches(&names, &base, allow_unmerged)
    })
    .await
}

#[tauri::command]
pub async fn care_restore_branches(
    repo: String,
    branches: Vec<DeletedBranch>,
) -> Result<(), String> {
    blocking(move || Repo::open(&PathBuf::from(repo))?.restore_branches(&branches)).await
}
