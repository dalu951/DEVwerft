//! Befehle der Repo-Pflege. Alles läuft lokal auf dem Gerät des Nutzers.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use devwerft_core::care::{
    CiFile, ForgeFlavor, Outdated, Project, SystemDirRunner, UpdateOutcome, check_outdated,
    dependency_ci, detect_projects, update_all,
};
use devwerft_core::git::{BranchCleanup, DeletedBranch, GitError, Repo};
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

#[derive(Debug, Serialize)]
pub struct ProjectReport {
    pub project: Project,
    pub supported: bool,
    pub outdated: Vec<Outdated>,
    pub error: Option<String>,
}

#[tauri::command]
pub async fn care_deps_check(repo: String) -> Result<Vec<ProjectReport>, String> {
    blocking(move || {
        let root = Repo::open(&PathBuf::from(repo))?.info()?.root;
        let reports = detect_projects(&root)
            .into_iter()
            .map(|project| {
                let supported = project.ecosystem.local_support();
                let (outdated, error) = if supported {
                    match check_outdated(&root, &project, &SystemDirRunner) {
                        Ok(list) => (list, None),
                        Err(err) => (Vec::new(), Some(err.to_string())),
                    }
                } else {
                    (Vec::new(), None)
                };
                ProjectReport {
                    project,
                    supported,
                    outdated,
                    error,
                }
            })
            .collect();
        Ok::<_, GitError>(reports)
    })
    .await
}

#[tauri::command]
pub async fn care_deps_update(repo: String) -> Result<UpdateOutcome, String> {
    blocking(move || {
        let repo = Repo::open(&PathBuf::from(repo))?;
        let root = repo.info()?.root;
        let existing: Vec<String> = repo.branches()?.into_iter().map(|b| b.name).collect();
        let base = format!("pflege/abhaengigkeiten-{}", today());
        let branch = (1..)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|name| !existing.contains(name))
            .unwrap_or(base);
        update_all(&repo, &detect_projects(&root), &branch, &SystemDirRunner)
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct CiPreview {
    pub flavor: ForgeFlavor,
    pub file: CiFile,
    pub exists: bool,
}

fn ci_preview(repo: &str, flavor: Option<ForgeFlavor>) -> Result<CiPreview, GitError> {
    let repo = Repo::open(&PathBuf::from(repo))?;
    let root = repo.info()?.root;
    let flavor = flavor.unwrap_or_else(|| match repo.remote_url("origin") {
        Some(url) if url.contains("github.com") => ForgeFlavor::GitHub,
        Some(_) => ForgeFlavor::Other,
        None => ForgeFlavor::GitHub,
    });
    let has_workflows = root.join(".github/workflows").is_dir();
    let file = dependency_ci(&detect_projects(&root), flavor, has_workflows);
    let exists = root.join(&file.path).exists();
    Ok(CiPreview {
        flavor,
        file,
        exists,
    })
}

#[tauri::command]
pub async fn care_ci_preview(
    repo: String,
    flavor: Option<ForgeFlavor>,
) -> Result<CiPreview, String> {
    blocking(move || ci_preview(&repo, flavor)).await
}

/// Schreibt die CI-Konfiguration ins Repository. Eine vorhandene Datei bleibt unberührt.
#[tauri::command]
pub async fn care_ci_write(repo: String, flavor: ForgeFlavor) -> Result<String, String> {
    blocking(move || {
        let preview = ci_preview(&repo, Some(flavor)).map_err(|e| e.to_string())?;
        if preview.exists {
            return Err(format!("{} gibt es schon", preview.file.path));
        }
        let root = Repo::open(&PathBuf::from(&repo))
            .and_then(|r| r.info())
            .map_err(|e| e.to_string())?
            .root;
        let target = root.join(&preview.file.path);
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&target, &preview.file.content).map_err(|e| e.to_string())?;
        Ok(preview.file.path)
    })
    .await
}

/// Heutiges Datum (UTC) als `JJJJ-MM-TT`, ohne zusätzliche Abhängigkeit.
fn today() -> String {
    let days = now().div_euclid(86_400);
    // Algorithmus „civil_from_days“ von Howard Hinnant.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn datum_hat_das_richtige_format() {
        let d = super::today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"));
    }
}
