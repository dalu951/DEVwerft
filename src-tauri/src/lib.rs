use devwerft_core::ecc::{EccManager, EccStatus, SystemRunner};

/// Liefert den ECC-Zustand an die Oberfläche. Die externen Aufrufe blockieren,
/// deshalb laufen sie außerhalb des UI-Threads.
#[tauri::command]
async fn ecc_status() -> Result<EccStatus, String> {
    tauri::async_runtime::spawn_blocking(|| EccManager::new(&SystemRunner).status())
        .await
        .map_err(|err| format!("ECC-Prüfung abgebrochen: {err}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![ecc_status])
        .run(tauri::generate_context!())
        .expect("Devwerft konnte nicht gestartet werden");
}
