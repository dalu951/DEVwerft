//! Desktop-Seite: nimmt Verbindungen gekoppelter Geräte an und koppelt neue
//! Geräte nur mit gültigem Einmal-Code.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, watch};

use crate::error::LinkError;
use crate::protocol::{
    Ability, Ask, DesktopStatus, MAX_LINE, PausedWork, ProjectBrief, Reader, RemoteStartKind,
    SessionSummary, ToCompanion, ToDesktop, fits_line, write_msg,
};
use crate::ticket::Ticket;
use crate::{ALPN, Network, bind};

/// Nach so vielen falschen Codes wird die laufende Kopplung abgebrochen.
const MAX_WRONG_CODES: u32 = 5;
/// Zeitfenster und Limits für fehlgeschlagene Handshakes (Rate-Limit).
const RATE_WINDOW: Duration = Duration::from_secs(10);
const MAX_FAILED_HANDSHAKES: usize = 20;
const MAX_FAILED_PER_PEER: usize = 5;
const MAX_FAILED_PEERS: usize = 256;
/// Höchstzahl gleichzeitiger Verbindungen und Handshakes je Gerät.
const MAX_CONNECTIONS: usize = 32;
const MAX_PENDING_PER_PEER: usize = 4;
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

/// Zählt, wie oft sich etwas geändert hat, das ein verbundenes Handy ohne
/// Nachfrage wissen soll (ADR-0103).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct News {
    pub status: u64,
    pub projects: u64,
}

/// Was der Desktop dem Handy zeigt. Implementiert die App.
pub trait DesktopState: Send + Sync + 'static {
    fn sessions(&self) -> Vec<SessionSummary>;
    /// Arbeit, die an einer Nutzungsgrenze steht (ADR-0103).
    fn paused(&self) -> Vec<PausedWork> {
        Vec::new()
    }
    /// Zählt eine der Zahlen weiter, bekommt jedes verbundene Handy den neuen
    /// Stand.
    fn news(&self) -> watch::Receiver<News> {
        watch::channel(News::default()).1
    }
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
const REMOTE_CONTROL_DISABLED: &str = "Fernsteuerung ist am Desktop deaktiviert.";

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
    failed_by_peer: Mutex<HashMap<EndpointId, Vec<Instant>>>,
    pending: Mutex<HashMap<EndpointId, usize>>,
    total_connections: AtomicUsize,
    open: Mutex<HashMap<EndpointId, Vec<Connection>>>,
    on_change: OnDevicesChanged,
    state: Arc<dyn DesktopState>,
}

struct ConnectionPermit {
    inner: Arc<Inner>,
    remote: EndpointId,
}

