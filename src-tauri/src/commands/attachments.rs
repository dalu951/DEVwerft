//! Bilder und Dateien an Aufträgen (ADR-0065). Die Oberfläche legt sie hier ab
//! und nennt beim Start nur noch Ordner und Namen.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use devwerft_core::attachments::{
    Attached, Attachment, AttachmentError, AttachmentStore, MAX_BYTES, Selection, set_for_project,
};
use devwerft_core::diagnostics;
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::JourneyStore;
use devwerft_core::models::ModelStore;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use super::blocking;
use super::forge::Keyring;

/// So lange bleibt liegen, was zu keinem Auftrag gehört. Es kann noch in einem
/// Entwurf stehen.
const DRAFTS: Duration = Duration::from_secs(2 * 24 * 60 * 60);
/// Größere Bilder zeigt die Oberfläche nur mit Namen.
const PREVIEW_BYTES: usize = 8 * 1024 * 1024;

pub fn store(app: &AppHandle) -> Result<AttachmentStore, String> {
    app.path()
        .app_data_dir()
        .map(|dir| AttachmentStore::new(&dir.join("anhaenge")))
        .map_err(|e| e.to_string())
}

/// Macht aus den Angaben der Oberfläche Dateien für `harness`.
pub fn resolve(
    app: &AppHandle,
    harness: HarnessKind,
    chosen: Option<&Selection>,
) -> Result<Attached, String> {
    let Some(chosen) = chosen else {
        return Ok(Attached::default());
    };
    let attached = store(app)?.resolve(chosen).map_err(|e| e.to_string())?;
    Ok(known_blind(app, harness, attached))
}

/// Alle Anhänge eines „Mein Produkt“.
pub fn of_product(app: &AppHandle, harness: HarnessKind, project: &Path) -> Attached {
    let found = store(app).and_then(|store| {
        store
            .everything(&set_for_project(project))
            .map_err(|e| e.to_string())
    });
    match found {
        Ok(attached) => known_blind(app, harness, attached),
        Err(err) => {
            diagnostics::fault("Anhänge nicht lesbar", err);
            Attached::default()
        }
    }
}

fn known_blind(app: &AppHandle, harness: HarnessKind, mut attached: Attached) -> Attached {
    attached.blind = sees_images(app, harness) == Ok(Some(false));
    attached
}

fn sees_images(app: &AppHandle, harness: HarnessKind) -> Result<Option<bool>, String> {
    ModelStore::new(&super::models::models_file(app)?, &Keyring)
        .sees_images(harness)
        .map_err(|e| e.to_string())
}

/// Ordner, die zu einem Auftrag gehören.
fn used(app: &AppHandle) -> Result<HashSet<String>, String> {
    // Auch der Papierkorb zählt: Zurückgeholtes braucht seine Dateien (ADR-0066).
    let mut sets = super::archive::archive(app)?
        .attachment_sets()
        .map_err(|e| e.to_string())?;
    let journeys = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("journeys.json");
    let journeys = JourneyStore::new(&journeys)
        .list()
        .map_err(|e| e.to_string())?;
    sets.extend(journeys.iter().map(|j| set_for_project(&j.project)));
    Ok(sets)
}

/// Räumt beim Start weg, was niemand mehr braucht.
pub fn sweep(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let done = used(&app).and_then(|used| {
            store(&app)?.sweep(&used, DRAFTS);
            Ok(())
        });
        if let Err(err) = done {
            diagnostics::fault("Alte Anhänge nicht aufgeräumt", err);
        }
    });
}

