//! Verbundene Konten. Metadaten liegen als JSON-Datei im App-Ordner, Tokens
//! ausschließlich im Secret-Store (Schlüsselbund des Betriebssystems).

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::client::client_for;
use super::error::ForgeError;
use super::http::HttpClient;
use super::types::{Account, ForgeKind, ForgeUser};

/// Ablage für Geheimnisse, z. B. der Schlüsselbund.
pub trait SecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, ForgeError>;
    fn set(&self, key: &str, value: &str) -> Result<(), ForgeError>;
    fn delete(&self, key: &str) -> Result<(), ForgeError>;
}

#[derive(Debug, Clone, Serialize)]
pub struct AddedAccount {
    pub account: Account,
    pub user: ForgeUser,
}

pub struct AccountStore<'a, S: SecretStore> {
    file: PathBuf,
    secrets: &'a S,
}

impl<'a, S: SecretStore> AccountStore<'a, S> {
    pub fn new(file: &Path, secrets: &'a S) -> Self {
        Self {
            file: file.to_path_buf(),
            secrets,
        }
    }

    pub fn list(&self) -> Result<Vec<Account>, ForgeError> {
        match fs::read_to_string(&self.file) {
            Ok(text) => serde_json::from_str(&text)
                .map_err(|e| ForgeError::InvalidConfig(format!("Kontodatei beschädigt: {e}"))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(err) => Err(ForgeError::InvalidConfig(err.to_string())),
        }
    }

    /// Prüft das Token beim Dienst und speichert das Konto erst danach.
    pub fn add<H: HttpClient>(
        &self,
        kind: ForgeKind,
        base_url: Option<String>,
        token: &str,
        http: &H,
    ) -> Result<AddedAccount, ForgeError> {
        let base_url = base_url
            .map(|b| b.trim().trim_end_matches('/').to_string())
            .filter(|b| !b.is_empty());
        let probe = Account::new(kind, base_url.clone(), "pruefung");
        let user = client_for(&probe, token.trim(), http)?.current_user()?;
        let account = Account::new(kind, base_url, &account_id(&probe, &user.login));

        self.secrets.set(&secret_key(&account.id), token.trim())?;
        let mut accounts: Vec<_> = self
            .list()?
            .into_iter()
            .filter(|a| a.id != account.id)
            .collect();
        accounts.push(account.clone());
        self.save(&accounts)?;
        Ok(AddedAccount { account, user })
    }

    pub fn remove(&self, id: &str) -> Result<(), ForgeError> {
        let accounts: Vec<_> = self.list()?.into_iter().filter(|a| a.id != id).collect();
        self.save(&accounts)?;
        self.secrets.delete(&secret_key(id))
    }

    pub fn token(&self, account: &Account) -> Result<String, ForgeError> {
        self.secrets
            .get(&secret_key(&account.id))?
            .ok_or_else(|| ForgeError::InvalidConfig(format!("Kein Token für {}", account.id)))
    }

    pub fn find(&self, id: &str) -> Result<Account, ForgeError> {
        self.list()?
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| ForgeError::InvalidConfig(format!("Konto nicht gefunden: {id}")))
    }

    fn save(&self, accounts: &[Account]) -> Result<(), ForgeError> {
        let io = |e: std::io::Error| ForgeError::InvalidConfig(e.to_string());
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        let text = serde_json::to_string_pretty(accounts)
            .map_err(|e| ForgeError::InvalidConfig(e.to_string()))?;
        fs::write(&self.file, text).map_err(io)
    }
}

fn account_id(account: &Account, login: &str) -> String {
    let host = account
        .base_url
        .as_deref()
        .map(|b| b.split("://").nth(1).unwrap_or(b).to_string())
        .unwrap_or_else(|| "github.com".to_string());
    format!("{host}/{login}")
}

fn secret_key(id: &str) -> String {
    format!("forge-token:{id}")
}
