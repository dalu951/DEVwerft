//! Verbindungstest und Verbrauchsanzeige. Es werden nur Metadaten abgefragt
//! (Modellliste, Verbrauch), nie Eingaben gesendet.
//! Ob das Modell für Agenten taugt, prüft [`super::check()`].

use serde::{Deserialize, Serialize};

use super::error::ModelError;
use super::profile::{ApiKind, normalize_base_url};
use crate::forge::{HttpClient, HttpRequest, HttpResponse, Method};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProbeResult {
    /// Vom Server gemeldete Modelle, sortiert.
    pub models: Vec<String>,
}

/// Verbrauch eines Abo-Zugangs im laufenden Zeitraum (siehe
/// `docs/abo-gateway.md`). Nur Zahlen, keine Inhalte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub period_end: Option<String>,
    pub tokens_used: u64,
    /// `None`: unbegrenzt.
    #[serde(default)]
    pub tokens_included: Option<u64>,
}

/// Fragt die Modellliste ab und prüft so Adresse und Schlüssel.
pub fn probe<H: HttpClient>(
    http: &H,
    api: ApiKind,
    base_url: &str,
    key: &str,
) -> Result<ProbeResult, ModelError> {
    let base = normalize_base_url(base_url)?;
    let url = match api {
        ApiKind::OpenAi => format!("{base}/models"),
        ApiKind::Anthropic => format!("{base}/v1/models"),
    };
    let response = send(http, url, api, key)?;
    match response.status {
        200..=299 => {}
        404 | 405 => return Err(ModelError::NoModelList),
        status => return Err(status_error(status)),
    }

    #[derive(Deserialize)]
    struct List {
        data: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        id: String,
    }
    let list: List = serde_json::from_str(&response.body)
        .map_err(|_| ModelError::InvalidResponse("keine Modellliste".into()))?;
    let mut models: Vec<String> = list.data.into_iter().map(|e| e.id).collect();
    models.sort();
    models.dedup();
    Ok(ProbeResult { models })
}

/// Verbrauch eines Abo-Zugangs. `None`, wenn der Server keine Verbrauchsdaten
/// anbietet (normale OpenAI-kompatible Server).
pub fn usage<H: HttpClient>(
    http: &H,
    api: ApiKind,
    base_url: &str,
    key: &str,
) -> Result<Option<Usage>, ModelError> {
    let base = normalize_base_url(base_url)?;
    let url = match api {
        ApiKind::OpenAi => format!("{base}/devwerft/usage"),
        ApiKind::Anthropic => format!("{base}/v1/devwerft/usage"),
    };
    let response = send(http, url, api, key)?;
    match response.status {
        200..=299 => serde_json::from_str(&response.body)
            .map(Some)
            .map_err(|_| ModelError::InvalidResponse("Verbrauchsdaten unlesbar".into())),
        404 | 405 | 501 => Ok(None),
        status => Err(status_error(status)),
    }
}

fn send<H: HttpClient>(
    http: &H,
    url: String,
    api: ApiKind,
    key: &str,
) -> Result<HttpResponse, ModelError> {
    let key = key.trim();
    let mut headers = vec![
        ("Authorization".to_string(), format!("Bearer {key}")),
        ("Accept".to_string(), "application/json".to_string()),
    ];
    if api == ApiKind::Anthropic {
        headers.push(("x-api-key".to_string(), key.to_string()));
        headers.push(("anthropic-version".to_string(), "2023-06-01".to_string()));
    }
    http.send(HttpRequest {
        method: Method::Get,
        url,
        headers,
        body: None,
    })
    .map_err(|err| match err {
        crate::forge::ForgeError::Network(msg) => ModelError::Network(msg),
        other => ModelError::Network(other.to_string()),
    })
}

fn status_error(status: u16) -> ModelError {
    match status {
        401 | 403 => ModelError::KeyRejected,
        429 => ModelError::RateLimited,
        other => ModelError::Http(other),
    }
}
