//! Befehle für Git-Dienste. Tokens liegen im Schlüsselbund des Betriebssystems,
//! die Kontoliste als JSON im App-Konfigurationsordner.

use std::path::PathBuf;

use devwerft_core::forge::{
    Account, AccountStore, AddedAccount, ForgeError, ForgeKind, ForgeRepo, Issue, LIST_LIMIT,
    Listing, MAX_LIST_LIMIT, MergeMethod, NewIssue, NewPullRequest, PoliteClient, PrState,
    PullRequest, PullRequestDetail, SecretStore, client_for,
};
use devwerft_core::git::clone_repo;
use devwerft_core::project::ProjectEntry;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::projects::registry;

const KEYRING_SERVICE: &str = "dev.devwerft.app";

pub(crate) struct Keyring;

impl Keyring {
    fn entry(key: &str) -> Result<keyring::Entry, ForgeError> {
        keyring::Entry::new(KEYRING_SERVICE, key).map_err(keyring_error)
    }
}

fn keyring_error(err: keyring::Error) -> ForgeError {
    ForgeError::Keychain(err.to_string())
}

impl SecretStore for Keyring {
    fn get(&self, key: &str) -> Result<Option<String>, ForgeError> {
        match Self::entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(keyring_error(err)),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), ForgeError> {
        Self::entry(key)?.set_password(value).map_err(keyring_error)
    }

    fn delete(&self, key: &str) -> Result<(), ForgeError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(keyring_error(err)),
        }
    }
}

pub(crate) fn accounts_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("accounts.json"))
        .map_err(|err| err.to_string())
}

/// Öffnet den Adapter eines gespeicherten Kontos und führt `work` aus.
async fn with_forge<T, F>(app: AppHandle, account_id: String, work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&dyn devwerft_core::forge::Forge) -> Result<T, ForgeError> + Send + 'static,
{
    let file = accounts_file(&app)?;
    blocking(move || {
        let store = AccountStore::new(&file, &Keyring);
        let account = store.find(&account_id)?;
        let token = store.token(&account)?;
        let http = PoliteClient::default();
        let forge = client_for(&account, &token, &http)?;
        work(forge.as_ref())
    })
    .await
}

#[tauri::command]
pub async fn forge_accounts(app: AppHandle) -> Result<Vec<Account>, String> {
    let file = accounts_file(&app)?;
    blocking(move || AccountStore::new(&file, &Keyring).list()).await
}

#[tauri::command]
pub async fn forge_add_account(
    app: AppHandle,
    kind: ForgeKind,
    base_url: Option<String>,
    username: Option<String>,
    token: String,
) -> Result<AddedAccount, String> {
    let file = accounts_file(&app)?;
    blocking(move || {
        AccountStore::new(&file, &Keyring).add(
            kind,
            base_url,
            username,
            &token,
            &PoliteClient::default(),
        )
    })
    .await
}

#[tauri::command]
pub async fn forge_remove_account(app: AppHandle, id: String) -> Result<(), String> {
    let file = accounts_file(&app)?;
    blocking(move || AccountStore::new(&file, &Keyring).remove(&id)).await
}

/// Wie viele Einträge die Oberfläche haben möchte, in erlaubten Grenzen.
fn list_limit(wanted: Option<usize>) -> usize {
    wanted.unwrap_or(LIST_LIMIT).clamp(1, MAX_LIST_LIMIT)
}

#[tauri::command]
pub async fn forge_repos(
    app: AppHandle,
    account_id: String,
    limit: Option<usize>,
) -> Result<Listing<ForgeRepo>, String> {
    with_forge(app, account_id, move |forge| {
        forge.load_repos(list_limit(limit))
    })
    .await
}

#[tauri::command]
pub async fn forge_pull_requests(
    app: AppHandle,
    account_id: String,
    repo: String,
    state: PrState,
    limit: Option<usize>,
) -> Result<Listing<PullRequest>, String> {
    with_forge(app, account_id, move |forge| {
        forge.load_pull_requests(&repo, state, list_limit(limit))
    })
    .await
}

