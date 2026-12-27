//! Ein Produkt für kurze Zeit am eigenen Handy ansehen (ADR-0109).
//!
//! - [`Share`] liefert einen vorbereiteten Stand im Heimnetz aus: nur lesend, nur
//!   mit dem Code aus der Adresse und nur bis zum Ablauf.
//! - [`networks`] nennt die eigenen Netze, über die ein Handy den Rechner erreicht.

mod network;

use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::publish::Site;
use crate::trial::serve::Call;

pub use network::{Network, networks};

/// So viele Anfragen werden gleichzeitig beantwortet.
const MOST: usize = 64;
/// Nach dem Ruhezustand fällt der Ablauf spätestens so bald auf.
const GLANCE: Duration = Duration::from_secs(5);

struct Gate {
    site: Arc<Site>,
    address: SocketAddr,
    code: String,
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
    }

    fn cookie(&self) -> String {
        // Cookies gelten für alle Ports einer Adresse, deshalb je Port ein Name.
        format!("devwerft-{}={}", self.address.port(), self.code)
    }

    fn answer(&self, stream: TcpStream) -> io::Result<()> {
        let call = Call::read(stream)?;
        // Ein fremder Name zeigt auf diesen Rechner: Eine andere Seite versucht mitzulesen.
        if !self.open() || call.host != self.address.to_string() {
            return call.reply("421 Misdirected Request", &[], "text/plain", b"421");
        }
        if call.target.trim_matches('/') == self.code {
            let cookie = format!("{}; Path=/; HttpOnly; SameSite=Lax", self.cookie());
            if !self.visited.swap(true, Ordering::Relaxed) {
                (self.changed)();
            }
            let headers = [("Location", "/"), ("Set-Cookie", cookie.as_str())];
            return call.reply("303 See Other", &headers, "text/plain", b"");
        }
        if !call.cookie.split(';').any(|c| c.trim() == self.cookie()) {
            let kind = "text/html; charset=utf-8";
            return call.reply("403 Forbidden", &[], kind, self.refusal.as_bytes());
        }
        let file = self.site.file(&call.target);
        call.file(file.as_deref())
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

/// Ein Produkt, das gerade im Heimnetz offen ist. Endet spätestens mit diesem Wert.
pub struct Share {
    gate: Arc<Gate>,
}

impl Share {
    /// Öffnet `site` an genau einer Adresse dieses Rechners. `refusal` ist die Seite
    /// für alle ohne Code, `changed` meldet den ersten Besuch und das Ende.
    pub fn open(
        site: Arc<Site>,
        address: Ipv4Addr,
        limit: Duration,
        refusal: String,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind((address, 0))?;
        let mut code = [0u8; 16];
        getrandom::fill(&mut code).map_err(io::Error::other)?;
        let gate = Arc::new(Gate {
            site,
            address: listener.local_addr()?,
            code: code.iter().map(|b| format!("{b:02x}")).collect(),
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
                    let _ = gate.answer(stream);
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
        format!("http://{}/{}", self.gate.address, self.gate.code)
    }

    pub fn address(&self) -> Ipv4Addr {
        match self.gate.address {
            SocketAddr::V4(address) => *address.ip(),
            SocketAddr::V6(_) => Ipv4Addr::UNSPECIFIED,
        }
    }

    pub fn site(&self) -> &Arc<Site> {
        &self.gate.site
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
