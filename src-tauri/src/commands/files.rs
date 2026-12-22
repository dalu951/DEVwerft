//! Dateibaum, Editor und Projektsuche (ADR-0020). Jeder Aufruf öffnet den
//! Projektordner neu und prüft jeden Pfad dagegen.

use std::path::PathBuf;

use devwerft_core::files::{
    Entry, FileContent, FilesError, ImagePreview, ProjectFiles, ReplaceOptions, ReplaceResult,
    SearchOptions, SearchResult,
};

use super::blocking;

/// Obergrenze für die Dateiliste beim schnellen Öffnen.
const QUICK_OPEN_LIMIT: usize = 50_000;

fn with_files<T, F>(root: String, work: F) -> impl Future<Output = Result<T, String>>
where
    T: Send + 'static,
    F: FnOnce(&ProjectFiles) -> Result<T, FilesError> + Send + 'static,
{
    blocking(move || {
        let files = ProjectFiles::open(&PathBuf::from(root)).map_err(|e| e.to_wire())?;
        work(&files).map_err(|e| e.to_wire())
    })
}

#[tauri::command]
pub async fn files_list(root: String, dir: String) -> Result<Vec<Entry>, String> {
    with_files(root, move |f| f.list(&dir)).await
}

#[tauri::command]
pub async fn files_all(root: String) -> Result<Vec<String>, String> {
    with_files(root, |f| Ok(f.all_files(QUICK_OPEN_LIMIT))).await
}

#[tauri::command]
pub async fn files_read(root: String, file: String) -> Result<FileContent, String> {
    with_files(root, move |f| f.read(&file)).await
}

#[tauri::command]
pub async fn files_version(root: String, file: String) -> Result<Option<String>, String> {
    with_files(root, move |f| f.version(&file)).await
}

#[tauri::command]
pub async fn files_write(
    root: String,
    file: String,
    text: String,
    expected: Option<String>,
) -> Result<String, String> {
    with_files(root, move |f| f.write(&file, &text, expected.as_deref())).await
}

#[tauri::command]
pub async fn files_create(root: String, path: String, dir: bool) -> Result<(), String> {
    with_files(root, move |f| {
        if dir {
            f.create_dir(&path)
        } else {
            f.create_file(&path)
        }
    })
    .await
}

#[tauri::command]
pub async fn files_rename(root: String, from: String, to: String) -> Result<(), String> {
    with_files(root, move |f| f.rename(&from, &to)).await
}

#[tauri::command]
pub async fn files_delete(root: String, path: String) -> Result<(), String> {
    with_files(root, move |f| f.delete(&path)).await
}

#[tauri::command]
pub async fn files_search(root: String, options: SearchOptions) -> Result<SearchResult, String> {
    with_files(root, move |f| f.search(&options)).await
}

#[tauri::command]
pub async fn files_replace(root: String, options: ReplaceOptions) -> Result<ReplaceResult, String> {
    with_files(root, move |f| f.replace(&options)).await
}

#[tauri::command]
pub async fn files_read_image(root: String, file: String) -> Result<ImagePreview, String> {
    with_files(root, move |f| f.read_image(&file)).await
}
