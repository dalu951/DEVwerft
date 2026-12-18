use std::path::PathBuf;

use devwerft_core::ecc::{Readiness, Setup, SystemRunner};
use devwerft_core::harness::{self, HarnessInfo, HarnessKind};

use super::blocking;

#[tauri::command]
pub async fn harnesses() -> Result<Vec<HarnessInfo>, String> {
    blocking(|| Ok::<_, String>(harness::detect(&SystemRunner))).await
}

/// Projektordner für Harnesses, die je Projekt eingerichtet werden. Ein
/// leerer oder fehlender Ordner zählt als „kein Projekt“.
fn project_dir(workdir: Option<String>) -> Option<PathBuf> {
    workdir
        .map(PathBuf::from)
        .filter(|dir| !dir.as_os_str().is_empty() && dir.is_dir())
}

#[tauri::command]
pub async fn setup_check(
    harness: HarnessKind,
    workdir: Option<String>,
) -> Result<Readiness, String> {
    let dir = project_dir(workdir);
    blocking(move || {
        Ok::<_, String>(Setup::new(&SystemRunner).check_harness(harness, dir.as_deref()))
    })
    .await
}

#[tauri::command]
pub async fn setup_prepare(
    harness: HarnessKind,
    workdir: Option<String>,
    hooks: bool,
) -> Result<Readiness, String> {
    let dir = project_dir(workdir);
    blocking(move || Setup::new(&SystemRunner).prepare_harness(harness, dir.as_deref(), hooks))
        .await
}
