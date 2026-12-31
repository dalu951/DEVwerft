//! Verbindung zu einem Server des Nutzers: für den Webspace (ADR-0044) und den
//! eigenen Server (ADR-0163). Das Passwort geht nur an den Server, dessen
//! Schlüssel beim ersten Verbinden gemerkt wurde.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::HashAlg;
use russh::{Channel, ChannelMsg};

use super::host::PublishError;

const CONNECT: Duration = Duration::from_secs(20);
/// Mehr Ausgabe braucht niemand, dort könnte sonst beliebig viel kommen.
const MAX_OUTPUT: usize = 256 * 1024;

/// Wohin und als wer.
#[derive(Debug, Clone, Copy)]
pub(super) struct Access<'a> {
    pub host: &'a str,
    pub port: u16,
    pub user: &'a str,
    /// Fehlt nur beim ersten Verbinden.
    pub fingerprint: Option<&'a str>,
}

/// Lässt nur den bekannten Server durch und merkt sich, wer geantwortet hat.
pub(super) struct Doorman {
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Doorman {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false);
        };
        let print = key.fingerprint(HashAlg::Sha256).to_string();
        let fits = self.expected.as_ref().is_none_or(|e| *e == print);
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(print);
        }
        Ok(fits)
    }
}

/// Eine angemeldete Verbindung. Mit ihr endet auch alles, was darüber läuft.
pub(super) struct Ssh {
    handle: Handle<Doorman>,
    pub fingerprint: String,
}

/// Was ein Befehl auf dem Server ergab.
#[derive(Debug, Clone, Default)]
pub(super) struct Output {
    /// `None`, wenn die Verbindung vorher abriss.
    pub code: Option<u32>,
    pub out: String,
    pub err: String,
}

pub(super) fn server(err: impl std::fmt::Display) -> PublishError {
    PublishError::Server(err.to_string())
}

/// Führt die Übertragung auf einem eigenen, kurzlebigen Ablauf aus.
pub(super) fn wait<T>(
    work: impl Future<Output = Result<T, PublishError>>,
) -> Result<T, PublishError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(server)?
        .block_on(work)
}

/// Bereinigt Server und Benutzername, ohne sie umzudeuten.
pub(super) fn login(host: &str, user: &str) -> Result<(String, String), PublishError> {
    let host = host.trim();
    let host = ["sftp://", "ssh://"]
        .iter()
        .fold(host, |host, scheme| host.trim_start_matches(scheme));
    let user = user.trim();
    let host_ok = host
        .chars()
        .all(|c| c.is_alphanumeric() || ".-:".contains(c));
    if host.is_empty() || !host_ok {
        return Err(PublishError::Local(
            "Der Server heißt meist so ähnlich wie „ssh.anbieter.de“.".into(),
        ));
    }
    if user.is_empty() {
        return Err(PublishError::Local("Der Benutzername fehlt.".into()));
    }
    Ok((host.to_string(), user.to_string()))
}

async fn in_time<T>(
    host: &str,
    work: impl Future<Output = Result<T, PublishError>>,
) -> Result<T, PublishError> {
    tokio::time::timeout(CONNECT, work)
        .await
        .map_err(|_| PublishError::Server(format!("{host} antwortet nicht.")))?
}

async fn dial(access: Access<'_>) -> Result<Ssh, PublishError> {
    let seen = Arc::new(Mutex::new(None));
    let doorman = Doorman {
        expected: access.fingerprint.map(str::to_string),
        seen: Arc::clone(&seen),
    };
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(15));
    config.nodelay = true;
    let handle = client::connect(Arc::new(config), (access.host, access.port), doorman)
        .await
        .map_err(|err| match err {
            russh::Error::UnknownKey => PublishError::HostKey,
            err => PublishError::Server(format!("Keine Verbindung zu {}: {err}", access.host)),
        })?;
    let fingerprint = seen.lock().ok().and_then(|mut s| s.take());
    Ok(Ssh {
        handle,
        fingerprint: fingerprint.unwrap_or_default(),
    })
}

/// Womit sich der Server ausweist. Dabei geht weder Name noch Passwort hinaus.
pub(super) async fn greet(host: &str, port: u16) -> Result<String, PublishError> {
    let access = Access {
        host,
        port,
        user: "",
        fingerprint: None,
    };
    in_time(host, dial(access)).await.map(|ssh| ssh.fingerprint)
}

pub(super) async fn open(access: Access<'_>, password: &str) -> Result<Ssh, PublishError> {
    in_time(access.host, async {
        let mut ssh = dial(access).await?;
        let login = ssh
            .handle
            .authenticate_password(access.user, password)
            .await
            .map_err(server)?;
        if !login.success() {
            return Err(PublishError::Login);
        }
        Ok(ssh)
    })
    .await
}

impl Ssh {
    pub(super) async fn channel(&self) -> Result<Channel<client::Msg>, PublishError> {
        self.handle.channel_open_session().await.map_err(server)
    }

    /// Führt einen Befehl aus und gibt ihm `input` auf den Weg.
    pub(super) async fn run(
        &self,
        command: &str,
        input: Vec<u8>,
        limit: Duration,
    ) -> Result<Output, PublishError> {
        let mut out = Vec::new();
        let mut done = self
            .pour(command, input, limit, &mut |data| {
                keep(&mut out, data);
                Ok(())
            })
            .await?;
        done.out = String::from_utf8_lossy(&out).into_owned();
        Ok(done)
    }

    /// Wie [`Ssh::run`], gibt die Ausgabe aber Stück für Stück an `sink` weiter.
    pub(super) async fn pour(
        &self,
        command: &str,
        input: Vec<u8>,
        limit: Duration,
        sink: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
    ) -> Result<Output, PublishError> {
        let mut channel = self.channel().await?;
        channel.exec(true, command).await.map_err(server)?;
        let work = async {
            // Beendet sich der Befehl vorzeitig, scheitert nur das Senden. Warum, sagt er selbst.
            let _ = channel.data(input.as_slice()).await;
            let _ = channel.eof().await;
            let mut done = Output::default();
            let mut err = Vec::new();
            while let Some(message) = channel.wait().await {
                match message {
                    ChannelMsg::Data { data } => {
                        sink(&data).map_err(|e| PublishError::Local(e.to_string()))?;
                    }
                    ChannelMsg::ExtendedData { data, .. } => keep(&mut err, &data),
                    ChannelMsg::ExitStatus { exit_status } => done.code = Some(exit_status),
                    _ => {}
                }
            }
            done.err = String::from_utf8_lossy(&err).into_owned();
            Ok(done)
        };
        tokio::time::timeout(limit, work)
            .await
            .map_err(|_| PublishError::Server("Das dauerte zu lange.".into()))?
    }
}

fn keep(all: &mut Vec<u8>, more: &[u8]) {
    let room = MAX_OUTPUT.saturating_sub(all.len());
    all.extend_from_slice(&more[..more.len().min(room)]);
}
