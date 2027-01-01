//! Ein Produkt für kurze Zeit am eigenen Handy ansehen (ADR-0109, ADR-0133).
//!
//! - [`Share`] liefert einen vorbereiteten Stand im Heimnetz aus: nur lesend, nur
//!   mit dem Code aus der Adresse und nur bis zum Ablauf.
//! - [`Product`] ist ein Produkt mit eigener Datenbank. Es läuft mit einer Kopie der
//!   Einträge oder leer, und der Code schaltet genau ein Gerät frei.
//! - [`networks`] nennt die eigenen Netze, über die ein Handy den Rechner erreicht.

mod network;
mod product;
mod relay;

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::publish::Site;
use crate::trial::serve::Call;

pub use network::{Network, networks};
pub use product::{Product, ProductError};

/// So viele Anfragen werden gleichzeitig beantwortet.
const MOST: usize = 64;
/// Nach dem Ruhezustand fällt der Ablauf spätestens so bald auf.
const GLANCE: Duration = Duration::from_secs(5);

/// Was das Handy zu sehen bekommt.
pub enum Content {
    /// Fertige Dateien, nur lesend.
    Page(Arc<Site>),
    /// Ein laufendes Produkt mit eigenen Daten.
    Product(Box<Product>),
}

/// Wer hinein darf.
struct Access {
    code: String,
    /// Nur bei einem Produkt mit Daten: das Gerät, das den Code zuerst benutzt hat.
    device: Option<Device>,
}

struct Device {
    key: String,
    from: IpAddr,
}

/// 128 zufällige Bit.
fn secret() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

struct Gate {
    content: Content,
    address: SocketAddr,
    access: Mutex<Access>,
    /// Offene Verbindungen, um sie beim Beenden zu kappen.
    streams: Mutex<HashMap<usize, TcpStream>>,
    next: AtomicUsize,
    /// Beide Uhren zählen: Die eine steht im Ruhezustand, die andere lässt sich verstellen.
    ends: (Instant, SystemTime),
    closed: Mutex<bool>,
    wake: Condvar,
    visited: AtomicBool,
    active: AtomicUsize,
    /// Was jemand ohne gültigen Code liest.
    refusal: String,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Gate {
    fn open(&self) -> bool {
        !*self.closed.lock().unwrap_or_else(|e| e.into_inner())
            && Instant::now() < self.ends.0
            && SystemTime::now() < self.ends.1
    }

    fn close(&self) {
        *self.closed.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.wake.notify_all();
        self.cut();
        if let Content::Product(product) = &self.content {
            product.stop();
        }
    }

    /// Kappt alles, was gerade läuft.
    fn cut(&self) {
        let streams = std::mem::take(&mut *self.streams.lock().unwrap_or_else(|e| e.into_inner()));
        for stream in streams.into_values() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn access(&self) -> MutexGuard<'_, Access> {
        self.access.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cookie(&self, key: &str) -> String {
        // Cookies gelten für alle Ports einer Adresse, deshalb je Port ein Name.
        format!("devwerft-{}={key}", self.address.port())
    }

    /// Das Cookie, mit dem dieses Gerät hinein darf, falls es das schon hat.
    fn known(&self, cookies: &str, from: IpAddr) -> Option<String> {
        let own = {
            let access = self.access();
            match (&self.content, &access.device) {
                (Content::Page(_), _) => self.cookie(&access.code),
                (Content::Product(_), Some(d)) if d.from == from => self.cookie(&d.key),
                (Content::Product(_), _) => return None,
            }
        };
        cookies.split(';').any(|c| c.trim() == own).then_some(own)
    }

    /// Löst den Code ein. Bei einem Produkt mit Daten geht das genau einmal, und ins
    /// Cookie kommt ein neues Geheimnis: Wer den Code noch hat, kommt damit nicht weiter.
    fn redeem(&self, code: &str, from: IpAddr) -> io::Result<Option<String>> {
        let mut access = self.access();
        if access.code != code {
            return Ok(None);
        }
        if let Content::Page(_) = self.content {
            return Ok(Some(self.cookie(code)));
        }
        if access.device.is_some() {
            return Ok(None);
        }
        let key = secret()?;
        let cookie = self.cookie(&key);
        access.device = Some(Device { key, from });
        Ok(Some(cookie))
    }

    fn serve(&self, stream: TcpStream) -> io::Result<()> {
        let _client = Tracked::insert(self, &stream)?;
        self.answer(stream)
    }

    fn answer(&self, stream: TcpStream) -> io::Result<()> {
        let from = stream.peer_addr()?.ip();
        let call = Call::read(stream)?;
        // Ein fremder Name zeigt auf diesen Rechner: Eine andere Seite versucht mitzulesen.
        if !self.open() || call.host != self.address.to_string() {
            return call.reply("421 Misdirected Request", &[], "text/plain", b"421");
        }
        let known = self.known(&call.cookie, from);
        let code = call.target.trim_matches('/').to_string();
        // Was ein Browser nur vorab lädt, hat noch niemand geöffnet.
        let early = ["sec-purpose", "purpose"].iter().any(|name| {
            call.header(name)
                .is_some_and(|value| value.contains("prefetch"))
        });
        let entered = match &known {
            Some(own) if self.access().code == code => Some(own.clone()),
            None if call.method == "GET" && !early => self.redeem(&code, from)?,
            _ => None,
        };
        if let Some(own) = entered {
            let cookie = format!("{own}; Path=/; HttpOnly; SameSite=Lax");
            if !self.visited.swap(true, Ordering::Relaxed) {
                (self.changed)();
            }
            let headers = [("Location", "/"), ("Set-Cookie", cookie.as_str())];
            return call.reply("303 See Other", &headers, "text/plain", b"");
        }
        let Some(own) = known else {
            let kind = "text/html; charset=utf-8";
            return call.reply("403 Forbidden", &[], kind, self.refusal.as_bytes());
        };
        match &self.content {
            Content::Page(site) => {
                let file = site.file(&call.target);
                call.file(file.as_deref())
            }
            Content::Product(product) => {
                // Das Produkt sieht das Handy als eigenen Rechner. Ob eine fremde Seite
                // dahintersteckt, lässt sich deshalb nur hier erkennen.
                let home = format!("http://{}", self.address);
                if call.header("origin").is_some_and(|origin| origin != home) {
                    return call.reply("403 Forbidden", &[], "text/plain", b"403");
                }
                relay::relay(call, product.address(), &own, |backend| {
                    Tracked::insert(self, backend)
                })
            }
        }
    }

    /// Wartet bis zum Ablauf oder Beenden und weckt dann den lauschenden Faden.
    fn watch(&self) {
        while self.open() {
            let closed = self.closed.lock().unwrap_or_else(|e| e.into_inner());
            if !*closed {
                let rest = self.ends.0.saturating_duration_since(Instant::now());
                drop(self.wake.wait_timeout(closed, rest.min(GLANCE)));
            }
        }
        self.close();
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
    }
}

/// Hält eine offene Verbindung (Client oder Produkt) in `Gate::streams`, damit
/// `close()`/`cut()` sie auch bei Abbruch oder Panic sicher kappt.
struct Tracked<'a> {
    gate: &'a Gate,
    id: usize,
}

impl<'a> Tracked<'a> {
    fn insert(gate: &'a Gate, stream: &TcpStream) -> io::Result<Self> {
        let id = gate.next.fetch_add(1, Ordering::Relaxed);
        let copy = stream.try_clone()?;
        gate.streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, copy);
        // Falls `close()`/`cut()` genau während `try_clone()` lief, sofort schließen.
        if !gate.open()
            && let Some(stream) = gate
                .streams
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id)
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
        Ok(Self { gate, id })
    }
}