impl ConnectionPermit {
    fn acquire(inner: &Arc<Inner>, remote: EndpointId) -> Option<Self> {
        let total = inner.total_connections.fetch_add(1, Ordering::AcqRel);
        if total >= MAX_CONNECTIONS {
            inner.total_connections.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        let mut pending = lock(&inner.pending);
        let count = pending.entry(remote).or_insert(0);
        if *count >= MAX_PENDING_PER_PEER {
            drop(pending);
            inner.total_connections.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        *count += 1;
        Some(Self {
            inner: Arc::clone(inner),
            remote,
        })
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        {
            let mut pending = lock(&self.inner.pending);
            if let Some(count) = pending.get_mut(&self.remote) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    pending.remove(&self.remote);
                }
            }
        }
        self.inner.total_connections.fetch_sub(1, Ordering::AcqRel);
    }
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
            failed_by_peer: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            total_connections: AtomicUsize::new(0),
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
    /// Feste Lock-Reihenfolge: erst `devices`, dann `open`.
    pub fn revoke(&self, id: &str) {
        let (devices, conns) = {
            let mut devices = lock(&self.inner.devices);
            devices.retain(|d| d.id != id);
            let conns = id
                .parse::<EndpointId>()
                .ok()
                .and_then(|key| lock(&self.inner.open).remove(&key))
                .unwrap_or_default();
            (devices.clone(), conns)
        };
        for conn in conns {
            conn.close(1u32.into(), b"entfernt");
        }
        (self.inner.on_change)(&devices);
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
        let Some(_permit) = ConnectionPermit::acquire(inner, remote) else {
            connection.close(3u32.into(), b"ueberlastet");
            return Ok(());
        };
        if !inner.is_known(remote) && inner.check_rate_limit(remote).is_err() {
            connection.close(3u32.into(), b"zu viele versuche");
            return Ok(());
        }
        let Ok(accepted) = tokio::time::timeout(HELLO_TIMEOUT, connection.accept_bi()).await else {
            if !inner.is_known(remote) {
                inner.note_failed_handshake(remote);
            }
            connection.close(2u32.into(), b"zeitueberschreitung");
            return Ok(());
        };
        let (mut send, recv) = accepted?;
        let mut recv = Reader::new(recv);

        let hello = tokio::time::timeout(HELLO_TIMEOUT, recv.next::<ToDesktop>()).await;
        let Ok(Ok(ToDesktop::Hello { device, code })) = hello else {
            if !inner.is_known(remote) {
                inner.note_failed_handshake(remote);
            }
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

        if !inner.register_open(remote, &connection) {
            connection.close(1u32.into(), b"entfernt");
            return Ok(());
        }
        let result = inner.serve(&mut send, &mut recv).await;
        if let Some(conns) = lock(&inner.open).get_mut(&remote) {
            conns.retain(|c| c.stable_id() != connection.stable_id());
        }
        let _ = result;
        Ok(())
    }
}

impl Inner {
    fn is_known(&self, remote: EndpointId) -> bool {
        let id = remote.to_string();
        lock(&self.devices).iter().any(|d| d.id == id)
    }

    /// Trägt eine Verbindung nur ein, wenn das Gerät noch gekoppelt ist.
    /// Feste Lock-Reihenfolge: erst `devices`, dann `open`.
    fn register_open(&self, remote: EndpointId, connection: &Connection) -> bool {
        let id = remote.to_string();
        let devices = lock(&self.devices);
        if !devices.iter().any(|d| d.id == id) {
            return false;
        }
        lock(&self.open)
            .entry(remote)
            .or_default()
            .push(connection.clone());
        true
    }

    fn check_rate_limit(&self, remote: EndpointId) -> Result<(), String> {
        let now = Instant::now();
        {
            let mut by_peer = lock(&self.failed_by_peer);
            by_peer.retain(|_, times| {
                times.retain(|t| now.duration_since(*t) < RATE_WINDOW);
                !times.is_empty()
            });
            if by_peer
                .get(&remote)
                .is_some_and(|times| times.len() >= MAX_FAILED_PER_PEER)
            {
                return Err("Zu viele fehlgeschlagene Versuche. Bitte kurz warten.".into());
            }
        }
        let mut failed = lock(&self.failed_handshakes);
        failed.retain(|t| now.duration_since(*t) < RATE_WINDOW);
        if failed.len() >= MAX_FAILED_HANDSHAKES {
            return Err("Zu viele fehlgeschlagene Versuche. Bitte kurz warten.".into());
        }
        Ok(())
    }

    fn note_failed_handshake(&self, remote: EndpointId) {
        let now = Instant::now();
        {
            let mut by_peer = lock(&self.failed_by_peer);
            by_peer.retain(|_, times| {
                times.retain(|t| now.duration_since(*t) < RATE_WINDOW);
                !times.is_empty()
            });
            if !by_peer.contains_key(&remote)
                && by_peer.len() >= MAX_FAILED_PEERS
                && let Some(oldest) = by_peer
                    .iter()
                    .min_by_key(|(_, times)| times.first().copied())
                    .map(|(k, _)| *k)
            {
                by_peer.remove(&oldest);
            }
            let times = by_peer.entry(remote).or_default();
            if times.len() < MAX_FAILED_PER_PEER {
                times.push(now);
            }
        }
        let mut failed = lock(&self.failed_handshakes);
        failed.retain(|t| now.duration_since(*t) < RATE_WINDOW);
        if failed.len() < MAX_FAILED_HANDSHAKES {
            failed.push(now);
        }
    }

