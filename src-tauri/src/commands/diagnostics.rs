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

const MAX_UI_ERROR_BYTES: usize = 4 * 1024;

/// Kappt lange Meldungen aus der Oberfläche an einer UTF-8-Zeichengrenze,
/// bevor die Regex-Bereinigung darauf läuft.
fn cap_ui_error(detail: String) -> String {
    if detail.len() <= MAX_UI_ERROR_BYTES {
        return detail;
    }
    let mut end = MAX_UI_ERROR_BYTES;
    while end > 0 && !detail.is_char_boundary(end) {
        end -= 1;
    }
    detail[..end].to_string()
}

/// Hält einen Fehler fest, den die Oberfläche nicht abgefangen hat.
#[tauri::command]
pub async fn diagnostics_ui_error(detail: String) -> Result<(), String> {
    blocking(move || {
        diagnostics::fault("Fehler in der Oberfläche", cap_ui_error(detail));
        Ok::<_, String>(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kappt_ui_fehler_an_utf8_grenze() {
        assert_eq!(cap_ui_error("kurz".into()), "kurz");
        let ascii = "a".repeat(MAX_UI_ERROR_BYTES + 100);
        assert_eq!(cap_ui_error(ascii).len(), MAX_UI_ERROR_BYTES);
        // `ä` braucht zwei Bytes und liegt genau auf der Grenze.
        let utf8 = format!("a{}", "ä".repeat(MAX_UI_ERROR_BYTES));
        let capped = cap_ui_error(utf8);
        assert!(capped.len() <= MAX_UI_ERROR_BYTES);
        assert!(capped.ends_with('ä'));
    }
}
