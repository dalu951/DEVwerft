//! Hinweis aufs Handy über ntfy, ausdrücklich eingeschaltet und ohne Inhalt:
//! Der Dienst erfährt weder Projekt noch Auftrag noch Anzahl.

use crate::forge::{HttpClient, HttpRequest, Method};
use crate::url::{url_host_strict, validate_http_url};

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
        .map_err(|e| e.to_string())?;
    match response.status {
        200..=299 => Ok(()),
        401 | 403 => {
            Err("Der Server lehnt den Hinweis ab. Prüfe Thema und Zugriffsschlüssel.".into())
        }
        429 => Err("Der Server nimmt gerade keine weiteren Hinweise an.".into()),
        status => Err(format!("Der Server antwortet mit Fehler {status}.")),
    }
}
