//! Desktop-Seite: nimmt Verbindungen gekoppelter Geräte an und koppelt neue
//! Geräte nur mit gültigem Einmal-Code.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc};

use crate::error::LinkError;
use crate::protocol::{
    Ability, Ask, DesktopStatus, MAX_LINE, ProjectBrief, Reader, RemoteStartKind, SessionSummary,
    ToCompanion, ToDesktop, write_msg,
};
use crate::ticket::Ticket;
use crate::{ALPN, Network, bind};

/// Nach so vielen falschen Codes wird die laufende Kopplung abgebrochen.
const MAX_WRONG_CODES: u32 = 5;
/// Zeitfenster und Limit für fehlgeschlagene Handshakes (Rate-Limit).
const RATE_WINDOW: Duration = Duration::from_secs(10);
const MAX_FAILED_HANDSHAKES: usize = 20;
/// So lange darf ein Gerät für die erste Nachricht brauchen.
const HELLO_TIMEOUT: Duration = Duration::from_secs(15);
/// So viele Anfragen eines Geräts beantwortet der Desktop zugleich.
const MAX_ASKS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDevice {
    /// Öffentlicher Schlüssel des Geräts.
    pub id: String,
    pub name: String,
    /// Sekunden seit 1970.
    pub paired_at: u64,
}

/// Was der Desktop dem Handy zeigt. Implementiert die App.
pub trait DesktopState: Send + Sync + 'static {
    fn sessions(&self) -> Vec<SessionSummary>;
    /// Live-Ereignisse aller Sitzungen: (Sitzungs-ID, Ereignis).
    fn events(&self) -> broadcast::Receiver<(u64, serde_json::Value)>;
    /// Beantwortet eine Freigabe oder Frage vom Handy aus (ADR-0026).
    fn answer(
        &self,
        _session: u64,
        _request: &str,
        _answer: serde_json::Value,
    ) -> Result<(), String> {
        Err("Dieser Desktop kann keine Antworten vom Handy annehmen.".into())
    }
    /// Bekannte Projekte für die Übersicht auf dem Handy.
    fn projects(&self) -> Vec<ProjectBrief> {
        Vec::new()
    }
    /// Opt-in-Schalter für Fernsteuerung (Standard: deaktiviert).
    fn remote_control_enabled(&self) -> bool {
        false
    }
    /// Startet eine Sitzung oder einen Ablauf in einem bekannten Projekt.
    fn start_remote(
        &self,
        _project_id: &str,
        _kind: RemoteStartKind,
        _task: &str,
        _harness: Option<&str>,
    ) -> Result<u64, String> {
        Err("Dieser Desktop unterstützt keinen Fernstart.".into())
    }
    /// Hält eine laufende Sitzung oder einen Ablauf an.
    fn stop_session(&self, _session: u64) -> Result<(), String> {
        Err("Dieser Desktop kann Sitzungen nicht vom Handy anhalten.".into())
    }
    /// Ob eine Fähigkeit freigegeben ist (ADR-0078). `None`: Dieser Desktop hat
    /// sie nicht.
    fn allows(&self, _ability: Ability) -> Option<bool> {
        None
    }
    /// Beantwortet eine Anfrage. Ob sie erlaubt ist, steht hier schon fest.
    fn ask(&self, _ask: Ask) -> Result<serde_json::Value, String> {
        Err(UNKNOWN_ASK.into())
    }
}

const UNKNOWN_ASK: &str = "Dafür ist DEVwerft auf dem Rechner zu alt.";

type OnDevicesChanged = Arc<dyn Fn(&[PairedDevice]) + Send + Sync>;

struct Pairing {
    code: String,
    until: Instant,
    wrong: u32,
}

struct Inner {
    name: String,
    devices: Mutex<Vec<PairedDevice>>,
    pairing: Mutex<Option<Pairing>>,
    failed_handshakes: Mutex<Vec<Instant>>,
    open: Mutex<HashMap<EndpointId, Vec<Connection>>>,
    on_change: OnDevicesChanged,
    state: Arc<dyn DesktopState>,
}

pub struct DesktopLink {
    router: Router,
    inner: Arc<Inner>,
}

impl DesktopLink {
    pub async fn start(
        secret: SecretKey,
        name: String,
        devices: Vec<PairedDevice>,
        on_change: impl Fn(&[PairedDevice]) + Send + Sync + 'static,
        state: Arc<dyn DesktopState>,
        network: Network,
    ) -> Result<Self, LinkError> {
        let endpoint = bind(secret, network).await?;
        let inner = Arc::new(Inner {
            name,
            devices: Mutex::new(devices),
            pairing: Mutex::new(None),
            failed_handshakes: Mutex::new(Vec::new()),
            open: Mutex::new(HashMap::new()),
            on_change: Arc::new(on_change),
            state,
        });
        let router = Router::builder(endpoint)
            .accept(ALPN, Handler(Arc::clone(&inner)))
            .spawn();
        Ok(Self { router, inner })
    }

