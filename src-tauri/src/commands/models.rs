//! Befehle für Modell-Backends. Profile liegen als JSON im App-Ordner, die
//! Zugangsschlüssel im Schlüsselbund. Devwerft speichert keine Eingaben oder
//! Antworten der Modelle.

use std::path::PathBuf;

use devwerft_core::forge::UreqClient;
use devwerft_core::harness::HarnessKind;
use devwerft_core::models::{
    ApiKind, HarnessEnv, ModelError, ModelProfile, ModelSettings, ModelStore, NewProfile,
    ProbeResult, Usage, keyless, probe, usage,
};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::forge::Keyring;

pub fn models_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("models.json"))
        .map_err(|err| err.to_string())
}

/// Umgebung für eine Sitzung (für `session_start`).
pub fn session_env(app: &AppHandle, harness: HarnessKind) -> Result<Option<HarnessEnv>, String> {
    let file = models_file(app)?;
    ModelStore::new(&file, &Keyring)
        .session_env(harness)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn models_settings(app: AppHandle) -> Result<ModelSettings, String> {
    let file = models_file(&app)?;
    blocking(move || ModelStore::new(&file, &Keyring).load()).await
}

#[tauri::command]
pub async fn models_save(
    app: AppHandle,
    profile: NewProfile,
    key: Option<String>,
) -> Result<ModelProfile, String> {
    let file = models_file(&app)?;
    blocking(move || ModelStore::new(&file, &Keyring).save_profile(&profile, key.as_deref())).await
}

#[tauri::command]
pub async fn models_remove(app: AppHandle, id: String) -> Result<(), String> {
    let file = models_file(&app)?;
    blocking(move || ModelStore::new(&file, &Keyring).remove(&id)).await
}

#[tauri::command]
pub async fn models_use_for(
    app: AppHandle,
    harness: HarnessKind,
    id: Option<String>,
) -> Result<(), String> {
    let file = models_file(&app)?;
    blocking(move || ModelStore::new(&file, &Keyring).use_for(harness, id.as_deref())).await
}

/// Prüft Adresse und Schlüssel. Ohne neuen Schlüssel wird der gespeicherte
/// Schlüssel des Profils `id` genutzt.
#[tauri::command]
pub async fn models_probe(
    app: AppHandle,
    api: ApiKind,
    base_url: String,
    key: Option<String>,
    id: Option<String>,
) -> Result<ProbeResult, String> {
    let file = models_file(&app)?;
    blocking(move || {
        let key = resolve_key(&file, &base_url, key, id)?;
        probe(&UreqClient::default(), api, &base_url, &key)
    })
    .await
}

#[tauri::command]
pub async fn models_usage(app: AppHandle, id: String) -> Result<Option<Usage>, String> {
    let file = models_file(&app)?;
    blocking(move || {
        let store = ModelStore::new(&file, &Keyring);
        let profile = store.profile(&id)?;
        let key = store.key(&profile)?;
        usage(&UreqClient::default(), profile.api, &profile.base_url, &key)
    })
    .await
}

fn resolve_key(
    file: &std::path::Path,
    base_url: &str,
    key: Option<String>,
    id: Option<String>,
) -> Result<String, ModelError> {
    if let Some(key) = key.filter(|k| !k.trim().is_empty()) {
        return Ok(key.trim().to_string());
    }
    let Some(id) = id else {
        return keyless(base_url)
            .map(String::from)
            .ok_or_else(|| ModelError::Invalid("Bitte den Zugangsschlüssel angeben.".into()));
    };
    let store = ModelStore::new(file, &Keyring);
    store.key(&store.profile(&id)?)
}

/// Modell, das ein Harness über ein eigenes Profil nutzt (für den Verbrauch).
/// `None`: das Harness nutzt seine eigene Anmeldung und sein Standardmodell.
pub fn model_name(app: &AppHandle, harness: HarnessKind) -> Option<String> {
    let file = models_file(app).ok()?;
    let settings = ModelStore::new(&file, &Keyring).load().ok()?;
    let id = settings.use_for.get(&harness)?;
    settings
        .profiles
        .iter()
        .find(|p| &p.id == id)
        .map(|p| p.model.clone())
}
