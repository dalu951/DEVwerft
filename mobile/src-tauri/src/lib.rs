//! DEVwerft-Begleiter: zeigt auf dem Handy, woran die Sitzungen auf dem eigenen
//! Desktop arbeiten (ADR-0005, ADR-0015). Kein Server, kein Konto: das Handy
//! koppelt sich per QR-Code und verbindet sich danach direkt per iroh.

use std::path::PathBuf;
use std::sync::Mutex;

use devwerft_link::{
    CompanionLink, EndpointAddr, LinkError, Network, SecretKey, Ticket, ToCompanion, ToDesktop,
    new_secret_key,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tokio::sync::mpsc;

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    /// Eigener Geräteschlüssel (hex).
    secret: String,
    desktop: Option<KnownDesktop>,
}

#[derive(Clone, Serialize, Deserialize)]
struct KnownDesktop {
    name: String,
    addr: EndpointAddr,
}

#[derive(Debug, Clone, Serialize)]
pub struct Info {
    pub desktop: Option<String>,
}

/// Was die Oberfläche über die Verbindung erfährt.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Update {
    Connected { desktop: String },
    Message { message: ToCompanion },
    Disconnected { reason: String },
}

/// Kanal zur laufenden Verbindung, um Anfragen zu senden.
#[derive(Default)]
struct Connection(Mutex<Option<mpsc::Sender<ToDesktop>>>);

fn store_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join("begleiter.json"))
        .map_err(|e| e.to_string())
}