    /// Startet eine Kopplung und liefert das Ticket für den QR-Code. Ein
    /// neues Ticket macht das vorige ungültig.
    pub async fn begin_pairing(&self, valid_for: Duration) -> Ticket {
        let endpoint = self.router.endpoint();
        // Kurz warten, bis Relay und Adressen bekannt sind, damit das Ticket
        // auch von unterwegs funktioniert.
        let _ = tokio::time::timeout(Duration::from_secs(5), endpoint.online()).await;
        let code = random_code();
        *lock(&self.inner.pairing) = Some(Pairing {
            code: code.clone(),
            until: Instant::now() + valid_for,
            wrong: 0,
        });
        Ticket {
            addr: endpoint.addr(),
            code,
            desktop: self.inner.name.clone(),
        }
    }

    pub fn cancel_pairing(&self) {
        *lock(&self.inner.pairing) = None;
    }

    /// `true`, solange ein Ticket gültig ist und noch nicht benutzt wurde.
    pub fn pairing_active(&self) -> bool {
        lock(&self.inner.pairing)
            .as_ref()
            .is_some_and(|p| p.until > Instant::now())
    }

    pub fn devices(&self) -> Vec<PairedDevice> {
        lock(&self.inner.devices).clone()
    }

    /// Entfernt ein Gerät und trennt seine offenen Verbindungen sofort.
    pub fn revoke(&self, id: &str) {
        let devices = {
            let mut devices = lock(&self.inner.devices);
            devices.retain(|d| d.id != id);
            devices.clone()
        };
        (self.inner.on_change)(&devices);
        if let Ok(key) = id.parse::<EndpointId>()
            && let Some(conns) = lock(&self.inner.open).remove(&key)
        {
            for conn in conns {
                conn.close(1u32.into(), b"entfernt");
            }
        }
    }

    pub fn device_id(&self) -> String {
        self.router.endpoint().id().to_string()
    }

    pub fn addr(&self) -> iroh::EndpointAddr {
        self.router.endpoint().addr()
    }

    pub async fn shutdown(self) {
        let _ = self.router.shutdown().await;
    }

    pub async fn shutdown_ref(&self) {
        let _ = self.router.shutdown().await;
    }
}

#[derive(Clone)]
struct Handler(Arc<Inner>);

impl std::fmt::Debug for Handler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Handler")
    }
}

impl ProtocolHandler for Handler {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let inner = &self.0;
        let remote = connection.remote_id();
        let (mut send, recv) = connection.accept_bi().await?;
        let mut recv = Reader::new(recv);

        let hello = tokio::time::timeout(HELLO_TIMEOUT, recv.next::<ToDesktop>()).await;
        let Ok(Ok(ToDesktop::Hello { device, code })) = hello else {
            connection.close(2u32.into(), b"protokoll");
            return Ok(());
        };

        if let Err(reason) = inner.admit(remote, &device, code.as_deref()) {
            let _ = write_msg(&mut send, &ToCompanion::Rejected { reason }).await;
            let _ = send.finish();
            // Dem Gegenüber Zeit lassen, die Absage zu lesen.
            let _ = tokio::time::timeout(Duration::from_secs(2), connection.closed()).await;
            return Ok(());
        }

        lock(&inner.open)
            .entry(remote)
            .or_default()
            .push(connection.clone());
        let result = inner.serve(&mut send, &mut recv).await;
        if let Some(conns) = lock(&inner.open).get_mut(&remote) {
            conns.retain(|c| c.stable_id() != connection.stable_id());
        }
        let _ = result;
        Ok(())
    }
}

impl Inner {
    fn check_rate_limit(&self) -> Result<(), String> {
        let now = Instant::now();
        let mut failed = lock(&self.failed_handshakes);
        failed.retain(|t| now.duration_since(*t) < RATE_WINDOW);
        if failed.len() >= MAX_FAILED_HANDSHAKES {
            return Err("Zu viele fehlgeschlagene Versuche. Bitte kurz warten.".into());
        }
        Ok(())
    }

    fn note_failed_handshake(&self) {
        let now = Instant::now();
        let mut failed = lock(&self.failed_handshakes);
        failed.retain(|t| now.duration_since(*t) < RATE_WINDOW);
        failed.push(now);
    }

