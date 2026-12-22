//! Verbundene Konten. Metadaten liegen als JSON-Datei im App-Ordner, Tokens
//! ausschließlich im Secret-Store (Schlüsselbund des Betriebssystems).

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::client::{client_for, default_host};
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
        username: Option<String>,
        token: &str,
        http: &H,
    ) -> Result<AddedAccount, ForgeError> {
        let clean = |v: Option<String>| {
            v.map(|b| b.trim().trim_end_matches('/').to_string())
                .filter(|b| !b.is_empty())
        };
        let mut probe = Account::new(kind, clean(base_url), "pruefung");
        probe.username = clean(username);
        let user = client_for(&probe, token.trim(), http)?.current_user()?;
        let account = Account {
            id: account_id(&probe, &user.login),
            ..probe
        };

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
        .unwrap_or_else(|| default_host(account.kind).to_string());
    format!("{host}/{login}")
}

fn secret_key(id: &str) -> String {
    format!("forge-token:{id}")
}

/// Erwarteter Hostname eines Kontos (aus `base_url` oder Standard-Host des Dienstes).
pub fn account_host(account: &Account) -> Option<String> {
    match account
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(base) => {
            if base.contains("://") {
                crate::url::url_host_strict(base)
            } else {
                crate::url::url_host_strict(&format!("https://{base}"))
            }
        }
        None => Some(default_host(account.kind).to_ascii_lowercase()),
    }
}

/// Einheitliche Anmeldenamen-Extraktion für Git-Authentifizierung.
pub fn account_login(account: &Account) -> &str {
    account
        .username
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| account.id.rsplit('/').next().unwrap_or_default())
}

/// Prüft, ob eine HTTP(S)-Adresse zum Host des Kontos passt (Userinfo `@` verboten).
pub fn url_matches_account(account: &Account, url: &str) -> bool {
    let Some(expected) = account_host(account) else {
        return false;
    };
    crate::url::url_host_strict(url).as_deref() == Some(expected.as_str())
}

/// Liefert `GitAuth` nur für HTTPS oder strenges Loopback-HTTP **und** nur wenn
/// der URL-Host exakt zum Konto passt.
pub fn auth_for_url(account: &Account, token: &str, url: &str) -> Option<crate::care::GitAuth> {
    crate::url::validate_http_url(url, false, true).ok()?;
    if !url_matches_account(account, url) {
        return None;
    }
    Some(crate::care::GitAuth::for_account(
        account.kind,
        account_login(account),
        token,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gibt_token_nur_fuer_passenden_https_host_oder_loopback_heraus() {
        let gh = Account::new(ForgeKind::GitHub, None, "github.com/dalu").with_username("dalu");
        assert!(auth_for_url(&gh, "tok", "https://github.com/dalu/repo.git").is_some());
        assert!(auth_for_url(&gh, "tok", "https://evil.example/dalu/repo.git").is_none());
        assert!(auth_for_url(&gh, "tok", "http://github.com/dalu/repo.git").is_none());
        assert!(auth_for_url(&gh, "tok", "https://github.com@evil.example/r.git").is_none());
        assert!(auth_for_url(&gh, "tok", "ssh://git@github.com/dalu/repo.git").is_none());

        let local = Account::new(
            ForgeKind::Gitea,
            Some("http://127.0.0.1:3000".into()),
            "127.0.0.1:3000/alice",
        );
        let auth = auth_for_url(&local, "tok", "http://127.0.0.1:3000/alice/app.git").unwrap();
        assert_eq!(auth.username, "alice");
        assert!(auth_for_url(&local, "tok", "http://127.0.0.1@evil.example/app.git").is_none());
    }
}
