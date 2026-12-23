//! Was der Server über sich verrät: welches Programm es ist und wie viel
//! Kontext es eingestellt hat. Nur für bessere Hinweise und den ersten Versuch;
//! was zählt, ist die Probe.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::client::Endpoint;
use crate::forge::{HttpClient, HttpRequest, Method};
use crate::models::profile::ApiKind;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerKind {
    Ollama,
    LlamaCpp,
    LmStudio,
    Vllm,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Facts {
    pub server: ServerKind,
    /// Eingestellter Kontext je Anfrage.
    pub context: Option<u32>,
}

/// Fragt nur Auskünfte ab. Ollama nennt den Kontext erst, wenn das Modell
/// geladen ist, also nach der ersten Anfrage.
pub fn facts<H: HttpClient>(http: &H, endpoint: &Endpoint) -> Facts {
    let root = endpoint.base.trim_end_matches("/v1");
    let get = |path: &str| -> Option<Value> {
        let mut headers = vec![
            ("Authorization".into(), format!("Bearer {}", endpoint.key)),
            ("Accept".into(), "application/json".into()),
        ];
        if endpoint.api == ApiKind::Anthropic {
            headers.push(("x-api-key".into(), endpoint.key.clone()));
        }
        let response = http
            .send(HttpRequest {
                method: Method::Get,
                url: format!("{root}{path}"),
                headers,
                body: None,
            })
            .ok()?;
        (response.status == 200)
            .then(|| serde_json::from_str(&response.body).ok())
            .flatten()
    };
    let found = |list: &Value, name: &str| -> Option<Value> {
        list.as_array()?
            .iter()
            .find(|entry| {
                entry[name].as_str().is_some_and(|id| {
                    id == endpoint.model || id.strip_suffix(":latest") == Some(&endpoint.model)
                })
            })
            .cloned()
    };
    let size = |value: &Value| {
        value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
    };

    if let Some(list) = get("/api/ps")
        && list["models"].is_array()
    {
        return Facts {
            server: ServerKind::Ollama,
            context: found(&list["models"], "name").and_then(|m| size(&m["context_length"])),
        };
    }
    if let Some(list) = get("/api/v0/models")
        && let Some(model) = found(&list["data"], "id")
    {
        return Facts {
            server: ServerKind::LmStudio,
            context: size(&model["loaded_context_length"]),
        };
    }
    if let Some(props) = get("/props")
        && props["default_generation_settings"].is_object()
    {
        return Facts {
            server: ServerKind::LlamaCpp,
            context: size(&props["default_generation_settings"]["n_ctx"]),
        };
    }
    if let Some(list) = get("/v1/models")
        && let Some(model) = found(&list["data"], "id")
    {
        return Facts {
            server: match model["owned_by"].as_str() {
                Some("vllm") => ServerKind::Vllm,
                Some("llamacpp") => ServerKind::LlamaCpp,
                _ => ServerKind::Unknown,
            },
            context: size(&model["max_model_len"]),
        };
    }
    Facts::default()
}
