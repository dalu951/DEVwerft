//! Anfragen an ein Modell mit gestreamter Antwort. Anders als bei
//! [`crate::forge::HttpClient`] zählt hier, wann welcher Teil ankommt, und eine
//! Anfrage muss sich mitten im Warten anhalten lassen: Trennt DEVwerft die
//! Verbindung, hört auch der Server auf zu rechnen.

use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport,
};

use super::talk::{Collector, Message, Reply, Tool, body, path};
use crate::models::profile::ApiKind;

/// So oft wird beim Warten nachgesehen, ob angehalten wurde.
const TICK: Duration = Duration::from_millis(200);
/// Mehr liest die Probe nie. Kein Testauftrag braucht auch nur annähernd so viel.
const MAX_REPLY: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalkError {
    Stopped,
    TimedOut,
    Status(u16),
    Network(String),
}

pub struct Endpoint {
    pub api: ApiKind,
    /// Geprüfte Basisadresse, siehe [`crate::models::normalize_base_url`].
    pub base: String,
    pub key: String,
    pub model: String,
    pub stop: Arc<AtomicBool>,
}

impl Endpoint {
    pub fn ask(
        &self,
        messages: &[Message],
        tools: &[Tool],
        max_tokens: u32,
        limit: Duration,
    ) -> Result<Reply, TalkError> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(TalkError::Stopped);
        }
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(limit))
            .http_status_as_error(false)
            .max_redirects(0)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build();
        let connector = DefaultConnector::new().chain(Stoppable {
            stop: Arc::clone(&self.stop),
            silence: None,
        });
        let agent = ureq::Agent::with_parts(config, connector, DefaultResolver::default());

        let mut call = agent
            .post(format!("{}{}", self.base, path(self.api)))
            .header("Authorization", format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream");
        if self.api == ApiKind::Anthropic {
            call = call
                .header("x-api-key", &self.key)
                .header("anthropic-version", "2023-06-01");
        }
        let sent = Instant::now();
        let response = call
            .send(body(self.api, &self.model, messages, tools, max_tokens).to_string())
            .map_err(|err| self.sort(err))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(TalkError::Status(status));
        }

        let mut collector = Collector::new(self.api, sent);
        let mut reader = BufReader::new(response.into_body().into_reader().take(MAX_REPLY));
        let mut line = Vec::new();
        loop {
            line.clear();
            let read = reader
                .read_until(b'\n', &mut line)
                .map_err(|err| self.sort(ureq::Error::from(err)))?;
            if read == 0 || collector.line(&String::from_utf8_lossy(&line)) {
                break;
            }
        }
        collector.finish()
    }

    fn sort(&self, err: ureq::Error) -> TalkError {
        if self.stop.load(Ordering::Relaxed) {
            return TalkError::Stopped;
        }
        match err {
            ureq::Error::Timeout(_) => TalkError::TimedOut,
            other => TalkError::Network(other.to_string()),
        }
    }
}

/// Hängt sich hinter die fertige Verbindung (auch mit TLS) und wartet in
/// kurzen Schritten.
#[derive(Debug)]
pub struct Stoppable {
    pub stop: Arc<AtomicBool>,
    /// So lange darf die Gegenseite schweigen, auch mitten in der Antwort.
    pub silence: Option<Duration>,
}

impl<In: Transport> Connector<In> for Stoppable {
    type Out = StoppableTransport<In>;

    fn connect(
        &self,
        _details: &ConnectionDetails,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        Ok(chained.map(|inner| StoppableTransport {
            inner,
            stop: Arc::clone(&self.stop),
            silence: self.silence,
        }))
    }
}

#[derive(Debug)]
pub struct StoppableTransport<T> {
    inner: T,
    stop: Arc<AtomicBool>,
    silence: Option<Duration>,
}

impl<T: Transport> Transport for StoppableTransport<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let started = Instant::now();
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(std::io::Error::other("angehalten").into());
            }
            if self.silence.is_some_and(|limit| started.elapsed() > limit) {
                return Err(ureq::Error::Timeout(timeout.reason));
            }
            let left = timeout.after.saturating_sub(started.elapsed());
            let step = NextTimeout {
                after: left.min(TICK).into(),
                ..timeout
            };
            match self.inner.await_input(step) {
                Err(err) if left > TICK && is_timeout(&err) => {}
                other => return other,
            }
        }
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}

/// Mit TLS steckt das Zeitlimit in einem Ein-/Ausgabefehler.
pub fn is_timeout(err: &ureq::Error) -> bool {
    match err {
        ureq::Error::Timeout(_) => true,
        ureq::Error::Io(err) => {
            err.kind() == std::io::ErrorKind::TimedOut
                || err
                    .get_ref()
                    .and_then(|inner| inner.downcast_ref::<ureq::Error>())
                    .is_some_and(is_timeout)
        }
        _ => false,
    }
}
