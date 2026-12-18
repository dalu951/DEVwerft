use devwerft_core::ecc::{Readiness, Setup, SystemRunner};
use devwerft_core::harness::{self, HarnessInfo};

use super::blocking;

#[tauri::command]
pub async fn harnesses() -> Result<Vec<HarnessInfo>, String> {
    blocking(|| Ok::<_, String>(harness::detect(&SystemRunner))).await
}

#[tauri::command]
pub async fn setup_check(target: String) -> Result<Readiness, String> {
    blocking(move || Ok::<_, String>(Setup::new(&SystemRunner).check(&target))).await
}

#[tauri::command]
pub async fn setup_prepare(target: String, hooks: bool) -> Result<Readiness, String> {
    blocking(move || Setup::new(&SystemRunner).prepare(&target, hooks)).await
}
