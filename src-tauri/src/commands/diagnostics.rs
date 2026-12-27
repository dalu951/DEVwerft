//! Protokoll und Absturzbericht (ADR-0055). Nichts davon verlässt den Rechner,
//! die App öffnet auf Klick nur das leere Formular auf GitHub.

use devwerft_core::browse;
use devwerft_core::diagnostics::{self, Report};
use serde::Serialize;

use super::blocking;

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Schaltet den Absturzfänger ein. Den Ordner kennt Tauri erst nach dem Start,
/// deshalb wird er hier wie `app_local_data_dir` gebildet.
pub fn install<R: tauri::Runtime>(context: &tauri::Context<R>) {
    if let Some(dir) = dirs::data_local_dir() {
        let dir = dir.join(&context.config().identifier).join("diagnose");
        diagnostics::install(&dir, VERSION);
    }
}

/// Bericht samt Angaben zu diesem Rechner, die nichts Persönliches enthalten.
#[derive(Debug, Serialize)]
pub struct FullReport {
    #[serde(flatten)]
    report: Report,
    version: &'static str,
    system: String,
    webview: Option<String>,
}

#[tauri::command]
pub async fn diagnostics_report() -> Result<FullReport, String> {
    blocking(|| {
        Ok::<_, String>(FullReport {
            report: diagnostics::current()
                .map(|d| d.report())
                .unwrap_or_default(),
            version: VERSION,
            system: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            webview: tauri::webview_version().ok(),
        })
    })
    .await
}

#[tauri::command]
pub async fn diagnostics_seen() -> Result<(), String> {
    blocking(|| diagnostics::current().map_or(Ok(()), |d| d.seen())).await
}

/// Öffnet das Formular für Fehler im Browser, ohne den Bericht mitzuschicken.
#[tauri::command]
pub async fn diagnostics_open_issue() -> Result<(), String> {
    blocking(|| browse::link(&diagnostics::issue_url(VERSION))).await
}

/// Öffnet das Formular für unangemessene Inhalte einer KI.
#[tauri::command]
pub async fn diagnostics_report_content() -> Result<(), String> {
    blocking(|| browse::link(&diagnostics::content_url(VERSION))).await
}

/// Öffnet einen angeklickten Link der Oberfläche im Browser.
#[tauri::command]
pub async fn link_open(url: String) -> Result<(), String> {
    blocking(move || browse::link(&url)).await
}

/// Hält einen Fehler fest, den die Oberfläche nicht abgefangen hat.
#[tauri::command]
pub async fn diagnostics_ui_error(detail: String) -> Result<(), String> {
    blocking(move || {
        diagnostics::fault("Fehler in der Oberfläche", detail);
        Ok::<_, String>(())
    })
    .await
}
