//! Befehle für Modell-Backends. Profile liegen als JSON im App-Ordner, die
//! Zugangsschlüssel im Schlüsselbund. Devwerft speichert keine Eingaben oder
//! Antworten der Modelle.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use devwerft_core::diagnostics;
use devwerft_core::forge::UreqClient;
use devwerft_core::harness::HarnessKind;
use devwerft_core::logins::{self, Watch};
use devwerft_core::models::{
    ApiKind, CheckEvent, HarnessEnv, ModelCheck, ModelError, ModelProfile, ModelSettings,
    ModelStore, NewProfile, ProbeResult, Usage, check, keyless, normalize_base_url, probe,
    sees_images, usage,
};
use devwerft_core::url::same_origin;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use super::blocking;
use super::forge::Keyring;
use super::local_models::LocalSetup;

pub fn models_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("models.json"))
        .map_err(|err| err.to_string())
}

/// Umgebung, mit der ein Agent in `workdir` startet. Jeder Startweg sagt mit
/// `watch`, ob ein Mensch ihn angestoßen hat: Manche Abos erlauben nichts
/// anderes, dann springt das dafür gewählte Modell ein (ADR-0081).
pub fn session_env(
    app: &AppHandle,
    harness: HarnessKind,
    workdir: &Path,
    watch: Watch,
) -> Result<HarnessEnv, String> {
    let file = models_file(app)?;
    let store = ModelStore::new(&file, &Keyring);
    let settings = store.load().map_err(|err| err.to_string())?;
    let route = super::logins::look(app, Some(workdir), |look| {
        logins::route(&settings, harness, watch, look)
    })?;
    let Some(id) = route.map_err(|barred| barred.to_string())? else {
        return Ok(HarnessEnv::default());
    };
    let env = store
        .profile_env(harness, &id)
        .map_err(|err| err.to_string())?;
    wake(app, &store, &id)?;
    Ok(env)
}

/// Startet die Laufzeit eines lokal eingerichteten Modells, falls nötig.
pub fn wake(app: &AppHandle, store: &ModelStore<'_, Keyring>, id: &str) -> Result<(), String> {
    let profile = store.profile(id).map_err(|err| err.to_string())?;
    super::local_models::wake(app, &profile.base_url)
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

/// Womit der Agent arbeitet, wenn seine Anmeldung nur Läufe unter Aufsicht
/// erlaubt (ADR-0081). `None`: dann startet er ohne den Menschen nicht.
#[tauri::command]
pub async fn models_use_alone(
    app: AppHandle,
    harness: HarnessKind,
    id: Option<String>,
) -> Result<(), String> {
    let file = models_file(&app)?;
    let handle = app.clone();
    blocking(move || ModelStore::new(&file, &Keyring).use_alone(harness, id.as_deref())).await?;
    super::inbox::poke(&handle);
    Ok(())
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
        super::local_models::wake(&app, &base_url)?;
        resolve_key(&file, &base_url, key, id)
            .and_then(|key| probe(&UreqClient::no_redirects(), api, &base_url, &key))
            .map_err(|err| err.to_string())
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
        usage(
            &UreqClient::no_redirects(),
            profile.api,
            &profile.base_url,
            &key,
        )
    })
    .await
}

/// Höchstens eine Probe gleichzeitig, sonst verfälschen sie einander das Tempo.
#[derive(Default)]
pub struct ModelChecks {
    /// Profil und Schalter zum Anhalten.
    running: Mutex<Option<(String, Arc<AtomicBool>)>>,
}

impl ModelChecks {
    pub fn is_running(&self) -> bool {
        self.running.lock().is_ok_and(|running| running.is_some())
    }

    /// Reserviert die Probe für `id` und lässt sie ohne die Oberfläche laufen.
    async fn run<T: Send + 'static>(
        &self,
        app: AppHandle,
        id: String,
        work: impl FnOnce(
            &ModelStore<'_, Keyring>,
            &ModelProfile,
            &str,
            &Arc<AtomicBool>,
        ) -> Result<T, ModelError>
        + Send
        + 'static,
    ) -> Result<T, String> {
        let file = models_file(&app)?;
        if app.state::<LocalSetup>().is_running() {
            return Err("Es wird gerade ein lokales Modell eingerichtet.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut running = self.running.lock().map_err(|e| e.to_string())?;
            if running.is_some() {
                return Err("Es wird schon ein Modell geprüft.".into());
            }
            *running = Some((id.clone(), Arc::clone(&stop)));
        }
        let result = blocking(move || {
            let store = ModelStore::new(&file, &Keyring);
            wake(&app, &store, &id)?;
            let text = |err: ModelError| err.to_string();
            let profile = store.profile(&id).map_err(text)?;
            let key = store.key(&profile).map_err(text)?;
            work(&store, &profile, &key, &stop).map_err(text)
        })
        .await;
        if let Ok(mut running) = self.running.lock() {
            *running = None;
        }
        result
    }
}

