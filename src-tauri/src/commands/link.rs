//! Kopplung mit dem Mobile-Begleiter (ADR-0015). Der Geräteschlüssel des
//! Desktops liegt im Schlüsselbund, die Liste gekoppelter Geräte (nur
//! öffentliche Schlüssel und Namen) als JSON im App-Ordner.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_core::forge::SecretStore;
use devwerft_core::harness::SessionEvent;
use devwerft_link::{
    DesktopLink, DesktopState, Network, PairedDevice, SecretKey, SessionSummary, new_secret_key,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tokio::sync::broadcast;

use super::forge::Keyring;

const SECRET_KEY: &str = "link-secret-key";
const PAIRING_VALID: Duration = Duration::from_secs(300);

/// Sitzungen, wie das Handy sie sieht. Wird von `session_start` gefüttert.
pub struct SessionFeed {
    tasks: Mutex<BTreeMap<u64, (String, bool)>>,
    events: broadcast::Sender<(u64, serde_json::Value)>,
}

impl Default for SessionFeed {
    fn default() -> Self {
        Self {
            tasks: Mutex::new(BTreeMap::new()),
            events: broadcast::channel(256).0,
        }
    }
}

impl SessionFeed {
    pub fn started(&self, id: u64, task: &str) {
        let mut tasks = self.tasks.lock().unwrap_or_else(|e| e.into_inner());
        tasks.insert(id, (task.chars().take(200).collect(), true));
        // Nur die letzten 20 Sitzungen merken.
        while tasks.len() > 20 {
            let first = *tasks.keys().next().expect("nicht leer");
            tasks.remove(&first);
        }
    }

    pub fn publish(&self, id: u64, event: &SessionEvent) {
        if matches!(event, SessionEvent::Finished { .. })
            && let Some(entry) = self
                .tasks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_mut(&id)
        {
            entry.1 = false;
        }
        if let Ok(value) = serde_json::to_value(event) {
            // Kein Empfänger verbunden ist kein Fehler.
            let _ = self.events.send((id, value));
        }
    }
}

impl DesktopState for SessionFeed {
    fn sessions(&self) -> Vec<SessionSummary> {
        self.tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .rev()
            .map(|(id, (task, running))| SessionSummary {
                id: *id,
                task: task.clone(),
                running: *running,
            })
            .collect()
    }

    fn events(&self) -> broadcast::Receiver<(u64, serde_json::Value)> {
        self.events.subscribe()
    }
}

/// Der laufende iroh-Endpunkt, sobald er gebraucht wird.
#[derive(Default)]
pub struct Link(tokio::sync::Mutex<Option<DesktopLink>>);

#[derive(Debug, Clone, Serialize)]
pub struct PairingInfo {
    /// Text für den QR-Code und zum Abtippen/Einfügen.
    pub ticket: String,
    /// QR-Code als SVG.
    pub qr_svg: String,
    pub code: String,
    pub valid_seconds: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LinkStatus {
    pub running: bool,
    pub pairing: bool,
    pub desktop: String,
    pub devices: Vec<PairedDevice>,
}

fn devices_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("devices.json"))
        .map_err(|e| e.to_string())
}

fn load_devices(app: &AppHandle) -> Result<Vec<PairedDevice>, String> {
    match std::fs::read_to_string(devices_file(app)?) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("Geräteliste beschädigt: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn save_devices(file: &PathBuf, devices: &[PairedDevice]) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(devices) {
        let _ = std::fs::write(file, text);
    }
}

fn desktop_key() -> Result<SecretKey, String> {
    let to_hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if let Some(hex) = Keyring.get(SECRET_KEY).map_err(|e| e.to_string())? {
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .filter_map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
            .collect();
        if let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice()) {
            return Ok(SecretKey::from_bytes(&arr));
        }
    }
    let key = new_secret_key();
    Keyring
        .set(SECRET_KEY, &to_hex(&key.to_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(key)
}

fn desktop_name() -> String {
    let name: String = gethostname::gethostname()
        .to_string_lossy()
        .trim()
        .chars()
        .take(60)
        .collect();
    if name.is_empty() {
        "Desktop".into()
    } else {
        name
    }
}

async fn ensure_running<'a>(
    app: &AppHandle,
    link: &'a Link,
) -> Result<tokio::sync::MutexGuard<'a, Option<DesktopLink>>, String> {
    let mut guard = link.0.lock().await;
    if guard.is_none() {
        let devices = load_devices(app)?;
        let file = devices_file(app)?;
        let key = tauri::async_runtime::spawn_blocking(desktop_key)
            .await
            .map_err(|e| e.to_string())??;
        let feed: Arc<SessionFeed> = app.state::<Arc<SessionFeed>>().inner().clone();
        let started = DesktopLink::start(
            key,
            desktop_name(),
            devices,
            move |d| save_devices(&file, d),
            feed,
            Network::Internet,
        )
        .await
        .map_err(|e| e.to_string())?;
        *guard = Some(started);
    }
    Ok(guard)
}

/// Startet die Verbindungsbereitschaft beim App-Start, wenn schon ein Handy
/// gekoppelt ist.
pub fn start_if_paired(app: &AppHandle) {
    if load_devices(app).map(|d| d.is_empty()).unwrap_or(true) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let link = app.state::<Link>();
        let _ = ensure_running(&app, &link).await;
    });
}

#[tauri::command]
pub async fn link_status(app: AppHandle, link: State<'_, Link>) -> Result<LinkStatus, String> {
    let guard = link.0.lock().await;
    Ok(match guard.as_ref() {
        Some(l) => LinkStatus {
            running: true,
            pairing: l.pairing_active(),
            desktop: desktop_name(),
            devices: l.devices(),
        },
        None => LinkStatus {
            running: false,
            pairing: false,
            desktop: desktop_name(),
            devices: load_devices(&app)?,
        },
    })
}

#[tauri::command]
pub async fn link_pair(app: AppHandle, link: State<'_, Link>) -> Result<PairingInfo, String> {
    let guard = ensure_running(&app, &link).await?;
    let desktop = guard.as_ref().expect("läuft");
    let ticket = desktop.begin_pairing(PAIRING_VALID).await;
    let text = ticket.encode();
    let qr = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| e.to_string())?;
    let qr_svg = qr
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build();
    Ok(PairingInfo {
        ticket: text,
        qr_svg,
        code: ticket.code,
        valid_seconds: PAIRING_VALID.as_secs(),
    })
}

#[tauri::command]
pub async fn link_cancel_pairing(link: State<'_, Link>) -> Result<(), String> {
    if let Some(l) = link.0.lock().await.as_ref() {
        l.cancel_pairing();
    }
    Ok(())
}

#[tauri::command]
pub async fn link_remove_device(
    app: AppHandle,
    link: State<'_, Link>,
    id: String,
) -> Result<(), String> {
    match link.0.lock().await.as_ref() {
        Some(l) => l.revoke(&id),
        None => {
            let mut devices = load_devices(&app)?;
            devices.retain(|d| d.id != id);
            save_devices(&devices_file(&app)?, &devices);
        }
    }
    Ok(())
}
