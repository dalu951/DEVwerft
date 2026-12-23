//! Rücksicht auf die Dienste: Wartezeiten einhalten und unveränderte Antworten
//! nicht noch einmal laden (ADR-0060). Das Gedächtnis gilt für die ganze App,
//! liegt nur im Arbeitsspeicher und kennt Tokens nur als Prüfsumme.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::error::ForgeError;
use super::http::{HttpClient, HttpRequest, HttpResponse, Method, UreqClient};
use super::limits::{limited, retry_after};

/// So lange wartet die App still, statt einen Fehler zu melden.
const MAX_NAP: i64 = 5;
const MAX_TRIES: u32 = 3;
/// Länger sperrt sich die App nie selbst, auch wenn ein Dienst Unsinn meldet.
const MAX_BLOCK: i64 = 60 * 60;
const CACHE_BYTES: usize = 32 * 1024 * 1024;
const ENTRY_BYTES: usize = 4 * 1024 * 1024;

type Key = [u8; 32];

struct Pause {
    until: i64,
    /// `false`: Der Dienst bremst nur, nimmt aber weiter an (Azure DevOps).
    blocked: bool,
}

struct Entry {
    etag: String,
    response: HttpResponse,
    used: u64,
}

#[derive(Default)]
struct State {
    pauses: HashMap<Key, Pause>,
    cache: HashMap<Key, Entry>,
    bytes: usize,
    clock: u64,
}

/// Was die App über die Dienste weiß, geteilt zwischen allen Aufrufen.
#[derive(Default)]
pub struct ForgeMemory(Mutex<State>);

impl ForgeMemory {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cached(&self, key: &Key) -> Option<(String, HttpResponse)> {
        let mut state = self.state();
        state.clock += 1;
        let clock = state.clock;
        let entry = state.cache.get_mut(key)?;
        entry.used = clock;
        Some((entry.etag.clone(), entry.response.clone()))
    }

    fn store(&self, key: Key, response: &HttpResponse) {
        let mut state = self.state();
        if let Some(old) = state.cache.remove(&key) {
            state.bytes -= old.response.body.len();
        }
        let no_store = response
            .header("cache-control")
            .is_some_and(|c| c.to_ascii_lowercase().contains("no-store"));
        let size = response.body.len();
        let Some(etag) = response.header("etag").filter(|_| !no_store) else {
            return;
        };
        if size > ENTRY_BYTES {
            return;
        }
        while state.bytes + size > CACHE_BYTES {
            let Some(oldest) = state
                .cache
                .iter()
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| *k)
            else {
                break;
            };
            if let Some(old) = state.cache.remove(&oldest) {
                state.bytes -= old.response.body.len();
            }
        }
        state.clock += 1;
        let entry = Entry {
            etag: etag.to_string(),
            response: response.clone(),
            used: state.clock,
        };
        state.bytes += size;
        state.cache.insert(key, entry);
    }
}

static MEMORY: LazyLock<Arc<ForgeMemory>> = LazyLock::new(Arc::default);

type Now = Box<dyn Fn() -> i64 + Send + Sync>;
type Sleep = Box<dyn Fn(Duration) + Send + Sync>;

/// HTTP-Client für Git-Dienste. Alle Aufrufe an Dienste laufen hierüber, nicht
/// direkt über [`UreqClient`].
pub struct PoliteClient<H: HttpClient = UreqClient> {
    inner: H,
    memory: Arc<ForgeMemory>,
    now: Now,
    sleep: Sleep,
}

impl Default for PoliteClient {
    fn default() -> Self {
        Self::new(UreqClient::default(), Arc::clone(&MEMORY))
    }
}

impl<H: HttpClient> PoliteClient<H> {
    pub fn new(inner: H, memory: Arc<ForgeMemory>) -> Self {
        Self {
            inner,
            memory,
            now: Box::new(|| chrono::Utc::now().timestamp()),
            sleep: Box::new(std::thread::sleep),
        }
    }

    /// Eigene Uhr, damit Tests nicht warten.
    pub fn with_clock(
        mut self,
        now: impl Fn() -> i64 + Send + Sync + 'static,
        sleep: impl Fn(Duration) + Send + Sync + 'static,
    ) -> Self {
        self.now = Box::new(now);
        self.sleep = Box::new(sleep);
        self
    }

    /// Wartet eine kurze Pause ab. Dauert eine Sperre länger, geht gar keine
    /// Anfrage hinaus: Weiterfragen kann bei GitHub zum Ausschluss führen.
    fn respect(&self, key: &Key) -> Result<(), ForgeError> {
        let now = (self.now)();
        let (until, blocked) = {
            let mut state = self.memory.state();
            state.pauses.retain(|_, p| p.until > now);
            match state.pauses.get(key) {
                Some(p) => (p.until, p.blocked),
                None => return Ok(()),
            }
        };
        if blocked && until - now > MAX_NAP {
            return Err(ForgeError::RateLimited { until: Some(until) });
        }
        (self.sleep)(Duration::from_secs((until - now).min(MAX_NAP) as u64));
        Ok(())
    }

    fn pause(&self, key: Key, until: i64, blocked: bool) {
        let until = until.min((self.now)() + MAX_BLOCK);
        self.memory
            .state()
            .pauses
            .insert(key, Pause { until, blocked });
    }
}

impl<H: HttpClient> HttpClient for PoliteClient<H> {
    fn send(&self, mut request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        let auth = header(&request, "Authorization").to_string();
        let host = digest(&[&auth, origin(&request.url)]);
        let page = digest(&[&auth, &request.url]);
        let get = request.method == Method::Get;
        // Protokolle sind groß und liegen oft bei einem anderen Speicherdienst.
        let cached = (get && header(&request, "Accept") == "application/json")
            .then(|| self.memory.cached(&page));
        if let Some(Some((etag, _))) = &cached {
            request
                .headers
                .push(("If-None-Match".to_string(), etag.clone()));
        }
        let mut tries = 0;
        loop {
            self.respect(&host)?;
            let response = self.inner.send(request.clone())?;
            tries += 1;
            let now = (self.now)();
            if let Some(limit) = limited(&response, now) {
                if let Some(until) = limit.until {
                    self.pause(host, until, true);
                    if get && tries < MAX_TRIES {
                        continue;
                    }
                }
                return Ok(response);
            }
            if let Some(until) = retry_after(&response, now)
                && response.status < 300
            {
                self.pause(host, until, false);
            }
            return Ok(match (response.status, cached) {
                (304, Some(Some((_, known)))) => known,
                (200, Some(_)) => {
                    self.memory.store(page, &response);
                    response
                }
                _ => response,
            });
        }
    }

    fn upload(&self, request: HttpRequest, content: &[u8]) -> Result<HttpResponse, ForgeError> {
        self.inner.upload(request, content)
    }
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> &'a str {
    request
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map_or("", |(_, v)| v)
}

/// `https://host:port` einer Adresse.
fn origin(url: &str) -> &str {
    let start = url.find("://").map_or(0, |i| i + 3);
    let end = url[start..]
        .find(['/', '?', '#'])
        .map_or(url.len(), |i| start + i);
    &url[..end]
}

fn digest(parts: &[&str]) -> Key {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update((part.len() as u64).to_le_bytes());
        hash.update(part.as_bytes());
    }
    hash.finalize().into()
}
