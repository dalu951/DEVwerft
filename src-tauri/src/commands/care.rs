//! Befehle der Repo-Pflege. Alles läuft lokal auf dem Gerät des Nutzers.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use devwerft_core::care::{
    CiFile, CiSystem, ForgeFlavor, GitAuth, Outdated, Project, ReleaseError, ReleaseOutcome,
    ReleasePlan, SecretFinding, SystemDirRunner, SystemGit, TriageItem, Unchecked, UpdateKind,
    UpdateOutcome, Vulnerability, account_for_remote, can_raise, check_outdated, create_release,
    dependency_ci, detect_projects, find_secrets, find_vulnerabilities, is_pinned,
    latest_release_tag, manifests_naming, parse_remote, plan_release, push_release, release_notes,
    scan_packages, security_ci, triage, update_all,
};
use devwerft_core::forge::{
    Account, AccountStore, Forge, ForgeError, LIST_LIMIT, NewRelease, PoliteClient, UreqClient,
    client_for,
};
use tauri::AppHandle;

use super::forge::{Keyring, accounts_file};
use super::git::occupy;
use super::packages::{cooldown, inspector};
use devwerft_core::git::{BranchCleanup, DeletedBranch, GitError, Repo};
use devwerft_core::project::Use;
use devwerft_core::publish::bill_of_commit;
use devwerft_core::storage::write_atomic;
use serde::Serialize;

use super::blocking;

#[derive(Debug, Serialize)]
pub struct BranchReport {
    pub base: String,
    pub candidates: Vec<BranchCleanup>,
}

pub(crate) fn now() -> i64 {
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
    /// Schreibt das Projekt seine Versionen fest?
    pub pinned: bool,
    pub outdated: Vec<Outdated>,
    /// Pakete, deren neue Hauptversion sich geführt umstellen lässt (ADR-0091).
    pub jumps: Vec<String>,
    pub error: Option<String>,
}