    /// Lässt bekannte Geräte herein und koppelt neue nur mit gültigem Code.
    fn admit(&self, remote: EndpointId, device: &str, code: Option<&str>) -> Result<(), String> {
        let id = remote.to_string();
        if lock(&self.devices).iter().any(|d| d.id == id) {
            return Ok(());
        }
        self.check_rate_limit(remote)?;
        let Some(code) = code else {
            self.note_failed_handshake(remote);
            return Err("Dieses Gerät ist nicht gekoppelt.".into());
        };
        let mut pairing = lock(&self.pairing);
        let Some(active) = pairing.as_mut() else {
            self.note_failed_handshake(remote);
            return Err("Es läuft keine Kopplung.".into());
        };
        if active.until <= Instant::now() {
            *pairing = None;
            self.note_failed_handshake(remote);
            return Err("Der Kopplungscode ist abgelaufen.".into());
        }
        if !constant_time_eq(active.code.as_bytes(), code.as_bytes()) {
            active.wrong += 1;
            if active.wrong >= MAX_WRONG_CODES {
                *pairing = None;
            }
            self.note_failed_handshake(remote);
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
        let (sessions, paused) =
            tokio::task::spawn_blocking(move || (state.sessions(), state.paused()))
                .await
                .unwrap_or_default();
        fit_status(DesktopStatus {
            desktop: self.name.clone(),
            sessions,
            paused,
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
        let (replies, mut ready) = mpsc::channel::<Ready>(MAX_ASKS);
        let mut asking = 0;
        let mut telling = false;
        loop {
            tokio::select! {
                Some(ready) = ready.recv() => match ready {
                    Ready::Reply(reply) => {
                        asking -= 1;
                        write_msg(send, &reply).await?;
                    }
                    Ready::Projects(projects) => write_msg(send, &projects).await?,
                    // Erst jetzt zusammengestellt, damit er nie älter ist als
                    // eine Antwort, die das Handy schon hat.
                    Ready::Status => write_msg(send, &self.status().await).await?,
                },
                msg = recv.next::<ToDesktop>() => match msg? {
                    ToDesktop::Status => write_msg(send, &self.status().await).await?,
                    ToDesktop::Subscribe => {
                        events = Some(self.state.events());
                        if !telling {
                            telling = true;
                            let state = Arc::clone(&self.state);
                            tokio::spawn(tell_news(state.news(), state, replies.clone()));
                        }
                    }
                    ToDesktop::Answer { session, request, answer } => {
                        if !self.state.remote_control_enabled() {
                            write_msg(
                                send,
                                &ToCompanion::Error {
                                    message: REMOTE_CONTROL_DISABLED.into(),
                                },
                            )
                            .await?;
                            continue;
                        }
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
                            let reply = ToCompanion::Reply { id, data, error };
                            let _ = replies.send(Ready::Reply(reply)).await;
                        });
                    }
                    ToDesktop::Unknown => {
                        let message = UNKNOWN_ASK.to_string();
                        write_msg(send, &ToCompanion::Error { message }).await?;
                    }
                    ToDesktop::Projects => {
                        let projects = projects(Arc::clone(&self.state)).await;
                        write_msg(send, &projects).await?;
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
                                message: REMOTE_CONTROL_DISABLED.into(),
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
                                message: REMOTE_CONTROL_DISABLED.into(),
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
                    Ok((session, event)) => match fit_event(session, event) {
                        Some(msg) => write_msg(send, &msg).await?,
                        // Ein einzelnes zu großes Ereignis darf keine Reconnect-Schleife auslösen.
                        None => write_msg(send, &self.status().await).await?,
                    },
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

/// Was andere Aufgaben zum Verschicken bereitlegen.
enum Ready {
    Reply(ToCompanion),
    Projects(ToCompanion),
    /// Der Stand hat sich geändert.
    Status,
}

async fn projects(state: Arc<dyn DesktopState>) -> ToCompanion {
    let (projects, remote_control, abilities) = tokio::task::spawn_blocking(move || {
        let abilities = Ability::ALL
            .into_iter()
            .filter_map(|a| Some((a.name().to_string(), state.allows(a)?)))
            .collect();
        (state.projects(), state.remote_control_enabled(), abilities)
    })
    .await
    .unwrap_or_default();
    fit_projects(projects, remote_control, abilities)
}

fn truncate_chars(text: &mut String, max: usize) {
    if let Some((idx, _)) = text.char_indices().nth(max) {
        text.truncate(idx);
        text.push('…');
    }
}

fn fit_status(mut status: DesktopStatus) -> ToCompanion {
    #[derive(Serialize)]
    #[serde(tag = "type", rename_all = "kebab-case")]
    enum View<'a> {
        Status(&'a DesktopStatus),
    }
    let fits = |s: &DesktopStatus| fits_line(&View::Status(s));
    if fits(&status) {
        return ToCompanion::Status(status);
    }
    for i in 0..status.sessions.len() {
        status.sessions[i].progress.clear();
        if fits(&status) {
            return ToCompanion::Status(status);
        }
    }
    for i in 0..status.sessions.len() {
        truncate_chars(&mut status.sessions[i].task, 200);
        if fits(&status) {
            return ToCompanion::Status(status);
        }
    }
    while let Some(pos) = status.sessions.iter().rposition(|s| !s.running) {
        status.sessions.remove(pos);
        if fits(&status) {
            return ToCompanion::Status(status);
        }
    }
    for i in 0..status.paused.len() {
        truncate_chars(&mut status.paused[i].task, 200);
        if fits(&status) {
            return ToCompanion::Status(status);
        }
    }
    while !status.paused.is_empty() && !fits(&status) {
        status.paused.pop();
    }
    for i in 0..status.sessions.len() {
        status.sessions[i].open.clear();
        if fits(&status) {
            return ToCompanion::Status(status);
        }
    }
    while !status.sessions.is_empty() && !fits(&status) {
        status.sessions.pop();
    }
    if !fits(&status) {
        truncate_chars(&mut status.desktop, 60);
    }
    ToCompanion::Status(status)
}

fn fit_projects(
    mut projects: Vec<ProjectBrief>,
    remote_control: bool,
    abilities: BTreeMap<String, bool>,
) -> ToCompanion {
    #[derive(Serialize)]
    #[serde(tag = "type", rename_all = "kebab-case")]
    enum View<'a> {
        Projects {
            projects: &'a [ProjectBrief],
            remote_control: bool,
            abilities: &'a BTreeMap<String, bool>,
        },
    }
    let fits = |projects: &[ProjectBrief]| {
        fits_line(&View::Projects {
            projects,
            remote_control,
            abilities: &abilities,
        })
    };
    if !fits(&projects) {
        for i in 0..projects.len() {
            truncate_chars(&mut projects[i].name, 80);
            if let Some(branch) = &mut projects[i].branch {
                truncate_chars(branch, 80);
            }
            if fits(&projects) {
                break;
            }
        }
    }
    while !projects.is_empty() && !fits(&projects) {
        projects.pop();
    }
    ToCompanion::Projects {
        projects,
        remote_control,
        abilities,
    }
}

fn fit_event(session: u64, event: serde_json::Value) -> Option<ToCompanion> {
    let msg = ToCompanion::Event { session, event };
    fits_line(&msg).then_some(msg)
}

/// Legt Neues bereit, bis die Verbindung endet. Die Projekte stellt diese Aufgabe
/// selbst zusammen: In großen Repositories dauert das, und Ereignisse sollen
/// nicht darauf warten. Mehrere Änderungen in dieser Zeit werden zu einer.
async fn tell_news(
    mut news: watch::Receiver<News>,
    state: Arc<dyn DesktopState>,
    ready: mpsc::Sender<Ready>,
) {
    let mut told = *news.borrow_and_update();
    loop {
        tokio::select! {
            () = ready.closed() => return,
            changed = news.changed() => if changed.is_err() {
                return;
            },
        }
        let now = *news.borrow_and_update();
        if now.status != told.status && ready.send(Ready::Status).await.is_err() {
            return;
        }
        if now.projects != told.projects {
            let projects = projects(Arc::clone(&state)).await;
            if ready.send(Ready::Projects(projects)).await.is_err() {
                return;
            }
        }
        told = now;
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

    struct DummyState;

    impl DesktopState for DummyState {
        fn sessions(&self) -> Vec<SessionSummary> {
            Vec::new()
        }
        fn events(&self) -> broadcast::Receiver<(u64, serde_json::Value)> {
            broadcast::channel(1).1
        }
    }

    fn test_inner() -> Arc<Inner> {
        Arc::new(Inner {
            name: "Desktop".into(),
            devices: Mutex::new(Vec::new()),
            pairing: Mutex::new(None),
            failed_handshakes: Mutex::new(Vec::new()),
            failed_by_peer: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            total_connections: AtomicUsize::new(0),
            open: Mutex::new(HashMap::new()),
            on_change: Arc::new(|_| {}),
            state: Arc::new(DummyState),
        })
    }

    fn peer(seed: u8) -> EndpointId {
        SecretKey::from_bytes(&[seed; 32]).public()
    }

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

    #[test]
    fn bremse_trennt_geraete_und_deckelt_verbindungen() {
        let inner = test_inner();
        let (a, b) = (peer(1), peer(2));
        for _ in 0..MAX_FAILED_PER_PEER {
            inner.note_failed_handshake(a);
        }
        assert!(inner.check_rate_limit(a).is_err());
        assert!(inner.check_rate_limit(b).is_ok());

        let mut permits = Vec::new();
        for _ in 0..MAX_PENDING_PER_PEER {
            permits.push(ConnectionPermit::acquire(&inner, a).unwrap());
        }
        assert!(ConnectionPermit::acquire(&inner, a).is_none());
        assert!(ConnectionPermit::acquire(&inner, b).is_some());
        drop(permits);
        assert!(ConnectionPermit::acquire(&inner, a).is_some());
    }

    #[test]
    fn zu_grosse_status_projekte_und_ereignisse_werden_gekuerzt() {
        let huge = "x".repeat(MAX_LINE);
        let status = DesktopStatus {
            desktop: "Desktop".into(),
            sessions: vec![SessionSummary {
                id: 1,
                task: "Aufgabe".into(),
                running: true,
                flow: false,
                conversation: None,
                open: Vec::new(),
                progress: vec![serde_json::json!({ "text": huge })],
            }],
            paused: Vec::new(),
        };
        assert!(fits_line(&fit_status(status)));

        let projects: Vec<ProjectBrief> = (0..5)
            .map(|i| ProjectBrief {
                id: format!("p{i}"),
                name: "N".repeat(MAX_LINE / 2),
                ..ProjectBrief::default()
            })
            .collect();
        assert!(fits_line(&fit_projects(projects, false, BTreeMap::new())));

        assert!(fit_event(1, serde_json::json!({ "text": "x".repeat(MAX_LINE) })).is_none());
        assert!(fit_event(1, serde_json::json!({ "text": "ok" })).is_some());
    }
}
