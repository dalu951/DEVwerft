//! Kopplung mit dem Mobile-Begleiter (ADR-0015). Der Geräteschlüssel des
//! Desktops liegt im Schlüsselbund, die Liste gekoppelter Geräte (nur
//! öffentliche Schlüssel und Namen) als JSON im App-Ordner.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use devwerft_core::flow::FlowEvent;
use devwerft_core::forge::SecretStore;
use devwerft_core::harness::{Answer, SessionEvent, SessionProcess};
use devwerft_link::{
    DesktopLink, DesktopState, Network, PairedDevice, SecretKey, SessionSummary, new_secret_key,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tokio::sync::broadcast;

use super::forge::Keyring;

const SECRET_KEY: &str = "link-secret-key";
const PAIRING_VALID: Duration = Duration::from_secs(300);

/// Laufende Agenten-Prozesse, geteilt zwischen Oberfläche und Handy.
pub type SessionMap = Arc<Mutex<HashMap<u64, SessionProcess>>>;

/// Was das Handy über eine Sitzung oder einen Ablauf weiß.
struct FeedEntry {
    task: String,
    running: bool,
    flow: bool,
    /// Offene Freigaben und Fragen (Anfrage-ID → Ereignis).
    open: BTreeMap<String, serde_json::Value>,
}

/// Sitzungen und Feature-Abläufe, wie das Handy sie sieht. Wird von
/// `session_start` und `flow_start` gefüttert (ADR-0015, ADR-0026).
pub struct SessionFeed {
    next: AtomicU64,
    tasks: Mutex<BTreeMap<u64, FeedEntry>>,
    events: broadcast::Sender<(u64, serde_json::Value)>,
    processes: SessionMap,
}

impl SessionFeed {
    pub fn new(processes: SessionMap) -> Self {
        Self {
            next: AtomicU64::new(0),
            tasks: Mutex::new(BTreeMap::new()),
            events: broadcast::channel(256).0,
            processes,
        }
    }

    /// Gemeinsame Nummern für Sitzungen und Abläufe, damit das Handy sie
    /// auseinanderhalten kann.
    pub fn next_id(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, FeedEntry>> {
        self.tasks.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn insert(&self, id: u64, task: &str, flow: bool) {
        let mut tasks = self.lock();
        tasks.insert(
            id,
            FeedEntry {
                task: task.chars().take(200).collect(),
                running: true,
                flow,
                open: BTreeMap::new(),
            },
        );
        // Nur die letzten 20 merken.
        while tasks.len() > 20 {
            let first = *tasks.keys().next().expect("nicht leer");
            tasks.remove(&first);
        }
    }

    pub fn started(&self, id: u64, task: &str) {
        self.insert(id, task, false);
    }

    pub fn started_flow(&self, id: u64, goal: &str) {
        self.insert(id, goal, true);
    }

    pub fn publish(&self, id: u64, event: &SessionEvent) {
        let Ok(value) = serde_json::to_value(event) else {
            return;
        };
        if let Some(entry) = self.lock().get_mut(&id) {
            match event {
                SessionEvent::Approval { request_id, .. }
                | SessionEvent::Question { request_id, .. } => {
                    entry.open.insert(request_id.clone(), value.clone());
                }
                SessionEvent::Answered { request_id, .. } => {
                    entry.open.remove(request_id);
                }
                SessionEvent::Finished { .. } => {
                    entry.running = false;
                    entry.open.clear();
                }
                _ => {}
            }
        }
        // Kein Empfänger verbunden ist kein Fehler.
        let _ = self.events.send((id, value));
    }

    /// Meldungen des geführten Ablaufs (ADR-0012) als `{"kind":"flow", …}`.
    pub fn publish_flow(&self, id: u64, event: &FlowEvent) {
        if matches!(event, FlowEvent::Finished { .. })
            && let Some(entry) = self.lock().get_mut(&id)
        {
            entry.running = false;
        }
        if let Ok(event) = serde_json::to_value(event) {
            let _ = self
                .events
                .send((id, serde_json::json!({ "kind": "flow", "event": event })));
        }
    }

    /// Beantwortet eine Anfrage, egal ob vom Desktop oder vom Handy.
    pub fn answer(&self, id: u64, request: &str, answer: &Answer) -> Result<(), String> {
        let processes = self.processes.lock().map_err(|e| e.to_string())?;
        let process = processes
            .get(&id)
            .ok_or("Diese Sitzung läuft nicht mehr.")?;
        process.answer(request, answer).map_err(|e| e.to_string())
    }
}

impl DesktopState for SessionFeed {
    fn sessions(&self) -> Vec<SessionSummary> {
        self.lock()
            .iter()
            .rev()
            .map(|(id, entry)| SessionSummary {
                id: *id,
                task: entry.task.clone(),
                running: entry.running,
                flow: entry.flow,
                open: entry.open.values().cloned().collect(),
            })
            .collect()
    }

    fn events(&self) -> broadcast::Receiver<(u64, serde_json::Value)> {
        self.events.subscribe()
    }

    fn answer(&self, session: u64, request: &str, answer: serde_json::Value) -> Result<(), String> {
        let answer: Answer =
            serde_json::from_value(answer).map_err(|_| "Unbekannte Antwort.".to_string())?;
        SessionFeed::answer(self, session, request, &answer)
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
