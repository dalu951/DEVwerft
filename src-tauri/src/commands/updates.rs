//! Automatische Updates über das Tauri-Updater-Plugin (ADR-0020).
//!
//! Der Updater ist nur in Release-Builds aktiv: Die Release-Pipeline trägt den
//! öffentlichen Schlüssel und die Adresse der `latest.json` in die Konfiguration
//! ein. Fehlt der Eintrag (Entwicklung, eigene Builds), meldet `updates_check`
//! einfach „nicht eingerichtet“ und die Oberfläche zeigt nichts an. Dasselbe gilt
//! für die Fassung aus dem Microsoft Store (ADR-0054).

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Config, Manager, Runtime, State};
use tauri_plugin_updater::{Error as UpdaterError, Update, UpdaterExt};

/// Ob dieser Build Updates suchen kann.
pub fn configured(config: &Config) -> bool {
    config
        .plugins
        .0
        .get("updater")
        .and_then(|value| value.get("pubkey"))
        .and_then(|key| key.as_str())
        .is_some_and(|key| !key.trim().is_empty())
}

/// Ob DEVwerft sich selbst aktualisiert. Aus dem Microsoft Store tut das Windows.
pub fn enabled(config: &Config) -> bool {
    configured(config) && !super::system::store_package()
}

#[derive(Default)]
pub struct Updates {
    pending: Mutex<Option<Update>>,
    progress: Mutex<Progress>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub installing: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AvailableUpdate {
    pub version: String,
    pub notes: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// `false` in Builds ohne Updater-Schlüssel.
    pub configured: bool,
    pub current: String,
    pub available: Option<AvailableUpdate>,
}

fn describe(update: &Update) -> AvailableUpdate {
    AvailableUpdate {
        version: update.version.clone(),
        notes: update
            .body
            .as_ref()
            .map(|body| body.trim().to_string())
            .filter(|body| !body.is_empty()),
        date: update.date.map(|date| date.date().to_string()),
    }
}

/// Übersetzt die Fehler, die bei einem manipulierten oder falsch signierten
/// Update auftreten, in eine verständliche Meldung. Es wird dann nichts installiert.
fn install_error(err: &UpdaterError) -> String {
    match err {
        UpdaterError::Minisign(_)
        | UpdaterError::Base64(_)
        | UpdaterError::SignatureUtf8(_)
        | UpdaterError::MissingSignedVersion => {
            "Die Signatur des Updates ist ungültig. Aus Sicherheitsgründen wurde nichts installiert."
                .into()
        }
        UpdaterError::SignedVersionMismatch { signed, announced } => format!(
            "Angekündigt war Version {announced}, signiert ist aber {signed}. \
             Aus Sicherheitsgründen wurde nichts installiert."
        ),
        other => format!("Update konnte nicht installiert werden: {other}"),
    }
}

#[tauri::command]
pub async fn updates_check<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, Updates>,
) -> Result<UpdateCheck, String> {
    let current = app.package_info().version.to_string();
    if !enabled(app.config()) {
        return Ok(UpdateCheck {
            configured: false,
            current,
            available: None,
        });
    }
    let updater = app
        .updater()
        .map_err(|err| format!("Updater nicht bereit: {err}"))?;
    let found = updater
        .check()
        .await
        .map_err(|err| format!("Suche nach Updates fehlgeschlagen: {err}"))?;
    let available = found.as_ref().map(describe);
    *state.pending.lock().map_err(|err| err.to_string())? = found;
    Ok(UpdateCheck {
        configured: true,
        current,
        available,
    })
}

#[tauri::command]
pub fn updates_progress(state: State<'_, Updates>) -> Result<Progress, String> {
    Ok(*state.progress.lock().map_err(|err| err.to_string())?)
}

/// Lädt das zuletzt gefundene Update, prüft die Signatur, installiert es und
/// startet DEVwerft neu. Unter Windows beendet der Installer die App selbst.
#[tauri::command]
pub async fn updates_install<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let state = app.state::<Updates>();
    let update = state
        .pending
        .lock()
        .map_err(|err| err.to_string())?
        .clone()
        .ok_or("Es wurde noch kein Update gefunden. Bitte erneut suchen.")?;
    *state.progress.lock().map_err(|err| err.to_string())? = Progress::default();

    let on_chunk = {
        let app = app.clone();
        move |chunk: usize, total: Option<u64>| {
            if let Ok(mut progress) = app.state::<Updates>().progress.lock() {
                progress.downloaded += chunk as u64;
                progress.total = total;
            }
        }
    };
    let on_done = {
        let app = app.clone();
        move || {
            if let Ok(mut progress) = app.state::<Updates>().progress.lock() {
                progress.installing = true;
            }
        }
    };
    update
        .download_and_install(on_chunk, on_done)
        .await
        .map_err(|err| install_error(&err))?;
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with(plugins: serde_json::Value) -> Config {
        let mut config: Config = serde_json::from_value(serde_json::json!({
            "identifier": "dev.devwerft.test"
        }))
        .unwrap();
        config.plugins = serde_json::from_value(plugins).unwrap();
        config
    }

    #[test]
    fn ohne_updater_eintrag_nicht_eingerichtet() {
        assert!(!configured(&config_with(serde_json::json!({}))));
    }

    #[test]
    fn leerer_schluessel_zaehlt_nicht() {
        let config = config_with(serde_json::json!({ "updater": { "pubkey": "  " } }));
        assert!(!configured(&config));
    }

    #[test]
    fn mit_schluessel_eingerichtet() {
        let config = config_with(serde_json::json!({
            "updater": { "pubkey": "abc", "endpoints": ["https://example.org/latest.json"] }
        }));
        assert!(configured(&config));
    }

    #[test]
    fn falsche_signatur_wird_verstaendlich_gemeldet() {
        let text = install_error(&UpdaterError::SignedVersionMismatch {
            signed: "0.1.0".into(),
            announced: "0.2.0".into(),
        });
        assert!(text.contains("Angekündigt war Version 0.2.0, signiert ist aber 0.1.0"));
        assert!(install_error(&UpdaterError::MissingSignedVersion).contains("Signatur"));
        assert!(install_error(&UpdaterError::DebInstallFailed).starts_with("Update konnte nicht"));
    }

    #[test]
    fn mitgelieferte_konfiguration_hat_keinen_updater() {
        // Der Schlüssel kommt nur in der Release-Pipeline dazu, nie ins Repo.
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        assert!(config.pointer("/plugins/updater").is_none());
    }
}
