use devwerft_core::ecc::{EccManager, EccStatus, SystemRunner};

use super::blocking;

#[tauri::command]
pub async fn ecc_status() -> Result<EccStatus, String> {
    blocking(|| Ok::<_, String>(EccManager::new(&SystemRunner).status())).await
}