/// Löscht die Ordner, die kein Eintrag im Verlauf oder Papierkorb mehr nennt.
pub fn forget(app: &AppHandle, sets: impl IntoIterator<Item = String>) {
    let mut sets = sets.into_iter().peekable();
    if sets.peek().is_none() {
        return;
    }
    let done = used(app).and_then(|used| {
        let store = store(app)?;
        for set in sets.filter(|set| !used.contains(set)) {
            store.delete(&set).map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    if let Err(err) = done {
        diagnostics::fault("Anhänge nicht gelöscht", err);
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Added {
    added: Vec<Attachment>,
    /// Je Datei, die nicht dazukam, der Grund.
    problems: Vec<String>,
}

/// Kopiert Dateien, die der Nutzer gewählt oder hineingezogen hat.
#[tauri::command]
pub async fn attachments_add(
    app: AppHandle,
    set: String,
    paths: Vec<PathBuf>,
) -> Result<Added, String> {
    blocking(move || add(&app, &set, &paths)).await
}

fn add(app: &AppHandle, set: &str, paths: &[PathBuf]) -> Result<Added, String> {
    let store = store(app)?;
    let mut done = Added::default();
    for path in paths {
        match store.add_file(set, path) {
            Ok(file) => done.added.push(file),
            Err(err) => done.problems.push(err.to_string()),
        }
    }
    Ok(done)
}

/// Größte Base64-Zeichenkette für `MAX_BYTES`.
const MAX_BASE64_BYTES: usize = (MAX_BYTES as usize).div_ceil(3) * 4;

fn decode_capped(name: &str, data: &str) -> Result<Vec<u8>, String> {
    if data.len() > MAX_BASE64_BYTES {
        return Err(AttachmentError::TooLarge(name.to_string()).to_string());
    }
    BASE64.decode(data).map_err(|e| e.to_string())
}

/// Legt eine Datei aus der Zwischenablage ab. `data` ist Base64.
#[tauri::command]
pub async fn attachments_paste(
    app: AppHandle,
    set: String,
    name: String,
    data: String,
) -> Result<Attachment, String> {
    blocking(move || {
        let bytes = decode_capped(&name, &data)?;
        store(&app)?
            .add_bytes(&set, &name, &bytes)
            .map_err(|e| e.to_string())
    })
    .await
}

/// Was gerade kopiert ist: ein Bild oder Dateien aus dem Dateimanager.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
enum Copied {
    Image(Vec<u8>),
    Files(Vec<PathBuf>),
}

#[cfg(target_os = "linux")]
fn copied() -> Option<Copied> {
    let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
    let files: Vec<PathBuf> = clipboard
        .wait_for_uris()
        .iter()
        .filter_map(|uri| gtk::glib::filename_from_uri(uri).ok())
        .map(|(path, _)| path)
        .collect();
    if !files.is_empty() {
        return Some(Copied::Files(files));
    }
    let image = clipboard.wait_for_image()?;
    image.save_to_bufferv("png", &[]).ok().map(Copied::Image)
}

/// Auf anderen Systemen bekommt die Seite Bilder und Dateien selbst.
#[cfg(not(target_os = "linux"))]
fn copied() -> Option<Copied> {
    None
}

/// Liest die Zwischenablage, wenn die Seite beim Einfügen leer ausgeht. Das
/// geschieht unter Linux: `WebKitGTK` verschweigt Bilder und Dateien.
#[tauri::command]
pub async fn attachments_clipboard(app: AppHandle, set: String) -> Result<Added, String> {
    let (send, receive) = std::sync::mpsc::channel();
    // GTK erlaubt den Zugriff nur im Hauptthread.
    app.run_on_main_thread(move || {
        let _ = send.send(copied());
    })
    .map_err(|e| e.to_string())?;
    blocking(move || match receive.recv().ok().flatten() {
        Some(Copied::Image(bytes)) => store(&app)?
            .add_bytes(&set, "image.png", &bytes)
            .map(|file| Added {
                added: vec![file],
                problems: Vec::new(),
            })
            .map_err(|e| e.to_string()),
        Some(Copied::Files(paths)) => add(&app, &set, &paths),
        None => Ok(Added::default()),
    })
    .await
}

/// Was in einem Ordner liegt, z. B. für einen neuen Versuch.
#[tauri::command]
pub async fn attachments_list(app: AppHandle, set: String) -> Result<Vec<Attachment>, String> {
    blocking(move || store(&app)?.list(&set).map_err(|e| e.to_string())).await
}

#[tauri::command]
pub async fn attachments_remove(app: AppHandle, set: String, name: String) -> Result<(), String> {
    blocking(move || store(&app)?.remove(&set, &name).map_err(|e| e.to_string())).await
}

/// Vorschau als `data:`-Adresse. `None`: kein Bild, zu groß oder nicht mehr da.
#[tauri::command]
pub async fn attachments_preview(
    app: AppHandle,
    set: String,
    name: String,
) -> Result<Option<String>, String> {
    blocking(move || {
        let image = store(&app)?
            .image_capped(&set, &name, PREVIEW_BYTES as u64)
            .ok()
            .flatten();
        Ok::<_, String>(
            image.map(|(mime, bytes)| format!("data:{mime};base64,{}", BASE64.encode(bytes))),
        )
    })
    .await
}

/// Ob Bilder beim Modell dieses Agenten ankommen. `None`: nicht bekannt.
#[tauri::command]
pub async fn attachments_images(
    app: AppHandle,
    harness: HarnessKind,
) -> Result<Option<bool>, String> {
    blocking(move || sees_images(&app, harness)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zu_grosse_einfuegedaten_werden_vor_dem_dekodieren_abgelehnt() {
        let too_big = "A".repeat(MAX_BASE64_BYTES + 4);
        assert!(decode_capped("bild.png", &too_big).is_err());
        assert_eq!(decode_capped("a.bin", "AQID").unwrap(), vec![1, 2, 3]);
    }
}