#[tauri::command]
pub async fn forge_create_pull_request(
    app: AppHandle,
    account_id: String,
    repo: String,
    pr: NewPullRequest,
) -> Result<PullRequest, String> {
    with_forge(app, account_id, move |forge| {
        forge.create_pull_request(&repo, &pr)
    })
    .await
}

#[tauri::command]
pub async fn forge_pr_detail(
    app: AppHandle,
    account_id: String,
    repo: String,
    number: u64,
) -> Result<PullRequestDetail, String> {
    with_forge(app, account_id, move |forge| {
        forge.get_pull_request_detail(&repo, number)
    })
    .await
}

#[tauri::command]
pub async fn forge_pr_comment(
    app: AppHandle,
    account_id: String,
    repo: String,
    number: u64,
    body: String,
) -> Result<(), String> {
    with_forge(app, account_id, move |forge| {
        forge.comment_on_pull_request(&repo, number, &body)
    })
    .await
}

#[tauri::command]
pub async fn forge_pr_merge(
    app: AppHandle,
    account_id: String,
    repo: String,
    number: u64,
    method: MergeMethod,
) -> Result<(), String> {
    with_forge(app, account_id, move |forge| {
        forge.merge_pull_request(&repo, number, method)
    })
    .await
}

#[tauri::command]
pub async fn forge_issues(
    app: AppHandle,
    account_id: String,
    repo: String,
    limit: Option<usize>,
) -> Result<Listing<Issue>, String> {
    with_forge(app, account_id, move |forge| {
        let mut list = forge.load_open_issues(&repo, list_limit(limit))?;
        list.items.retain(|i| !i.is_pull_request);
        Ok(list)
    })
    .await
}

#[tauri::command]
pub async fn forge_create_issue(
    app: AppHandle,
    account_id: String,
    repo: String,
    title: String,
    body: String,
    labels: Vec<String>,
) -> Result<Issue, String> {
    with_forge(app, account_id, move |forge| {
        forge.create_issue(
            &repo,
            &NewIssue {
                title,
                body,
                labels,
            },
        )
    })
    .await
}

#[tauri::command]
pub async fn forge_clone_repo(
    app: AppHandle,
    account_id: String,
    clone_url: String,
    destination: String,
    register_project: bool,
) -> Result<Option<ProjectEntry>, String> {
    let file = accounts_file(&app)?;
    let reg = registry(&app)?;
    blocking(move || {
        let store = AccountStore::new(&file, &Keyring);
        let account = store.find(&account_id).map_err(|e| e.to_string())?;
        let token = store.token(&account).map_err(|e| e.to_string())?;
        let trimmed = clone_url.trim();
        let lower = trimmed.to_ascii_lowercase();
        let auth = if lower.starts_with("https://") || lower.starts_with("http://") {
            let Some(auth) = devwerft_core::forge::auth_for_url(&account, &token, trimmed) else {
                return Err(
                    "Die Klon-Adresse passt nicht zum Host des gewählten Kontos oder nutzt unverschlüsseltes HTTP."
                        .into(),
                );
            };
            Some(auth)
        } else {
            None
        };
        let dest = PathBuf::from(&destination);
        clone_repo(trimmed, &dest, auth.as_ref()).map_err(|e| e.to_string())?;
        if register_project {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or_default();
            let entry = reg.add(&dest, None, now).map_err(|e| e.to_string())?;
            Ok::<_, String>(Some(entry))
        } else {
            Ok::<_, String>(None)
        }
    })
    .await
}

// Unter Linux fehlt in der CI ein Schlüsselbunddienst; Windows und macOS bringen ihn mit.
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;

    #[test]
    fn schluesselbund_des_systems_speichert_liest_und_loescht() {
        let key = format!("test-{}", std::process::id());
        assert_eq!(Keyring.get(&key).unwrap(), None);
        Keyring.set(&key, "gehéim").unwrap();
        assert_eq!(Keyring.get(&key).unwrap().as_deref(), Some("gehéim"));
        Keyring.set(&key, "neu").unwrap();
        assert_eq!(Keyring.get(&key).unwrap().as_deref(), Some("neu"));
        Keyring.delete(&key).unwrap();
        assert_eq!(Keyring.get(&key).unwrap(), None);
        // Zweimal löschen ist kein Fehler.
        Keyring.delete(&key).unwrap();
    }
}
