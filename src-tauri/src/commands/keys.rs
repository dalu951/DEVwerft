//! Zugangsschlüssel eines Produkts eintragen und löschen (ADR-0129). Werte gehen
//! nur in eine Richtung: von der Eingabe in den Schlüsselbund und von dort ans
//! laufende Produkt, nie zurück in die Oberfläche.

use std::path::{Path, PathBuf};

use devwerft_core::journey::{KeyStore, Need, ProductEnv, ProductKey};
use tauri::{AppHandle, Manager};

use super::blocking;
use super::forge::Keyring;
use super::journey::{self, JourneyView};

pub fn store(app: &AppHandle) -> Result<KeyStore<'static, Keyring>, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    Ok(KeyStore::new(&dir.join("produktschluessel.json"), &Keyring))
}

/// Was der Mensch zu seinem Produkt sieht. Ohne Werte.
pub fn list(app: &AppHandle, project: &Path) -> Vec<ProductKey> {
    store(app).map_or_else(|_| Vec::new(), |store| store.list(project))
}

/// Umgebungsvariablen für das laufende Produkt.
pub fn env(app: &AppHandle, project: &Path) -> Result<ProductEnv, String> {
    store(app)?.env(project).map_err(|e| e.to_string())
}

/// Hält einen Text für den Agenten auf, in dem ein eingetragener Schlüssel steht.
pub fn refuse(app: &AppHandle, project: &Path, text: &str) -> Result<(), String> {
    store(app)?.refuse(project, text).map_err(|e| e.to_string())
}

/// Hält der Weg nur noch wegen der Schlüssel, geht es weiter, sobald keiner
/// mehr offen ist.
fn after(app: &AppHandle, project: &Path) -> Result<Option<JourneyView>, String> {
    let view = journey::shown(app, project)?;
    let waits = view.as_ref().is_some_and(|v| {
        matches!(v.journey.needs(), Some(Need::Keys { .. })) && !v.keys.iter().any(ProductKey::open)
    });
    if !waits {
        return Ok(view);
    }
    journey::go_on(app, project)?;
    journey::shown(app, project)
}

#[tauri::command]
pub async fn journey_key_set(
    app: AppHandle,
    project: PathBuf,
    name: String,
    value: String,
) -> Result<Option<JourneyView>, String> {
    blocking(move || {
        store(&app)?
            .put(&project, &name, &value)
            .map_err(|e| e.to_string())?;
        after(&app, &project)
    })
    .await
}

#[tauri::command]
pub async fn journey_key_forget(
    app: AppHandle,
    project: PathBuf,
    name: String,
) -> Result<Option<JourneyView>, String> {
    blocking(move || {
        store(&app)?
            .forget(&project, &name)
            .map_err(|e| e.to_string())?;
        after(&app, &project)
    })
    .await
}

/// Ohne die fehlenden Schlüssel weitermachen.
#[tauri::command]
pub async fn journey_keys_later(
    app: AppHandle,
    project: PathBuf,
) -> Result<Option<JourneyView>, String> {
    blocking(move || {
        store(&app)?.postpone(&project).map_err(|e| e.to_string())?;
        after(&app, &project)
    })
    .await
}