    /// Lässt bekannte Geräte herein und koppelt neue nur mit gültigem Code.
    fn admit(&self, remote: EndpointId, device: &str, code: Option<&str>) -> Result<(), String> {
        let id = remote.to_string();
        if lock(&self.devices).iter().any(|d| d.id == id) {
            return Ok(());
        }
        self.check_rate_limit()?;
        let Some(code) = code else {
            self.note_failed_handshake();
            return Err("Dieses Gerät ist nicht gekoppelt.".into());
        };
        let mut pairing = lock(&self.pairing);
        let Some(active) = pairing.as_mut() else {
            self.note_failed_handshake();
            return Err("Es läuft keine Kopplung.".into());
        };
        if active.until <= Instant::now() {
            *pairing = None;
            self.note_failed_handshake();
            return Err("Der Kopplungscode ist abgelaufen.".into());
        }
        if !constant_time_eq(active.code.as_bytes(), code.as_bytes()) {
            active.wrong += 1;
            if active.wrong >= MAX_WRONG_CODES {
                *pairing = None;
            }
            self.note_failed_handshake();
            return Err("Der Kopplungscode stimmt nicht.".into());
        }
        *pairing = None;
        drop(pairing);

        let name: String = device.trim().chars().take(60).collect();
        let devices = {
            let mut devices = lock(&self.devices);
            devices.push(PairedDevice {
                id,
                name: if name.is_empty() {
                    "Handy".into()
                } else {
                    name
                },
                paired_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or_default(),
            });
            devices.clone()
        };
        (self.on_change)(&devices);
        Ok(())
    }

    async fn status(&self) -> ToCompanion {
        let state = Arc::clone(&self.state);
        let sessions = tokio::task::spawn_blocking(move || state.sessions())
            .await
            .unwrap_or_default();
        ToCompanion::Status(DesktopStatus {
            desktop: self.name.clone(),
            sessions,
        })
    }