fn load(app: &AppHandle) -> Result<Stored, String> {
    match std::fs::read_to_string(store_file(app)?) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn save(app: &AppHandle, stored: &Stored) -> Result<(), String> {
    let file = store_file(app)?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string(stored).map_err(|e| e.to_string())?;
    std::fs::write(&file, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Liest den Geräteschlüssel oder erzeugt beim ersten Start einen neuen.
fn secret(app: &AppHandle, stored: &mut Stored) -> Result<SecretKey, String> {
    let bytes: Vec<u8> = (0..stored.secret.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(stored.secret.get(i..i + 2)?, 16).ok())
        .collect();
    if let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice()) {
        return Ok(SecretKey::from_bytes(&arr));
    }
    let key = new_secret_key();
    stored.secret = key.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
    save(app, stored)?;
    Ok(key)
}

fn network() -> Network {
    // Für Tests ohne Internet: DEVWERFT_LINK_LOKAL=1
    if std::env::var_os("DEVWERFT_LINK_LOKAL").is_some() {
        Network::LocalOnly
    } else {
        Network::Internet
    }
}

#[tauri::command]
fn companion_info(app: AppHandle) -> Result<Info, String> {
    Ok(Info {
        desktop: load(&app)?.desktop.map(|d| d.name),
    })
}

/// Koppelt mit dem Desktop aus dem gescannten oder eingefügten Ticket.
#[tauri::command]
async fn companion_pair(app: AppHandle, ticket: String, device: String) -> Result<Info, String> {
    let ticket = Ticket::decode(&ticket).map_err(|e| e.to_string())?;
    let mut stored = load(&app)?;
    let key = secret(&app, &mut stored)?;
    let link = CompanionLink::connect(
        key,
        ticket.addr.clone(),
        device.trim(),
        Some(ticket.code.clone()),
        network(),
    )
    .await
    .map_err(|e| e.to_string())?;
    let name = link.desktop().to_string();
    link.close().await;
    stored.desktop = Some(KnownDesktop {
        name: name.clone(),
        addr: ticket.addr,
    });
    save(&app, &stored)?;
    Ok(Info {
        desktop: Some(name),
    })
}

/// Verbindet sich mit dem gekoppelten Desktop und meldet alles über `updates`,
/// bis die Verbindung endet.
#[tauri::command]
async fn companion_connect(
    app: AppHandle,
    device: String,
    updates: Channel<Update>,
    connection: State<'_, Connection>,
) -> Result<(), String> {
    let mut stored = load(&app)?;
    let desktop = stored
        .desktop
        .clone()
        .ok_or("Noch kein Desktop gekoppelt.")?;
    let key = secret(&app, &mut stored)?;
    let mut link = CompanionLink::connect(key, desktop.addr, device.trim(), None, network())
        .await
        .map_err(|e| match e {
            LinkError::Rejected(reason) => {
                format!("{reason} Koppel das Handy bitte neu.")
            }
            other => other.to_string(),
        })?;
    let _ = updates.send(Update::Connected {
        desktop: link.desktop().to_string(),
    });
    link.send(ToDesktop::Subscribe)
        .await
        .map_err(|e| e.to_string())?;
    link.send(ToDesktop::Status)
        .await
        .map_err(|e| e.to_string())?;
    link.send(ToDesktop::Projects)
        .await
        .map_err(|e| e.to_string())?;

    let (tx, mut rx) = mpsc::channel::<ToDesktop>(8);
    *connection.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    tauri::async_runtime::spawn(async move {
        let reason = loop {
            tokio::select! {
                request = rx.recv() => match request {
                    Some(msg) => {
                        if let Err(e) = link.send(msg).await {
                            break e.to_string();
                        }
                    }
                    None => break "Getrennt.".to_string(),
                },
                msg = link.recv() => match msg {
                    Ok(message) => {
                        if updates.send(Update::Message { message }).is_err() {
                            break "Getrennt.".to_string();
                        }
                    }
                    Err(e) => break e.to_string(),
                },
            }
        };
        link.close().await;
        let _ = updates.send(Update::Disconnected { reason });
    });
    Ok(())
}

fn sender(connection: &State<'_, Connection>) -> Result<mpsc::Sender<ToDesktop>, String> {
    connection
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or_else(|| "Nicht verbunden.".to_string())
}

#[tauri::command]
async fn companion_refresh(connection: State<'_, Connection>) -> Result<(), String> {
    sender(&connection)?
        .send(ToDesktop::Status)
        .await
        .map_err(|_| "Nicht verbunden.".to_string())
}

#[tauri::command]
async fn companion_projects(connection: State<'_, Connection>) -> Result<(), String> {
    sender(&connection)?
        .send(ToDesktop::Projects)
        .await
        .map_err(|_| "Nicht verbunden.".to_string())
}

#[tauri::command]
async fn companion_start(
    project_id: String,
    kind: devwerft_link::RemoteStartKind,
    task: String,
    harness: Option<String>,
    connection: State<'_, Connection>,
) -> Result<(), String> {
    sender(&connection)?
        .send(ToDesktop::Start {
            project_id,
            kind,
            task,
            harness,
        })
        .await
        .map_err(|_| "Nicht verbunden.".to_string())
}

#[tauri::command]
async fn companion_stop(session: u64, connection: State<'_, Connection>) -> Result<(), String> {
    sender(&connection)?
        .send(ToDesktop::Stop { session })
        .await
        .map_err(|_| "Nicht verbunden.".to_string())
}

/// Beantwortet eine Freigabe oder Frage eines Agenten auf dem Desktop
/// (ADR-0026). Klappt es dort nicht, kommt eine Fehlermeldung über `updates`.
#[tauri::command]
async fn companion_answer(
    session: u64,
    request: String,
    answer: serde_json::Value,
    connection: State<'_, Connection>,
) -> Result<(), String> {
    sender(&connection)?
        .send(ToDesktop::Answer {
            session,
            request,
            answer,
        })
        .await
        .map_err(|_| "Nicht verbunden.".to_string())
}

#[tauri::command]
fn companion_disconnect(connection: State<'_, Connection>) {
    connection
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
}

#[tauri::command]
fn companion_forget(app: AppHandle, connection: State<'_, Connection>) -> Result<(), String> {
    connection
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    let mut stored = load(&app)?;
    stored.desktop = None;
    save(&app, &stored)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(mobile)]
    let builder = builder
        .plugin(tauri_plugin_barcode_scanner::init())
        .plugin(tauri_plugin_notification::init());
    builder
        .manage(Connection::default())
        .invoke_handler(tauri::generate_handler![
            companion_info,
            companion_pair,
            companion_connect,
            companion_refresh,
            companion_projects,
            companion_start,
            companion_stop,
            companion_answer,
            companion_disconnect,
            companion_forget,
        ])
        .run(tauri::generate_context!())
        .expect("DEVwerft Begleiter konnte nicht gestartet werden");
}
