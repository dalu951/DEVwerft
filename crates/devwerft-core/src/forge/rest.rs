//! Gemeinsamer REST-Transport aller Anbieter: Header, JSON und einheitliche
//! Fehler. Die Adapter beschreiben nur noch Pfade und Datenformate.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::error::ForgeError;
use super::http::{HttpClient, HttpRequest, HttpResponse, Method};
use super::limits::limited;

const USER_AGENT: &str = concat!("Devwerft/", env!("CARGO_PKG_VERSION"));

pub(crate) struct Rest<'a, H: HttpClient> {
    api_base: String,
    authorization: String,
    http: &'a H,
}

impl<'a, H: HttpClient> Rest<'a, H> {
    pub(crate) fn new(api_base: String, authorization: String, http: &'a H) -> Self {
        Self {
            api_base,
            authorization,
            http,
        }
    }

    pub(crate) fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ForgeError> {
        self.send(Method::Get, path, None)
    }

    /// Wie [`Self::get`], dazu die Antwort selbst, deren Header beim Blättern zählen.
    pub(crate) fn get_page<T: DeserializeOwned>(
        &self,
        path: &str,
    ) -> Result<(T, HttpResponse), ForgeError> {
        let json = "application/json";
        let response = self.raw(Method::Get, path, None, json, json)?;
        Ok((parse(&response.body)?, response))
    }

    /// Pfad zu einer Adresse, die der Dienst selbst nennt. Zeigt sie woandershin,
    /// bekäme ein fremder Server das Token.
    pub(crate) fn own_path(&self, url: &str) -> Result<String, ForgeError> {
        url.strip_prefix(&self.api_base)
            .filter(|path| path.starts_with('/'))
            .map(str::to_string)
            .ok_or_else(|| {
                ForgeError::InvalidResponse(
                    "Die nächste Seite liegt bei einem fremden Server".into(),
                )
            })
    }

    pub(crate) fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ForgeError> {
        let body =
            serde_json::to_string(body).map_err(|e| ForgeError::InvalidConfig(e.to_string()))?;
        self.send(Method::Post, path, Some(body))
    }

    pub(crate) fn patch<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ForgeError> {
        let body =
            serde_json::to_string(body).map_err(|e| ForgeError::InvalidConfig(e.to_string()))?;
        self.send(Method::Patch, path, Some(body))
    }

    pub(crate) fn put<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ForgeError> {
        let body =
            serde_json::to_string(body).map_err(|e| ForgeError::InvalidConfig(e.to_string()))?;
        self.send(Method::Put, path, Some(body))
    }

    /// POST mit eigenem Inhaltstyp, z. B. `application/json-patch+json` bei Azure DevOps.
    pub(crate) fn post_as<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        content_type: &str,
    ) -> Result<T, ForgeError> {
        let body =
            serde_json::to_string(body).map_err(|e| ForgeError::InvalidConfig(e.to_string()))?;
        self.send_as(Method::Post, path, Some(body), content_type)
    }

    /// PATCH mit eigenem Inhaltstyp, z. B. `application/json-patch+json` bei Azure DevOps.
    pub(crate) fn patch_as<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        content_type: &str,
    ) -> Result<T, ForgeError> {
        let body =
            serde_json::to_string(body).map_err(|e| ForgeError::InvalidConfig(e.to_string()))?;
        self.send_as(Method::Patch, path, Some(body), content_type)
    }

    /// Lädt Text statt JSON, z. B. das Protokoll eines CI-Jobs. Weiterleitungen
    /// (GitHub lädt Protokolle von einem Speicherdienst) folgt der HTTP-Client.
    pub(crate) fn get_text(&self, path: &str) -> Result<String, ForgeError> {
        self.raw(
            Method::Get,
            path,
            None,
            "text/plain, */*",
            "application/json",
        )
        .map(|response| response.body)
    }

    fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
    ) -> Result<T, ForgeError> {
        self.send_as(method, path, body, "application/json")
    }

    fn send_as<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
        content_type: &str,
    ) -> Result<T, ForgeError> {
        let response = self.raw(method, path, body, "application/json", content_type)?;
        parse(&response.body)
    }

    fn raw(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
        accept: &str,
        content_type: &str,
    ) -> Result<HttpResponse, ForgeError> {
        let mut headers = vec![
            ("Authorization".to_string(), self.authorization.clone()),
            ("Accept".to_string(), accept.to_string()),
            ("User-Agent".to_string(), USER_AGENT.to_string()),
        ];
        if body.is_some() {
            headers.push(("Content-Type".to_string(), content_type.to_string()));
        }
        let response = self.http.send(HttpRequest {
            method,
            url: format!("{}{path}", self.api_base),
            headers,
            body,
        })?;
        if let Some(limit) = limited(&response, chrono::Utc::now().timestamp()) {
            return Err(ForgeError::RateLimited { until: limit.until });
        }
        match response.status {
            // Azure DevOps antwortet auf ein ungültiges Token mit 203 und einer
            // HTML-Anmeldeseite statt mit 401.
            203 => Err(ForgeError::Unauthorized),
            200..=299 => Ok(response),
            401 => Err(ForgeError::Unauthorized),
            404 => Err(ForgeError::NotFound),
            status => Err(ForgeError::Api {
                status,
                message: error_message(&response.body),
            }),
        }
    }
}

fn parse<T: DeserializeOwned>(body: &str) -> Result<T, ForgeError> {
    // Manche Aufrufe (z. B. Ablehnen bei Bitbucket) antworten ohne Inhalt.
    let body = if body.trim().is_empty() { "null" } else { body };
    serde_json::from_str(body).map_err(|e| ForgeError::InvalidResponse(e.to_string()))
}

/// Liest die Fehlermeldung aus den üblichen Formaten:
/// `{"message": "…"}` (GitHub, Gitea), `{"message": [..]}` oder `{"message": {..}}`
/// (GitLab), `{"error": {"message": "…"}}` (Bitbucket), `{"error": "…"}`.
fn error_message(body: &str) -> String {
    let fallback = || body.chars().take(200).collect::<String>();
    let Ok(json) = serde_json::from_str::<Value>(body) else {
        return fallback();
    };
    let text = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(items) => Some(
            items
                .iter()
                .map(|i| {
                    i.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| i.to_string())
                })
                .collect::<Vec<_>>()
                .join("; "),
        ),
        Value::Object(_) => Some(v.to_string()),
        _ => None,
    };
    json.get("message")
        .and_then(text)
        .or_else(|| json.pointer("/error/message").and_then(text))
        .or_else(|| json.get("error").and_then(text))
        .unwrap_or_else(fallback)
}
