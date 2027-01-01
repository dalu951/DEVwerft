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
/// Höchstlänge einer einzelnen Antwortzeile von Ollama.
const MAX_LINE: u64 = 1024 * 1024;
/// Höchstzahl an Weiterleitungen pro Anfrage.
const MAX_REDIRECTS: usize = 5;

enum PieceErr {
    Retry(LocalError),
    Final(LocalError),
}

pub struct Net {
    pub stop: Arc<AtomicBool>,
}

impl Net {
    fn agent(&self, url: &str, whole: Option<Duration>, silence: Duration) -> ureq::Agent {
        let mut config = ureq::Agent::config_builder()
            .timeout_global(whole)
            .timeout_connect(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .max_redirects(0)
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

    fn get_checked(
        &self,
        url: &str,
        whole: Option<Duration>,
        silence: Duration,
        extra: &[(&str, &str)],
    ) -> Result<(String, ureq::http::Response<ureq::Body>), PieceErr> {
        let mut current = url.to_string();
        check_url(&current).map_err(PieceErr::Final)?;
        for _ in 0..=MAX_REDIRECTS {
            let mut request = self.agent(&current, whole, silence).get(&current);
            for (name, value) in extra {
                request = request.header(*name, *value);
            }
            let response =
                request
                    .call()
                    .map_err(|err| self.sort(err))
                    .map_err(|err| match err {
                        LocalError::Network(_) => PieceErr::Retry(err),
                        other => PieceErr::Final(other),
                    })?;
            let status = response.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| {
                        PieceErr::Final(LocalError::Network("ungültige Weiterleitung".into()))
                    })?;
                current = resolve_redirect(&current, location).map_err(PieceErr::Final)?;
                continue;
            }
            return Ok((current, response));
        }
        Err(PieceErr::Final(LocalError::Network(
            "zu viele Weiterleitungen".into(),
        )))
    }

