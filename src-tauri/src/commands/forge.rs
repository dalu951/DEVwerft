//! Befehle für Git-Dienste. Tokens liegen im Schlüsselbund des Betriebssystems,
//! die Kontoliste als JSON im App-Konfigurationsordner.

use std::path::PathBuf;

use devwerft_core::forge::{
    Account, AccountStore, AddedAccount, ForgeError, ForgeKind, ForgeRepo, NewPullRequest, PrState,
    PullRequest, SecretStore, UreqClient, client_for,
};
use tauri::{AppHandle, Manager};

use super::blocking;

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
        let http = UreqClient::default();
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
            &UreqClient::default(),
        )
    })
    .await
}

#[tauri::command]
pub async fn forge_remove_account(app: AppHandle, id: String) -> Result<(), String> {
    let file = accounts_file(&app)?;
    blocking(move || AccountStore::new(&file, &Keyring).remove(&id)).await
}

#[tauri::command]
pub async fn forge_repos(app: AppHandle, account_id: String) -> Result<Vec<ForgeRepo>, String> {
    with_forge(app, account_id, |forge| forge.list_repos()).await
}

#[tauri::command]
pub async fn forge_pull_requests(
    app: AppHandle,
    account_id: String,
    repo: String,
    state: PrState,
) -> Result<Vec<PullRequest>, String> {
    with_forge(app, account_id, move |forge| {
        forge.list_pull_requests(&repo, state)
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
