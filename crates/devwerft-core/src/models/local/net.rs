//! Anfragen an Ollama und die Downloads. Alles lässt sich mitten im Warten
//! anhalten, und ein abgebrochener Download geht weiter, wo er aufhörte.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use ureq::unversioned::resolver::DefaultResolver;
use ureq::unversioned::transport::{Connector, DefaultConnector};

use super::error::LocalError;
use crate::models::check::client::{Stoppable, is_timeout};

/// So lange darf eine Leitung schweigen. Ollama prüft nach dem Laden die
/// Prüfsumme und meldet dabei minutenlang nichts.
const SILENCE: Duration = Duration::from_secs(15 * 60);
/// Beim Laden selbst ist eine Minute ohne ein Byte ein Abbruch.
const DOWNLOAD_SILENCE: Duration = Duration::from_secs(60);
/// So oft fängt ein Download nach einem Abbruch neu an, ohne voranzukommen.
const TRIES: u32 = 4;

pub struct Net {
    pub stop: Arc<AtomicBool>,
}

impl Net {
    fn agent(&self, url: &str, whole: Option<Duration>, silence: Duration) -> ureq::Agent {
        let mut config = ureq::Agent::config_builder()
            .timeout_global(whole)
            .timeout_connect(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            // Ollama erwartet beim Löschen einen Inhalt.
            .allow_non_standard_methods(true)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            );
        // Ein Proxy kennt den eigenen Rechner nicht.
        if crate::url::url_host_strict(url).is_some_and(|h| crate::url::is_loopback_host(&h)) {
            config = config.proxy(None);
        }
        let connector = DefaultConnector::new().chain(Stoppable {
            stop: Arc::clone(&self.stop),
            silence: Some(silence),
        });
        ureq::Agent::with_parts(config.build(), connector, DefaultResolver::default())
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn sort(&self, err: ureq::Error) -> LocalError {
        if self.stopped() {
            LocalError::Stopped
        } else if is_timeout(&err) {
            LocalError::Network("keine Antwort".into())
        } else {
            LocalError::Network(err.to_string())
        }
    }

    pub fn get(&self, url: &str, limit: Duration) -> Result<Value, LocalError> {
        let mut response = self
            .agent(url, Some(limit), limit)
            .get(url)
            // Ohne diese Angabe liefert das Verzeichnis eine ältere Form.
            .header(
                "Accept",
                "application/json, application/vnd.docker.distribution.manifest.v2+json",
            )
            .call()
            .map_err(|err| self.sort(err))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(LocalError::Http(host(url), status));
        }
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|err| self.sort(err))?;
        serde_json::from_str(&text)
            .map_err(|_| LocalError::Network(format!("{} antwortet unverständlich", host(url))))
    }

    /// Sendet einen Auftrag an Ollama und liest die Meldungen, eine je Zeile.
    pub fn order(
        &self,
        method: &str,
        url: &str,
        body: &Value,
        on: &mut dyn FnMut(&Value),
    ) -> Result<(), LocalError> {
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(url)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .map_err(|err| LocalError::Network(err.to_string()))?;
        let response = self
            .agent(url, None, SILENCE)
            .run(request)
            .map_err(|err| self.sort(err))?;
        let status = response.status().as_u16();
        let mut lines = BufReader::new(response.into_body().into_reader());
        let mut line = String::new();
        loop {
            line.clear();
            let read = lines
                .read_line(&mut line)
                .map_err(|err| self.sort(err.into()))?;
            if read == 0 {
                break;
            }
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(error) = message["error"].as_str() {
                return Err(LocalError::Ollama(error.to_string()));
            }
            on(&message);
        }
        if status >= 300 {
            return Err(LocalError::Http("Ollama".into(), status));
        }
        Ok(())
    }

    /// Lädt `url` nach `target` und setzt einen angefangenen Download fort.
    /// Stimmt die Prüfsumme nicht, bleibt nichts liegen.
    pub fn download(
        &self,
        url: &str,
        target: &Path,
        size: u64,
        sha256: &str,
        on: &mut dyn FnMut(u64),
    ) -> Result<(), LocalError> {
        let mut failed = 0;
        loop {
            let before = length(target);
            let result = self.piece(url, target, on).and_then(|()| {
                if length(target) < size {
                    return Err(LocalError::Network("die Datei kam nur teilweise an".into()));
                }
                Ok(())
            });
            match result {
                Ok(()) => break,
                Err(err @ LocalError::Network(_)) => {
                    failed = if length(target) > before {
                        1
                    } else {
                        failed + 1
                    };
                    if failed >= TRIES {
                        return Err(err);
                    }
                    std::thread::sleep(Duration::from_secs(1));
                }
                Err(err) => return Err(err),
            }
        }
        let mut hasher = Sha256::new();
        let mut file = File::open(target)?;
        let mut buffer = vec![0; 1 << 20];
        loop {
            if self.stopped() {
                return Err(LocalError::Stopped);
            }
            match file.read(&mut buffer)? {
                0 => break,
                n => hasher.update(&buffer[..n]),
            }
        }
        let found: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if found != sha256 {
            drop(file);
            std::fs::remove_file(target)?;
            return Err(LocalError::Checksum);
        }
        Ok(())
    }

    fn piece(&self, url: &str, target: &Path, on: &mut dyn FnMut(u64)) -> Result<(), LocalError> {
        let mut have = length(target);
        let response = self
            .agent(url, None, DOWNLOAD_SILENCE)
            .get(url)
            .header("Range", format!("bytes={have}-"))
            .call()
            .map_err(|err| self.sort(err))?;
        let mut file = OpenOptions::new().create(true).append(true).open(target)?;
        match response.status().as_u16() {
            206 => {}
            // Der Server kann nicht fortsetzen.
            200 => {
                // Zum Anhängen geöffnet lässt Windows die Datei nicht leeren.
                file = File::create(target)?;
                have = 0;
            }
            // Es fehlt nichts mehr. Ob das stimmt, sagt die Prüfsumme.
            416 if have > 0 => return Ok(()),
            status => return Err(LocalError::Http(host(url), status)),
        }
        let mut body = response.into_body().into_reader();
        let mut buffer = vec![0; 1 << 18];
        on(have);
        loop {
            match body
                .read(&mut buffer)
                .map_err(|err| self.sort(err.into()))?
            {
                0 => return Ok(()),
                n => {
                    file.write_all(&buffer[..n])?;
                    have += n as u64;
                    on(have);
                }
            }
        }
    }
}

fn length(path: &Path) -> u64 {
    path.metadata().map_or(0, |meta| meta.len())
}

fn host(url: &str) -> String {
    crate::url::url_host_strict(url).unwrap_or_else(|| "Der Server".into())
}