    pub fn get(&self, url: &str, limit: Duration) -> Result<Value, LocalError> {
        let (final_url, mut response) = self
            .get_checked(
                url,
                Some(limit),
                limit,
                // Ohne diese Angabe liefert das Verzeichnis eine ältere Form.
                &[(
                    "Accept",
                    "application/json, application/vnd.docker.distribution.manifest.v2+json",
                )],
            )
            .map_err(|err| match err {
                PieceErr::Retry(e) | PieceErr::Final(e) => e,
            })?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(LocalError::Http(host(&final_url), status));
        }
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|err| self.sort(err))?;
        serde_json::from_str(&text).map_err(|_| {
            LocalError::Network(format!("{} antwortet unverständlich", host(&final_url)))
        })
    }

    /// Sendet einen Auftrag an Ollama und liest die Meldungen, eine je Zeile.
    pub fn order(
        &self,
        method: &str,
        url: &str,
        body: &Value,
        on: &mut dyn FnMut(&Value),
    ) -> Result<(), LocalError> {
        check_url(url)?;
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
                .by_ref()
                .take(MAX_LINE + 1)
                .read_line(&mut line)
                .map_err(|err| self.sort(err.into()))?;
            if read == 0 {
                break;
            }
            if read as u64 > MAX_LINE {
                return Err(LocalError::Network("Antwortzeile war zu lang".into()));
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
        check_url(url)?;
        // Eine bereits zu große Teildatei ist beschädigt und wird sofort verworfen.
        if length(target) > size {
            std::fs::remove_file(target)?;
            return Err(LocalError::Checksum);
        }
        let mut failed = 0;
        loop {
            let before = length(target);
            let result =
                self.piece(url, target, size, on)
                    .and_then(|()| match length(target).cmp(&size) {
                        std::cmp::Ordering::Less => Err(PieceErr::Retry(LocalError::Network(
                            "die Datei kam nur teilweise an".into(),
                        ))),
                        std::cmp::Ordering::Greater => {
                            let _ = std::fs::remove_file(target);
                            Err(PieceErr::Final(LocalError::Checksum))
                        }
                        std::cmp::Ordering::Equal => Ok(()),
                    });
            match result {
                Ok(()) => break,
                Err(PieceErr::Retry(err)) => {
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
                Err(PieceErr::Final(err)) => return Err(err),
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

    fn piece(
        &self,
        url: &str,
        target: &Path,
        size: u64,
        on: &mut dyn FnMut(u64),
    ) -> Result<(), PieceErr> {
        let mut have = length(target);
        let range = format!("bytes={have}-");
        let (final_url, response) =
            self.get_checked(url, None, DOWNLOAD_SILENCE, &[("Range", &range)])?;
        let mut file = match response.status().as_u16() {
            206 => {
                let valid = response
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|header| content_range_ok(header, have, size));
                if !valid {
                    return Err(PieceErr::Final(LocalError::Network(
                        "der Server liefert einen unerwarteten Dateibereich".into(),
                    )));
                }
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(target)
                    .map_err(|err| PieceErr::Final(err.into()))?
            }
            // Der Server kann nicht fortsetzen.
            200 => {
                // Zum Anhängen geöffnet lässt Windows die Datei nicht leeren.
                have = 0;
                File::create(target).map_err(|err| PieceErr::Final(err.into()))?
            }
            // Es fehlt nichts mehr. Ob das stimmt, sagt die Prüfsumme.
            416 if have > 0 => return Ok(()),
            status => return Err(PieceErr::Final(LocalError::Http(host(&final_url), status))),
        };
        let mut body = response.into_body().into_reader();
        let mut buffer = vec![0; 1 << 18];
        on(have);
        loop {
            match body.read(&mut buffer).map_err(|err| self.sort(err.into())) {
                Ok(0) => return Ok(()),
                Ok(n) => {
                    if n as u64 > size.saturating_sub(have) {
                        drop(file);
                        let _ = std::fs::remove_file(target);
                        return Err(PieceErr::Final(LocalError::Checksum));
                    }
                    file.write_all(&buffer[..n])
                        .map_err(|err| PieceErr::Final(err.into()))?;
                    have += n as u64;
                    on(have);
                }
                Err(err @ LocalError::Network(_)) => return Err(PieceErr::Retry(err)),
                Err(err) => return Err(PieceErr::Final(err)),
            }
        }
    }
}

fn check_url(url: &str) -> Result<(), LocalError> {
    crate::url::validate_http_url(url, false, true)
        .map(|_| ())
        .map_err(|_| LocalError::Network("es sind nur sichere https-Adressen erlaubt".into()))
}

fn is_https(url: &str) -> bool {
    url.len() >= 8 && url[..8].eq_ignore_ascii_case("https://")
}

fn resolve_redirect(base: &str, location: &str) -> Result<String, LocalError> {
    let location = location.trim();
    let resolved = if location.contains("://") {
        location.to_string()
    } else if location.starts_with('/') && !location.starts_with("//") {
        let (scheme, rest) = base
            .split_once("://")
            .ok_or_else(|| LocalError::Network("ungültige Weiterleitung".into()))?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        format!("{scheme}://{authority}{location}")
    } else {
        return Err(LocalError::Network("ungültige Weiterleitung".into()));
    };
    check_url(&resolved)?;
    if is_https(base) && !is_https(&resolved) {
        return Err(LocalError::Network(
            "Weiterleitung auf unsicheres http wurde abgelehnt".into(),
        ));
    }
    Ok(resolved)
}

fn content_range_ok(header: &str, expected_start: u64, expected_size: u64) -> bool {
    let trimmed = header.trim();
    if trimmed.len() < 6 || !trimmed[..6].eq_ignore_ascii_case("bytes ") {
        return false;
    }
    let Some((range, total)) = trimmed[6..].trim().split_once('/') else {
        return false;
    };
    let Some((start, end)) = range.split_once('-') else {
        return false;
    };
    let (Ok(start), Ok(end)) = (start.trim().parse::<u64>(), end.trim().parse::<u64>()) else {
        return false;
    };
    if start != expected_start || end < start || end >= expected_size {
        return false;
    }
    let total = total.trim();
    total == "*" || total.parse::<u64>() == Ok(expected_size)
}

fn length(path: &Path) -> u64 {
    path.metadata().map_or(0, |meta| meta.len())
}

fn host(url: &str) -> String {
    crate::url::url_host_strict(url).unwrap_or_else(|| "Der Server".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prueft_content_range_gegen_erwarteten_start_und_groesse() {
        assert!(content_range_ok("bytes 0-9/10", 0, 10));
        assert!(content_range_ok("bytes 6-9/10", 6, 10));
        assert!(content_range_ok("BYTES 6-9/*", 6, 10));
        assert!(!content_range_ok("bytes 0-9/10", 6, 10));
        assert!(!content_range_ok("bytes 6-9/12", 6, 10));
        assert!(!content_range_ok("bytes 6-10/10", 6, 10));
        assert!(!content_range_ok("bytes 6-5/10", 6, 10));
        assert!(!content_range_ok("items 6-9/10", 6, 10));
        assert!(!content_range_ok("", 0, 10));
    }

    #[test]
    fn erzwingt_https_ausserhalb_loopback_und_lehnt_downgrade_redirects_ab() {
        assert!(check_url("https://example.org/model.bin").is_ok());
        assert!(check_url("http://127.0.0.1:8080/model.bin").is_ok());
        assert!(check_url("http://localhost:11434/api/tags").is_ok());
        assert!(check_url("http://example.org/model.bin").is_err());
        assert!(check_url("ftp://example.org/model.bin").is_err());

        assert_eq!(
            resolve_redirect("https://example.org/a", "https://cdn.example.org/b").unwrap(),
            "https://cdn.example.org/b"
        );
        assert_eq!(
            resolve_redirect("https://example.org/a/b", "/c/d?sig=1").unwrap(),
            "https://example.org/c/d?sig=1"
        );
        assert!(resolve_redirect("https://example.org/a", "http://example.org/b").is_err());
        assert!(resolve_redirect("https://example.org/a", "http://127.0.0.1/b").is_err());
        assert!(resolve_redirect("https://example.org/a", "//evil.example/b").is_err());
    }
}
