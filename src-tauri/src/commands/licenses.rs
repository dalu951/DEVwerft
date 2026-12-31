//! Lizenzen der verwendeten Pakete (ADR-0131). Alles wird lokal gelesen.

use std::path::PathBuf;

use devwerft_core::care::{Licenses, Shelves, check_licenses, license_texts};
use devwerft_core::git::Repo;
use devwerft_core::storage::write_atomic;
use serde::Serialize;

use super::blocking;

#[tauri::command]
pub async fn care_licenses(repo: PathBuf) -> Result<Licenses, String> {
    blocking(move || {
        let root = Repo::open(&repo)?.info()?.root;
        Ok::<_, devwerft_core::git::GitError>(check_licenses(&root, &Shelves::here()))
    })
    .await
}

/// Wie viele Pakete einen Lizenztext mitbrachten und wie viele nicht.
#[derive(Debug, Serialize)]
pub struct SavedTexts {
    pub found: usize,
    pub missing: usize,
}

#[tauri::command]
pub async fn care_license_texts_save(repo: PathBuf, target: PathBuf) -> Result<SavedTexts, String> {
    blocking(move || {
        let root = Repo::open(&repo).and_then(|repo| repo.info());
        let root = root.map_err(|e| e.to_string())?.root;
        let texts = license_texts(&root, &Shelves::here());
        write_atomic(&target, texts.text().as_bytes()).map_err(|e| e.to_string())?;
        Ok::<_, String>(SavedTexts {
            found: texts.found(),
            missing: texts.missing(),
        })
    })
    .await
}