impl Drop for Tracked<'_> {
    fn drop(&mut self) {
        self.gate
            .streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

/// Ein Produkt, das gerade im Heimnetz offen ist. Endet spätestens mit diesem Wert.
pub struct Share {
    gate: Arc<Gate>,
}

impl Share {
    /// Öffnet `content` an genau einer Adresse dieses Rechners. `refusal` ist die Seite
    /// für alle ohne Code, `changed` meldet den ersten Besuch und das Ende.
    pub fn open(
        content: Content,
        address: Ipv4Addr,
        limit: Duration,
        refusal: String,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind((address, 0))?;
        let gate = Arc::new(Gate {
            content,
            address: listener.local_addr()?,
            access: Mutex::new(Access {
                code: secret()?,
                device: None,
            }),
            streams: Mutex::default(),
            next: AtomicUsize::new(0),
            ends: (Instant::now() + limit, SystemTime::now() + limit),
            closed: Mutex::new(false),
            wake: Condvar::new(),
            visited: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            refusal,
            changed: Box::new(changed),
        });
        let timer = Arc::clone(&gate);
        std::thread::spawn(move || timer.watch());
        let listening = Arc::clone(&gate);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if !listening.open() {
                    break;
                }
                let Ok(stream) = stream else {
                    // Etwa zu viele offene Dateien: kurz warten statt im Kreis zu laufen.
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                if listening.active.fetch_add(1, Ordering::Relaxed) >= MOST {
                    listening.active.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let gate = Arc::clone(&listening);
                std::thread::spawn(move || {
                    let _ = gate.serve(stream);
                    gate.active.fetch_sub(1, Ordering::Relaxed);
                });
            }
            drop(listener);
            (listening.changed)();
        });
        Ok(Self { gate })
    }

    /// Die Adresse samt Code. Wer sie hat, darf hinein.
    pub fn url(&self) -> String {
        format!("http://{}/{}", self.gate.address, self.gate.access().code)
    }

    /// Gibt einen neuen Code aus und sperrt das bisherige Gerät aus. Das Produkt läuft
    /// weiter, Eingaben bleiben also da.
    pub fn renew(&self) -> io::Result<()> {
        let code = secret()?;
        *self.gate.access() = Access { code, device: None };
        self.gate.visited.store(false, Ordering::Relaxed);
        self.gate.cut();
        Ok(())
    }

    pub fn address(&self) -> Ipv4Addr {
        match self.gate.address {
            SocketAddr::V4(address) => *address.ip(),
            SocketAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
        }
    }

    pub fn site(&self) -> &Arc<Site> {
        match &self.gate.content {
            Content::Page(site) => site,
            Content::Product(product) => product.site(),
        }
    }

    /// Das laufende Produkt, falls es eigene Daten hat.
    pub fn product(&self) -> Option<&Product> {
        match &self.gate.content {
            Content::Page(_) => None,
            Content::Product(product) => Some(product),
        }
    }

    pub fn is_open(&self) -> bool {
        self.gate.open()
    }

    /// Hat schon jemand den Code benutzt?
    pub fn visited(&self) -> bool {
        self.gate.visited.load(Ordering::Relaxed)
    }

    /// Ende in Sekunden seit 1970.
    pub fn until(&self) -> i64 {
        self.gate
            .ends
            .1
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.gate.close();
    }
}