    async fn serve<W, R>(&self, send: &mut W, recv: &mut Reader<R>) -> Result<(), LinkError>
    where
        W: tokio::io::AsyncWrite + Unpin,
        R: tokio::io::AsyncRead + Unpin,
    {
        write_msg(
            send,
            &ToCompanion::Welcome {
                desktop: self.name.clone(),
            },
        )
        .await?;
        let mut events: Option<broadcast::Receiver<(u64, serde_json::Value)>> = None;
        // Antworten kommen aus eigenen Aufgaben, damit eine langsame Anfrage
        // weder Ereignisse noch andere Anfragen aufhält.
        let (replies, mut ready) = mpsc::channel::<ToCompanion>(MAX_ASKS);
        let mut asking = 0;
        loop {
            tokio::select! {
                Some(reply) = ready.recv() => {
                    asking -= 1;
                    write_msg(send, &reply).await?;
                }
                msg = recv.next::<ToDesktop>() => match msg? {
                    ToDesktop::Status => write_msg(send, &self.status().await).await?,
                    ToDesktop::Subscribe => events = Some(self.state.events()),
                    ToDesktop::Answer { session, request, answer } => {
                        let state = Arc::clone(&self.state);
                        let res = tokio::task::spawn_blocking(move || {
                            state.answer(session, &request, answer)
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()));
                        if let Err(message) = res {
                            write_msg(send, &ToCompanion::Error { message }).await?;
                        }
                    }
                    ToDesktop::Ask { id, ask } => {
                        if asking >= MAX_ASKS {
                            let error = "Zu viele Anfragen auf einmal.".to_string();
                            let reply = ToCompanion::Reply { id, data: None, error: Some(error) };
                            write_msg(send, &reply).await?;
                            continue;
                        }
                        asking += 1;
                        let state = Arc::clone(&self.state);
                        let replies = replies.clone();
                        tokio::spawn(async move {
                            let outcome = tokio::task::spawn_blocking(move || {
                                respond(state.as_ref(), ask)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()));
                            let (data, error) = match outcome {
                                Ok(data) => (Some(data), None),
                                Err(error) => (None, Some(error)),
                            };
                            let _ = replies.send(ToCompanion::Reply { id, data, error }).await;
                        });
                    }
                    ToDesktop::Unknown => {
                        let message = UNKNOWN_ASK.to_string();
                        write_msg(send, &ToCompanion::Error { message }).await?;
                    }
                    ToDesktop::Projects => {
                        let state = Arc::clone(&self.state);
                        let (projects, remote_control, abilities) = tokio::task::spawn_blocking(move || {
                            let abilities = Ability::ALL
                                .into_iter()
                                .filter_map(|a| Some((a.name().to_string(), state.allows(a)?)))
                                .collect();
                            (state.projects(), state.remote_control_enabled(), abilities)
                        })
                        .await
                        .unwrap_or_default();
                        write_msg(
                            send,
                            &ToCompanion::Projects {
                                projects,
                                remote_control,
                                abilities,
                            },
                        )
                        .await?;
                    }
                    ToDesktop::Start {
                        project_id,
                        kind,
                        task,
                        harness,
                    } => {
                        let result = if !self.state.remote_control_enabled() {
                            ToCompanion::ActionResult {
                                ok: false,
                                session: None,
                                message: "Fernsteuerung ist am Desktop deaktiviert.".into(),
                            }
                        } else {
                            let state = Arc::clone(&self.state);
                            let outcome = tokio::task::spawn_blocking(move || {
                                state.start_remote(
                                    &project_id,
                                    kind,
                                    &task,
                                    harness.as_deref(),
                                )
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()));
                            match outcome {
                                Ok(session) => ToCompanion::ActionResult {
                                    ok: true,
                                    session: Some(session),
                                    message: "Gestartet.".into(),
                                },
                                Err(message) => ToCompanion::ActionResult {
                                    ok: false,
                                    session: None,
                                    message,
                                },
                            }
                        };
                        write_msg(send, &result).await?;
                    }
                    ToDesktop::Stop { session } => {
                        let result = if !self.state.remote_control_enabled() {
                            ToCompanion::ActionResult {
                                ok: false,
                                session: Some(session),
                                message: "Fernsteuerung ist am Desktop deaktiviert.".into(),
                            }
                        } else {
                            let state = Arc::clone(&self.state);
                            let outcome = tokio::task::spawn_blocking(move || {
                                state.stop_session(session)
                            })
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()));
                            match outcome {
                                Ok(()) => ToCompanion::ActionResult {
                                    ok: true,
                                    session: Some(session),
                                    message: "Wird angehalten.".into(),
                                },
                                Err(message) => ToCompanion::ActionResult {
                                    ok: false,
                                    session: Some(session),
                                    message,
                                },
                            }
                        };
                        write_msg(send, &result).await?;
                    }
                    ToDesktop::Hello { .. } => {
                        return Err(LinkError::Protocol("doppeltes Hello".into()));
                    }
                },
                event = next_event(&mut events) => match event {
                    Ok((session, event)) => {
                        write_msg(send, &ToCompanion::Event { session, event }).await?;
                    }
                    // Zu langsam gelesen: alte Ereignisse fallen weg. Darunter
                    // kann eine Rückfrage oder ein Ende sein, deshalb der Stand.
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        write_msg(send, &self.status().await).await?;
                    }
                    Err(broadcast::error::RecvError::Closed) => events = None,
                },
            }
        }
    }
}

/// Einzige Stelle, an der sich entscheidet, ob eine Anfrage erlaubt ist.
fn respond(state: &dyn DesktopState, ask: serde_json::Value) -> Result<serde_json::Value, String> {
    let ask: Ask = serde_json::from_value(ask).map_err(|_| UNKNOWN_ASK.to_string())?;
    match state.allows(ask.needs()) {
        Some(true) => {
            let answer = state.ask(ask)?;
            // Eine zu lange Zeile würde die Verbindung trennen.
            let size = serde_json::to_string(&answer).map_or(0, |text| text.len());
            if size > MAX_LINE - 1024 {
                return Err("Das ist zu viel auf einmal fürs Handy.".into());
            }
            Ok(answer)
        }
        Some(false) => {
            Err("Das ist am Rechner nicht freigegeben. Du findest es dort unter „Handy“.".into())
        }
        None => Err(UNKNOWN_ASK.into()),
    }
}

async fn next_event(
    events: &mut Option<broadcast::Receiver<(u64, serde_json::Value)>>,
) -> Result<(u64, serde_json::Value), broadcast::error::RecvError> {
    match events {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sechs Gruppen zu vier Zeichen aus einem Alphabet ohne Verwechsler (~119 Bit).
fn random_code() -> String {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).expect("Zufallsquelle des Systems");
    let chars: Vec<char> = bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    chars
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_hat_sechs_gruppen() {
        let code = random_code();
        assert_eq!(code.len(), 29);
        assert_eq!(code.split('-').count(), 6);
        assert_ne!(code, random_code());
    }

    #[test]
    fn vergleich_in_konstanter_zeit() {
        assert!(constant_time_eq(b"ABCD", b"ABCD"));
        assert!(!constant_time_eq(b"ABCD", b"ABCE"));
        assert!(!constant_time_eq(b"ABC", b"ABCD"));
    }
}