#[tauri::command]
pub async fn care_deps_check(app: AppHandle, repo: String) -> Result<Vec<ProjectReport>, String> {
    blocking(move || {
        let root = Repo::open(&PathBuf::from(repo))?.info()?.root;
        let http = UreqClient::default();
        let inspector = inspector(cooldown(&app), &http, &root);
        let reports = detect_projects(&root)
            .into_iter()
            .map(|project| {
                let (outdated, error) =
                    match check_outdated(&root, &project, &SystemDirRunner, &inspector) {
                        Ok(list) => (list, None),
                        Err(err) => (Vec::new(), Some(err.to_string())),
                    };
                let jumps = outdated
                    .iter()
                    .filter(|o| o.kind == UpdateKind::Major && can_raise(project.ecosystem))
                    .filter(|o| !manifests_naming(&root, &project, &o.name).is_empty())
                    .map(|o| o.name.clone())
                    .collect();
                ProjectReport {
                    jumps,
                    pinned: is_pinned(&root, &project),
                    project,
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
pub async fn care_deps_update(app: AppHandle, repo: String) -> Result<UpdateOutcome, String> {
    blocking(move || {
        let _held = occupy(&app, &repo, Use::Alone)?;
        let text = |e: GitError| e.to_string();
        let repo = Repo::open(&PathBuf::from(repo)).map_err(text)?;
        let root = repo.info().map_err(text)?.root;
        let existing: Vec<String> = repo
            .branches()
            .map_err(text)?
            .into_iter()
            .map(|b| b.name)
            .collect();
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
        let http = UreqClient::default();
        let projects = detect_projects(&root);
        let inspector = inspector(cooldown(&app), &http, &root);
        update_all(&repo, &projects, &branch, &SystemDirRunner, &inspector)
            .map_err(|e| e.to_string())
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
        write_new_file(&repo, &preview.file)
    })
    .await
}

/// Legt eine Datei im Repository an, überschreibt aber nie eine vorhandene.
fn write_new_file(repo: &str, file: &CiFile) -> Result<String, String> {
    let root = Repo::open(&PathBuf::from(repo))
        .and_then(|r| r.info())
        .map_err(|e| e.to_string())?
        .root;
    let target = root.join(&file.path);
    if target.exists() {
        return Err(format!("{} gibt es schon", file.path));
    }
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&target, &file.content).map_err(|e| e.to_string())?;
    Ok(file.path.clone())
}

#[derive(Debug, Serialize)]
pub struct SecurityReport {
    pub packages: usize,
    /// Was sich nicht abgleichen ließ, mit Grund.
    pub unchecked: Vec<Unchecked>,
    pub vulnerabilities: Vec<Vulnerability>,
    /// Die Schwachstellen-Datenbank war nicht erreichbar; der lokale Teil lief trotzdem.
    pub database_error: Option<String>,
    pub secrets: Vec<SecretFinding>,
}

#[tauri::command]
pub async fn care_security_scan(repo: String) -> Result<SecurityReport, String> {
    blocking(move || {
        let repo = Repo::open(&PathBuf::from(repo))?;
        let root = repo.info()?.root;
        let scan = scan_packages(&root);
        let packages = scan.packages;
        let (vulnerabilities, database_error) =
            match find_vulnerabilities(&packages, &UreqClient::default()) {
                Ok(list) => (list, None),
                Err(err) => (Vec::new(), Some(err.to_string())),
            };
        let secrets = find_secrets(&repo)?;
        Ok::<_, GitError>(SecurityReport {
            packages: packages.len(),
            unchecked: scan.unchecked,
            vulnerabilities,
            database_error,
            secrets,
        })
    })
    .await
}

/// Was in der gespeicherten Stückliste steht und was fehlt.
#[derive(Debug, Serialize)]
pub struct SavedBom {
    pub packages: usize,
    pub unchecked: Vec<Unchecked>,
}

/// Speichert die Stückliste eines gesicherten Stands (ADR-0092).
#[tauri::command]
pub async fn care_bom_save(
    repo: PathBuf,
    commit: Option<String>,
    target: PathBuf,
) -> Result<SavedBom, String> {
    blocking(move || {
        let commit = commit.as_deref().unwrap_or("HEAD");
        let bom = bill_of_commit(&repo, commit, chrono::Utc::now()).map_err(|e| e.to_string())?;
        write_atomic(&target, bom.text().as_bytes()).map_err(|e| e.to_string())?;
        Ok::<_, String>(SavedBom {
            packages: bom.packages,
            unchecked: bom.unchecked,
        })
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct SecurityCiPreview {
    pub system: CiSystem,
    pub file: CiFile,
    pub exists: bool,
}

fn security_preview(repo: &str, system: Option<CiSystem>) -> Result<SecurityCiPreview, GitError> {
    let repo = Repo::open(&PathBuf::from(repo))?;
    let root = repo.info()?.root;
    let system = system.unwrap_or_else(|| match repo.remote_url("origin") {
        Some(url) if url.contains("gitlab") => CiSystem::GitLab,
        _ => CiSystem::Actions,
    });
    let file = security_ci(system);
    let exists = root.join(&file.path).exists();
    Ok(SecurityCiPreview {
        system,
        file,
        exists,
    })
}

#[tauri::command]
pub async fn care_security_ci_preview(
    repo: String,
    system: Option<CiSystem>,
) -> Result<SecurityCiPreview, String> {
    blocking(move || security_preview(&repo, system)).await
}

#[tauri::command]
pub async fn care_security_ci_write(repo: String, system: CiSystem) -> Result<String, String> {
    blocking(move || {
        let preview = security_preview(&repo, Some(system)).map_err(|e| e.to_string())?;
        write_new_file(&repo, &preview.file)
    })
    .await
}

/// Heutiges Datum (UTC) als `JJJJ-MM-TT`, ohne zusätzliche Abhängigkeit.
pub(crate) fn today() -> String {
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

#[derive(Debug, Serialize)]
pub struct ReleaseView {
    pub plan: Option<ReleasePlan>,
    /// Neuester Versions-Tag, zum Veröffentlichen.
    pub latest: Option<String>,
    /// Grund, warum es gerade kein Release gibt.
    pub message: Option<String>,
}

#[tauri::command]
pub async fn care_release_plan(repo: String) -> Result<ReleaseView, String> {
    blocking(move || {
        let repo = Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())?;
        let latest = latest_release_tag(&repo).map_err(|e| e.to_string())?;
        Ok::<_, String>(match plan_release(&repo, &today()) {
            Ok(plan) => ReleaseView {
                plan: Some(plan),
                latest,
                message: None,
            },
            Err(err @ ReleaseError::NothingToRelease(_)) => ReleaseView {
                plan: None,
                latest,
                message: Some(err.to_string()),
            },
            Err(err) => return Err(err.to_string()),
        })
    })
    .await
}

#[tauri::command]
pub async fn care_release_create(
    app: AppHandle,
    repo: String,
    tag: String,
) -> Result<ReleaseOutcome, String> {
    blocking(move || {
        let _held = occupy(&app, &repo, Use::Alone)?;
        let repo = Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())?;
        create_release(&repo, &tag, &today()).map_err(|e| e.to_string())
    })
    .await
}

/// Konto, Token und Repository-Pfad beim Dienst für das `origin`-Remote.
pub(crate) fn remote_account(
    accounts_file: &std::path::Path,
    repo: &str,
) -> Result<(Account, String, String), String> {
    let repo = Repo::open(&PathBuf::from(repo)).map_err(|e| e.to_string())?;
    let url = repo
        .remote_url("origin")
        .ok_or_else(|| "Das Repository hat kein Remote „origin“.".to_string())?;
    let store = AccountStore::new(accounts_file, &Keyring);
    let accounts = store.list().map_err(|e| e.to_string())?;
    let (account, path) = account_for_remote(&accounts, &url).ok_or_else(|| {
        let host = parse_remote(&url).map(|(h, _)| h).unwrap_or(url.clone());
        format!("Für {host} ist kein Konto verbunden. Verbinde es unter „Dienste“.")
    })?;
    let token = store.token(account).map_err(|e| e.to_string())?;
    Ok((account.clone(), token, path))
}

/// Zugangsdaten für einen Push über HTTPS (oder strenges Loopback-HTTP); bei SSH greifen die Schlüssel des Nutzers.
pub(crate) fn https_auth(account: &Account, token: &str, url: &str) -> Option<GitAuth> {
    devwerft_core::forge::auth_for_url(account, token, url)
}

async fn with_remote_forge<T, F>(app: AppHandle, repo: String, work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&dyn Forge, &Account, &str) -> Result<T, ForgeError> + Send + 'static,
{
    let file = accounts_file(&app)?;
    blocking(move || {
        let (account, token, path) = remote_account(&file, &repo)?;
        let http = PoliteClient::default();
        let forge = client_for(&account, &token, &http).map_err(|e| e.to_string())?;
        work(forge.as_ref(), &account, &path).map_err(|e| e.to_string())
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct TriageReport {
    pub account: String,
    pub repo: String,
    pub items: Vec<TriageItem>,
    /// Kennt der Dienst Labels? Bei Bitbucket nicht, dann gibt es keine Vorschläge.
    pub labels: bool,
    /// Beim Dienst gibt es mehr offene Einträge, als geladen wurden.
    pub truncated: bool,
}

#[tauri::command]
pub async fn care_triage(
    app: AppHandle,
    repo: String,
    stale_days: u32,
) -> Result<TriageReport, String> {
    with_remote_forge(app, repo, move |forge, account, path| {
        let labels = forge.supports_labels();
        let list = forge.load_open_issues(path, LIST_LIMIT)?;
        let truncated = list.truncated;
        let mut items = triage(list.items, stale_days, now());
        if !labels {
            items.iter_mut().for_each(|i| i.suggested_labels.clear());
        }
        Ok(TriageReport {
            account: account.id.clone(),
            repo: path.to_string(),
            items,
            labels,
            truncated,
        })
    })
    .await
}

#[tauri::command]
pub async fn care_triage_label(
    app: AppHandle,
    repo: String,
    number: u64,
    is_pull_request: bool,
    labels: Vec<String>,
) -> Result<(), String> {
    with_remote_forge(app, repo, move |forge, _, path| {
        forge.add_labels(path, number, is_pull_request, &labels)
    })
    .await
}

#[tauri::command]
pub async fn care_triage_close(
    app: AppHandle,
    repo: String,
    number: u64,
    is_pull_request: bool,
    comment: String,
) -> Result<(), String> {
    with_remote_forge(app, repo, move |forge, _, path| {
        forge.close_with_comment(path, number, is_pull_request, &comment)
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct PublishOutcome {
    pub tag: String,
    pub branch: String,
    /// Adresse der Release-Seite beim Dienst, falls angelegt.
    pub release_url: Option<String>,
    /// Hinweis, wenn der Push klappte, die Release-Seite aber nicht.
    pub note: Option<String>,
}

/// Überträgt Branch und neuesten Versions-Tag zu `origin` und legt, wo der Dienst
/// es kann, eine Release-Seite mit dem Changelog-Abschnitt an.
#[tauri::command]
pub async fn care_release_publish(app: AppHandle, repo: String) -> Result<PublishOutcome, String> {
    let file = accounts_file(&app)?;
    blocking(move || {
        let git = Repo::open(&PathBuf::from(&repo)).map_err(|e| e.to_string())?;
        let info = git.info().map_err(|e| e.to_string())?;
        let branch = info
            .head_branch
            .ok_or_else(|| "Kein aktueller Branch (losgelöster HEAD).".to_string())?;
        let tag = latest_release_tag(&git)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Es gibt noch keinen Versions-Tag.".to_string())?;
        let url = git
            .remote_url("origin")
            .ok_or_else(|| "Das Repository hat kein Remote „origin“.".to_string())?;

        let account = remote_account(&file, &repo).ok();
        let auth = account
            .as_ref()
            .and_then(|(account, token, _)| https_auth(account, token, &url));
        push_release(
            &SystemGit,
            &info.root,
            "origin",
            &branch,
            &tag,
            auth.as_ref(),
        )?;

        let (release_url, note) = match account {
            None => (
                None,
                Some("Für eine Release-Seite verbinde das Konto unter „Dienste“.".to_string()),
            ),
            Some((account, token, path)) => {
                let changelog =
                    std::fs::read_to_string(info.root.join("CHANGELOG.md")).unwrap_or_default();
                let release = NewRelease {
                    tag: tag.clone(),
                    name: tag.clone(),
                    body: release_notes(&changelog, &tag).unwrap_or_default(),
                };
                let http = PoliteClient::default();
                let attempt = || {
                    client_for(&account, &token, &http)
                        .and_then(|f| f.create_release(&path, &release))
                };
                // Nach dem allerersten Push hält mancher Dienst (z. B. Gitea)
                // das Repository noch kurz für leer, daher ein zweiter Versuch.
                let result = match attempt() {
                    Err(ForgeError::Api { .. }) => {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        attempt()
                    }
                    other => other,
                };
                match result {
                    Ok(url) => (Some(url).filter(|u| !u.is_empty()), None),
                    Err(ForgeError::Unsupported(_)) => (
                        None,
                        Some("Dieser Dienst hat keine Release-Seiten, der Tag mit den Notizen genügt.".to_string()),
                    ),
                    Err(err) => (None, Some(format!("Die Release-Seite fehlt noch: {err}"))),
                }
            }
        };
        Ok::<_, String>(PublishOutcome {
            tag,
            branch,
            release_url,
            note,
        })
    })
    .await
}
