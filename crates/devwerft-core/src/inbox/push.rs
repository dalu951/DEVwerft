//! Hinweis aufs Handy über ntfy, ausdrücklich eingeschaltet und ohne Inhalt:
//! Der Dienst erfährt weder Projekt noch Auftrag noch Anzahl.

use std::time::Duration;

use crate::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse, Method};
use crate::url::{url_host_strict, validate_http_url};

/// Push-Antworten werden nicht ausgewertet; ein kleines Limit schützt den Speicher.
const MAX_RESPONSE_BYTES: u64 = 16 * 1024;

/// HTTP-Client nur für Push-Hinweise: keine Weiterleitungen und kleines Antwortlimit,
/// damit Zugangsdaten nie umgeleitet werden und die Antwort keinen Speicher flutet.
pub struct PushClient {
    agent: ureq::Agent,
}

impl Default for PushClient {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .http_status_as_error(false)
            .max_redirects(0)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl HttpClient for PushClient {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        if request.method != Method::Post {
            return Err(ForgeError::Unsupported("HTTP-Methode für Push"));
        }
        let mut call = self.agent.post(&request.url);
        for (key, value) in &request.headers {
            call = call.header(key, value);
        }
        let mut response = call.send(request.body.unwrap_or_default()).map_err(|_| {
            ForgeError::Network("Der Server für Hinweise ist nicht erreichbar.".into())
        })?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_string())))
            .collect();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .unwrap_or_default();
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}

/// Prüft die Adresse eines ntfy-Themas, z. B. `https://ntfy.sh/mein-thema`.
pub fn check_address(address: &str) -> Result<String, String> {
    let url = validate_http_url(address, true, false).map_err(|e| e.to_string())?;
    let topic = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(_, topic)| topic)
        .unwrap_or_default();
    let valid = (1..=64).contains(&topic.len())
        && topic
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(
            "Am Ende der Adresse fehlt ein gültiges Thema, zum Beispiel https://ntfy.sh/dein-thema. Erlaubt sind Buchstaben, Ziffern, - und _."
                .into(),
        );
    }
    Ok(url)
}

/// Zeigen beide Adressen auf denselben Server? Ein Zugriffsschlüssel darf nie
/// zu einem anderen gelangen.
pub fn same_server(a: &str, b: &str) -> bool {
    let server = |url: &str| {
        let (scheme, rest) = url.split_once("://")?;
        let authority = rest.split('/').next()?;
        url_host_strict(url)?;
        Some((scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
    };
    server(a).is_some_and(|a| server(b) == Some(a))
}

pub fn send(
    http: &dyn HttpClient,
    address: &str,
    token: Option<&str>,
    language: &str,
) -> Result<(), String> {
    let url = check_address(address)?;
    let mut headers = vec![("Title".to_string(), "DEVwerft".to_string())];
    if let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) {
        if token.contains(['\r', '\n']) {
            return Err("Der Zugriffsschlüssel enthält ungültige Zeichen.".into());
        }
        headers.push(("Authorization".into(), format!("Bearer {token}")));
    }
    let body = if language == "en" {
        "Something is waiting for you."
    } else {
        "Etwas wartet auf dich."
    };
    let response = http
        .send(HttpRequest {
            method: Method::Post,
            url,
            headers,
            body: Some(body.into()),
        })
        .map_err(|_| "Der Server für Hinweise ist nicht erreichbar.".to_string())?;
    match response.status {
        200..=299 => Ok(()),
        401 | 403 => {
            Err("Der Server lehnt den Hinweis ab. Prüfe Thema und Zugriffsschlüssel.".into())
        }
        429 => Err("Der Server nimmt gerade keine weiteren Hinweise an.".into()),
        status => Err(format!("Der Server antwortet mit Fehler {status}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct LeakingHttp;

    impl HttpClient for LeakingHttp {
        fn send(&self, _request: HttpRequest) -> Result<HttpResponse, ForgeError> {
            Err(ForgeError::Network(
                "connect failed for https://ntfy.sh/geheimes-thema".into(),
            ))
        }
    }

    #[test]
    fn fehlermeldung_verraet_weder_adresse_noch_thema() {
        let err = send(&LeakingHttp, "https://ntfy.sh/geheimes-thema", None, "de").unwrap_err();
        assert!(!err.contains("ntfy.sh"));
        assert!(!err.contains("geheimes-thema"));
    }

    #[test]
    fn zeilenumbruch_im_schluessel_wird_abgelehnt() {
        let err = send(&LeakingHttp, "https://ntfy.sh/thema", Some("a\nb"), "de").unwrap_err();
        assert!(err.contains("ungültige Zeichen"));
    }
}
