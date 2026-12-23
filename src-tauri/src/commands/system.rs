//! Was das Betriebssystem je nach Installationsweg anders macht (ADR-0054).
//!
//! Aus dem Microsoft Store läuft DEVwerft als Paket. Dort hat jede Fassung einen
//! eigenen Ordner, deshalb trägt Windows den Autostart selbst ein, und Meldungen
//! brauchen die Kennung des Pakets. Überall sonst gelten die Tauri-Plugins.

use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

/// Ob diese Installation aus einem Windows-Paket (Microsoft Store) läuft.
pub fn store_package() -> bool {
    #[cfg(windows)]
    return store::app_id().is_some();
    #[cfg(not(windows))]
    false
}

/// Startet DEVwerft mit dem Rechner?
pub fn autostart(app: &AppHandle) -> bool {
    #[cfg(windows)]
    if store_package() {
        return store::autostart().unwrap_or(false);
    }
    app.autolaunch().is_enabled().unwrap_or(false)
}

pub fn set_autostart(app: &AppHandle, on: bool) -> Result<(), String> {
    #[cfg(windows)]
    if store_package() {
        return store::set_autostart(on);
    }
    let launcher = app.autolaunch();
    if on {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|err| format!("Autostart: {err}"))
}

/// Zeigt eine Meldung des Betriebssystems. Klappt das nicht, läuft alles weiter.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    #[cfg(windows)]
    if let Some(id) = store::app_id() {
        let _ = tauri_winrt_notification::Toast::new(id)
            .title(title)
            .text1(body)
            .show();
        return;
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

#[cfg(windows)]
mod store {
    use std::sync::OnceLock;

    use windows::ApplicationModel::{AppInfo, Package, StartupTask, StartupTaskState};
    use windows::core::HSTRING;

    /// Steht genauso in `scripts/store-package.mjs`.
    const AUTOSTART_TASK: &str = "DevwerftAutostart";

    /// Kennung der App im Paket, `None` ohne Paket.
    pub fn app_id() -> Option<&'static str> {
        static ID: OnceLock<Option<String>> = OnceLock::new();
        ID.get_or_init(|| {
            Package::Current().ok()?;
            let id = AppInfo::Current().ok()?.AppUserModelId().ok()?;
            Some(id.to_string())
        })
        .as_deref()
    }

    fn task() -> windows::core::Result<StartupTask> {
        StartupTask::GetAsync(&HSTRING::from(AUTOSTART_TASK))?.join()
    }

    fn is_on(state: StartupTaskState) -> bool {
        matches!(
            state,
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
        )
    }

    pub fn autostart() -> windows::core::Result<bool> {
        Ok(is_on(task()?.State()?))
    }

    pub fn set_autostart(on: bool) -> Result<(), String> {
        let fail = |err: windows::core::Error| format!("Autostart: {err}");
        let task = task().map_err(fail)?;
        if !on {
            return task.Disable().map_err(fail);
        }
        let state = task
            .RequestEnableAsync()
            .and_then(|request| request.join())
            .map_err(fail)?;
        if is_on(state) {
            Ok(())
        } else {
            // Wer den Autostart in Windows abgeschaltet hat, kann ihn nur dort wieder einschalten.
            Err("Windows lässt den Autostart nicht zu. Schalte DEVwerft in den Windows-Einstellungen unter „Apps“, „Autostart“ ein.".into())
        }
    }
}
