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
struct Connection(Mutex<Option<(u64, mpsc::Sender<ToDesktop>)>>);

static CONN_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn store_file(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join("begleiter.json"))
        .map_err(|e| e.to_string())
}

fn load_from_path(file: &std::path::Path) -> Result<Stored, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => {
            serde_json::from_str(&text).map_err(|e| format!("Begleiter-Daten beschädigt: {e}"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Stored::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn load(app: &AppHandle) -> Result<Stored, String> {
    load_from_path(&store_file(app)?)
}

/// Speichert `stored` atomar im App-Ordner (auf iOS/Android durch die App-Sandbox
/// geschützt; unter Unix zusätzlich strikt `0o600` vor dem Umbenennen).
fn save_to_path(file: &std::path::Path, stored: &Stored) -> Result<(), String> {
    use std::io::Write;
    let parent = match file.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => std::path::Path::new("."),
    };
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let text = serde_json::to_string(stored).map_err(|e| e.to_string())?;
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = parent.join(format!(".begleiter.{}.{seq}.tmp", std::process::id()));
    let write_res = (|| -> Result<(), String> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp).map_err(|e| e.to_string())?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
        drop(f);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, file).map_err(|e| e.to_string())
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

fn save(app: &AppHandle, stored: &Stored) -> Result<(), String> {
    save_to_path(&store_file(app)?, stored)
}

fn parse_secret(hex: &str) -> Result<Option<SecretKey>, String> {
    let trimmed = hex.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Gespeicherter Geräteschlüssel ist beschädigt.".into());
    }
    let mut arr = [0u8; 32];
    for (i, slot) in arr.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&trimmed[i * 2..i * 2 + 2], 16)
            .map_err(|_| "Gespeicherter Geräteschlüssel ist beschädigt.".to_string())?;
    }
    Ok(Some(SecretKey::from_bytes(&arr)))
}

/// Liest den Geräteschlüssel oder erzeugt beim ersten Start einen neuen.
/// Beschädigte Schlüssel werden ausdrücklich gemeldet statt still ersetzt.
fn secret(app: &AppHandle, stored: &mut Stored) -> Result<SecretKey, String> {
    if let Some(key) = parse_secret(&stored.secret)? {
        return Ok(key);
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
    let conn_id = CONN_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    *connection.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((conn_id, tx));
    let app_for_cleanup = app.clone();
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
        if let Some(conn) = app_for_cleanup.try_state::<Connection>() {
            let mut guard = conn.0.lock().unwrap_or_else(|e| e.into_inner());
            if guard.as_ref().is_some_and(|(active, _)| *active == conn_id) {
                *guard = None;
            }
        }
        let _ = updates.send(Update::Disconnected { reason });
    });
    Ok(())
}

fn sender(connection: &State<'_, Connection>) -> Result<mpsc::Sender<ToDesktop>, String> {
    connection
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(_, tx)| tx.clone())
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

/// Schickt eine Anfrage (ADR-0078). Die Antwort kommt über `updates` unter
/// derselben `id`.
#[tauri::command]
async fn companion_ask(
    id: u64,
    ask: serde_json::Value,
    connection: State<'_, Connection>,
) -> Result<(), String> {
    sender(&connection)?
        .send(ToDesktop::Ask { id, ask })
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

/// Seiten, die die App öffnen darf. Die Oberfläche nennt nur den Namen.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Page {
    Privacy,
    Report,
}

const REPO: &str = "https://github.com/dalu951/devwerft";

fn page_url(page: Page, locale: &str) -> String {
    match page {
        Page::Privacy if locale == "de" => {
            format!("{REPO}/blob/main/docs/begleiter/datenschutz.md")
        }
        Page::Privacy => format!("{REPO}/blob/main/docs/begleiter/privacy.md"),
        Page::Report => format!(
            "{REPO}/issues/new?template=ki-inhalt.yml&version={}",
            env!("CARGO_PKG_VERSION")
        ),
    }
}

/// Datenschutzerklärung oder Formular für unangemessene KI-Antworten (ADR-0094).
#[tauri::command]
fn companion_open(app: AppHandle, page: Page, locale: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    // Am Handy innerhalb der App: Google verlangt, dass man zum Melden nicht hinausmuss.
    app.opener()
        .open_url(page_url(page, &locale), Some("inAppBrowser"))
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_opener::init());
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
            companion_ask,
            companion_disconnect,
            companion_forget,
            companion_open,
        ])
        .run(tauri::generate_context!())
        .expect("DEVwerft Begleiter konnte nicht gestartet werden");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "devwerft-mobile-test-{}-{name}-{}",
            std::process::id(),
            TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn seiten_zeigen_auf_vorhandene_dateien() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for locale in ["de", "en"] {
            let url = page_url(Page::Privacy, locale);
            let file = url.strip_prefix(&format!("{REPO}/blob/main/")).unwrap();
            assert!(root.join(file).is_file(), "{file} fehlt");
        }
        assert!(page_url(Page::Report, "de").contains("template=ki-inhalt.yml&"));
        assert!(root.join(".github/ISSUE_TEMPLATE/ki-inhalt.yml").is_file());
    }

    #[test]
    fn parse_secret_lehnt_beschaedigte_schluessel_ab() {
        assert!(parse_secret("").unwrap().is_none());
        assert!(parse_secret("   ").unwrap().is_none());
        assert!(parse_secret("abcd").is_err());
        assert!(parse_secret(&"z".repeat(64)).is_err());
        let valid = "01".repeat(32);
        assert!(parse_secret(&valid).unwrap().is_some());
    }

    #[test]
    fn speichern_ist_atomar_und_erzwingt_0600() {
        let dir = temp_dir("save");
        let file = dir.join("sub/begleiter.json");
        let data = Stored {
            secret: "ab".repeat(32),
            desktop: None,
        };
        save_to_path(&file, &data).unwrap();
        let loaded = load_from_path(&file).unwrap();
        assert_eq!(loaded.secret, data.secret);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let entries: Vec<_> = std::fs::read_dir(file.parent().unwrap()).unwrap().collect();
        assert_eq!(entries.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn laden_meldet_defektes_json() {
        let dir = temp_dir("corrupt");
        let file = dir.join("begleiter.json");
        assert!(load_from_path(&file).unwrap().secret.is_empty());
        std::fs::write(&file, "{kaputt").unwrap();
        assert!(load_from_path(&file).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