/// Fragt mit einem festen Beispielbild nach und hält die Antwort am Profil fest.
pub(super) fn look(
    store: &ModelStore<'_, Keyring>,
    profile: &ModelProfile,
    key: &str,
    stop: &Arc<AtomicBool>,
) -> Result<Option<bool>, ModelError> {
    let seen = sees_images(
        profile.api,
        &profile.base_url,
        key,
        &profile.model,
        Arc::clone(stop),
    )?;
    if let Some(seen) = seen {
        store.save_images(profile, seen)?;
    }
    Ok(seen)
}

/// Prüft ein gespeichertes Modell mit festem Beispieltext (ADR-0057) und hält
/// das Ergebnis am Profil fest.
#[tauri::command]
pub async fn models_check(
    app: AppHandle,
    id: String,
    on_event: Channel<CheckEvent>,
    checks: State<'_, ModelChecks>,
) -> Result<ModelCheck, String> {
    checks
        .run(app, id, move |store, profile, key, stop| {
            let result = check(
                &UreqClient::no_redirects(),
                profile.api,
                &profile.base_url,
                key,
                &profile.model,
                Arc::clone(stop),
                &mut |event| {
                    let _ = on_event.send(event);
                },
            )?;
            store.save_check(profile, result.clone())?;
            // Bilder sind eine Zugabe: Das Ergebnis steht schon.
            if let Err(err) = look(store, profile, key, stop)
                && err != ModelError::Stopped
            {
                diagnostics::fault("Bilder nicht geprüft", err);
            }
            Ok(result)
        })
        .await
}

/// Prüft nur, ob das Modell Bilder versteht (ADR-0065). Dauert meist Sekunden.
#[tauri::command]
pub async fn models_check_images(
    app: AppHandle,
    id: String,
    checks: State<'_, ModelChecks>,
) -> Result<Option<bool>, String> {
    checks.run(app, id, look).await
}

/// Profil, das gerade geprüft wird.
#[tauri::command]
pub fn models_check_running(checks: State<'_, ModelChecks>) -> Option<String> {
    let running = checks.running.lock().ok()?;
    running.as_ref().map(|(id, _)| id.clone())
}

#[tauri::command]
pub fn models_check_stop(checks: State<'_, ModelChecks>) -> Result<(), String> {
    if let Some((_, stop)) = checks.running.lock().map_err(|e| e.to_string())?.as_ref() {
        stop.store(true, Ordering::Relaxed);
    }
    Ok(())
}

fn verify_probe_origin(requested: &str, saved: &str) -> Result<(), ModelError> {
    let requested = normalize_base_url(requested)?;
    let saved = normalize_base_url(saved)?;
    if !same_origin(&requested, &saved) {
        return Err(ModelError::Invalid(
            "Der gespeicherte Zugangsschlüssel gilt nur für die gespeicherte Adresse.".into(),
        ));
    }
    Ok(())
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
    let profile = store.profile(&id)?;
    verify_probe_origin(base_url, &profile.base_url)?;
    store.key(&profile)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gespeicherter_schluessel_nur_fuer_dieselbe_origin() {
        assert!(
            verify_probe_origin("https://api.example.org/v2", "https://api.example.org/v1").is_ok()
        );
        assert!(
            verify_probe_origin(
                "HTTPS://API.EXAMPLE.ORG:443/v1/",
                "https://api.example.org/v1"
            )
            .is_ok()
        );
        assert!(
            verify_probe_origin("https://evil.example.org/v1", "https://api.example.org/v1")
                .is_err()
        );
        assert!(
            verify_probe_origin(
                "https://api.example.org:8443/v1",
                "https://api.example.org/v1"
            )
            .is_err()
        );
        assert!(
            verify_probe_origin("http://127.0.0.1:8000/v1", "https://127.0.0.1:8000/v1").is_err()
        );
    }
}
