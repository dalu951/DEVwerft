//! Startversuch für die CI (ADR-0056), nur in Debug-Builds: Mit
//! `DEVWERFT_START_CHECK=1` beendet sich die App, sobald ihre Oberfläche den
//! ersten Befehl geschickt hat. Dann haben Fenster, Webansicht, Skripte und der
//! Weg zurück nach Rust funktioniert.

use tauri::Manager;
use tauri::ipc::Invoke;

/// Steht in der Ausgabe, wenn der Start geglückt ist. `tests/start.rs` sucht danach.
const READY: &str = "DEVwerft ist bereit";

pub(crate) fn watch(
    commands: impl Fn(Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    let checking = cfg!(debug_assertions) && std::env::var_os("DEVWERFT_START_CHECK").is_some();
    move |invoke| {
        if !checking {
            return commands(invoke);
        }
        let app = invoke.message.webview_ref().app_handle().clone();
        let command = invoke.message.command().to_owned();
        let handled = commands(invoke);
        let shown = app
            .get_webview_window("main")
            .is_some_and(|window| window.is_visible().unwrap_or(false));
        if handled && shown {
            println!("{READY}: {command}");
            app.exit(0);
        }
        handled
    }
}
