//! Angefangenes aus Baukästen übernehmen (ADR-0127).

use std::path::{Path, PathBuf};

use devwerft_core::care::GitAuth;
use devwerft_core::forge::{AccountStore, auth_for_url};
use devwerft_core::takeover::{Found, Source, bring, taken};
use serde::Serialize;
use tauri::AppHandle;

use super::blocking;
use super::forge::{Keyring, accounts_file};

#[derive(Debug, Clone, Serialize)]
pub struct Brought {
    pub path: PathBuf,
    pub found: Found,
}

/// Legt unter `parent/name` eine eigene Kopie an und sagt, was es ist.
#[tauri::command]
pub async fn takeover_bring(
    app: AppHandle,
    source: Source,
    parent: PathBuf,
    name: String,
) -> Result<Brought, String> {
    let accounts = accounts_file(&app)?;
    blocking(move || {
        let auth = match &source {
            Source::Git { url } => account_for(&accounts, url.trim()),
            _ => None,
        };
        let path = bring(&source, &parent, &name, auth.as_ref()).map_err(|e| e.to_string())?;
        let found = taken(&path).unwrap_or_default();
        Ok::<_, String>(Brought { path, found })
    })
    .await
}

/// Ist dieses Projekt übernommen, aber noch nicht begonnen?
#[tauri::command]
pub async fn takeover_look(project: PathBuf) -> Result<Option<Found>, String> {
    blocking(move || Ok::<_, String>(taken(&project))).await
}

/// Das verbundene Konto zu dieser Adresse. Ohne Konto fragt Git selbst nach
/// nichts und holt nur, was offen ist oder wofür der Rechner eine Anmeldung hat.
fn account_for(file: &Path, url: &str) -> Option<GitAuth> {
    let store = AccountStore::new(file, &Keyring);
    store.list().ok()?.iter().find_map(|account| {
        // Erst die Adresse, dann der Schlüsselbund.
        auth_for_url(account, "", url)?;
        auth_for_url(account, &store.token(account).ok()?, url)
    })
}
