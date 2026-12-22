//! Wissen aus dem Ludmanager: Der MCP-Server des Ludmanagers (Streamable
//! HTTP, zustandslos) liefert Notizen, Entscheidungen und Recherchen des
//! Nutzers. Devwerft fragt ihn selbst ab, unabhängig davon, welcher Agent
//! arbeitet, und gibt nur die gefundenen Ausschnitte an den Agenten weiter.
//!
//! Die Nutzung gehört zum Ludmanager-Abo: Ohne Schlüssel bleibt sie gesperrt,
//! und der Server antwortet bei fehlendem oder abgelaufenem Abo mit 402/403.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::forge::{HttpClient, HttpRequest, Method};

/// Vorbelegte Adresse des Ludmanager-MCP-Servers. Beim Bauen über
/// `DEVWERFT_LUDMANAGER_URL` änderbar, zur Laufzeit in den Einstellungen.
pub const LUDMANAGER_DEFAULT_URL: &str = match option_env!("DEVWERFT_LUDMANAGER_URL") {
    Some(url) => url,
    None => "https://ludmanager.de/api/proxy/mcp",
};

/// Schlüsselbund-Eintrag für den Ludmanager-Schlüssel.
pub const LUDMANAGER_SECRET: &str = "ludmanager-key";

/// Präfix der Ludmanager-API-Schlüssel.
pub const LUDMANAGER_KEY_PREFIX: &str = "lm_live_";

const PROTOCOL_VERSION: &str = "2025-06-18";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeHit {
    pub title: String,
    pub snippet: String,
    #[serde(default)]
    pub score: f64,
}

/// Eine Wissensquelle für die Forschung. Testbar ohne Netz.
pub trait Knowledge {
    fn label(&self) -> &str;
    fn search(&self, query: &str, limit: usize) -> Result<Vec<KnowledgeHit>, String>;
}

/// Zustand der Anbindung, für Oberfläche und Forschung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum LudmanagerStatus {
    /// Kein Schlüssel hinterlegt: gesperrt, nur mit Abo nutzbar.
    Locked,
    /// Verbunden, Werkzeuge verfügbar.
    Active { tools: Vec<String> },
    /// Schlüssel unbekannt oder gesperrt.
    InvalidKey,
    /// Schlüssel gültig, aber kein (aktives) Abo.
    NoSubscription,
    /// Server nicht erreichbar oder Fehler beim Server.
    Unavailable { reason: String },
}

impl LudmanagerStatus {
    pub fn is_active(&self) -> bool {
        matches!(self, Self::Active { .. })
    }
}

pub struct Ludmanager<'a, H: HttpClient> {
    pub url: String,
    key: String,
    http: &'a H,
}

impl<'a, H: HttpClient> Ludmanager<'a, H> {
    pub fn new(url: &str, key: &str, http: &'a H) -> Self {
        Self {
            url: url.trim().to_string(),
            key: key.trim().to_string(),
            http,
        }
    }

    /// Prüft Adresse, Schlüssel und Abo mit `initialize` und `tools/list`.
    pub fn status(&self) -> LudmanagerStatus {
        if self.key.is_empty() {
            return LudmanagerStatus::Locked;
        }
        if let Err(reason) = check_url(&self.url) {
            return LudmanagerStatus::Unavailable { reason };
        }
        let init = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {"name": "devwerft", "version": env!("CARGO_PKG_VERSION")}
        });
        if let Err(status) = self.call("initialize", init) {
            return status;
        }
        match self.call("tools/list", json!({})) {
            Ok(result) => {
                let tools = result
                    .get("tools")
                    .and_then(Value::as_array)
                    .map(|tools| {
                        tools
                            .iter()
                            .filter_map(|t| t.get("name")?.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                LudmanagerStatus::Active { tools }
            }
            Err(status) => status,
        }
    }

    /// Eine JSON-RPC-Anfrage. Fehler werden als Status gemeldet; Inhalte der
    /// Anfrage tauchen in keiner Meldung auf.
    fn call(&self, method: &str, params: Value) -> Result<Value, LudmanagerStatus> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let response = self
            .http
            .send(HttpRequest {
                method: Method::Post,
                url: self.url.clone(),
                headers: vec![
                    ("Authorization".into(), format!("Bearer {}", self.key)),
                    ("Content-Type".into(), "application/json".into()),
                    (
                        "Accept".into(),
                        "application/json, text/event-stream".into(),
                    ),
                    ("MCP-Protocol-Version".into(), PROTOCOL_VERSION.into()),
                ],
                body: Some(body.to_string()),
            })
            .map_err(|e| LudmanagerStatus::Unavailable {
                reason: format!("Ludmanager nicht erreichbar: {e}"),
            })?;
        match response.status {
            200..=299 => {}
            401 => return Err(LudmanagerStatus::InvalidKey),
            402 | 403 => return Err(LudmanagerStatus::NoSubscription),
            429 => {
                return Err(LudmanagerStatus::Unavailable {
                    reason: "Kontingent des Abos aufgebraucht oder zu viele Anfragen.".into(),
                });
            }
            503 => {
                return Err(LudmanagerStatus::Unavailable {
                    reason: "Der Ludmanager bietet MCP gerade nicht an.".into(),
                });
            }
            code => {
                return Err(LudmanagerStatus::Unavailable {
                    reason: format!("Ludmanager antwortet mit HTTP {code}."),
                });
            }
        }
        let message =
            parse_message(&response.body).ok_or_else(|| LudmanagerStatus::Unavailable {
                reason: "Antwort des Ludmanagers war nicht lesbar.".into(),
            })?;
        if let Some(error) = message.get("error") {
            let text = error.get("message").and_then(Value::as_str).unwrap_or("");
            return Err(if text.contains("Unauthorized") {
                LudmanagerStatus::InvalidKey
            } else {
                LudmanagerStatus::Unavailable {
                    reason: format!("Ludmanager meldet einen Fehler: {}", short(text)),
                }
            });
        }
        Ok(message.get("result").cloned().unwrap_or(Value::Null))
    }
}

impl<H: HttpClient> Knowledge for Ludmanager<'_, H> {
    fn label(&self) -> &str {
        "Ludmanager"
    }

    /// Sucht mit `suche_wissen` (Volltext + Vektor, ohne Sprachmodell).
    fn search(&self, query: &str, limit: usize) -> Result<Vec<KnowledgeHit>, String> {
        let args = json!({"query": query, "k": limit.clamp(1, 15)});
        let result = self
            .call(
                "tools/call",
                json!({"name": "suche_wissen", "arguments": args}),
            )
            .map_err(|status| status_text(&status))?;
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err("Die Wissenssuche im Ludmanager ist fehlgeschlagen.".into());
        }
        let text = result
            .get("content")
            .and_then(Value::as_array)
            .and_then(|c| c.iter().find_map(|p| p.get("text")?.as_str()))
            .unwrap_or("[]");
        let hits: Vec<KnowledgeHit> = serde_json::from_str(text)
            .map_err(|_| "Antwort der Wissenssuche war nicht lesbar.".to_string())?;
        Ok(hits.into_iter().take(limit).collect())
    }
}

/// Lesbarer Text zu einem Status.
pub fn status_text(status: &LudmanagerStatus) -> String {
    match status {
        LudmanagerStatus::Locked => "Ludmanager ist nur mit Abo nutzbar.".into(),
        LudmanagerStatus::Active { .. } => "Ludmanager ist verbunden.".into(),
        LudmanagerStatus::InvalidKey => "Der Ludmanager-Schlüssel ist ungültig.".into(),
        LudmanagerStatus::NoSubscription => "Für den Ludmanager fehlt ein aktives Abo.".into(),
        LudmanagerStatus::Unavailable { reason } => reason.clone(),
    }
}

/// Nur HTTPS, außer für den eigenen Rechner (wie bei den Modell-Backends).
pub fn check_url(url: &str) -> Result<(), String> {
    let lower = url.to_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        let host = rest.split(['/', ':']).next().unwrap_or("");
        if matches!(host, "localhost" | "127.0.0.1" | "[") || host.starts_with("127.") {
            return Ok(());
        }
    }
    Err("Die Ludmanager-Adresse muss mit https:// beginnen.".into())
}

/// Liest eine JSON-RPC-Antwort, entweder als JSON oder als Server-Sent Events
/// (`data: {...}`). Bei mehreren Ereignissen zählt das mit `result`/`error`.
pub(crate) fn parse_message(body: &str) -> Option<Value> {
    let trimmed = body.trim();
    if trimmed.starts_with('{') {
        return serde_json::from_str(trimmed).ok();
    }
    let mut found = None;
    let mut data = String::new();
    let mut flush = |data: &mut String| {
        if !data.is_empty() {
            if let Ok(value) = serde_json::from_str::<Value>(data)
                && (value.get("result").is_some() || value.get("error").is_some())
            {
                found = Some(value);
            }
            data.clear();
        }
    };
    for line in body.lines() {
        if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.trim_start());
        } else if line.trim().is_empty() {
            flush(&mut data);
        }
    }
    flush(&mut data);
    found
}

fn short(text: &str) -> String {
    text.chars().take(160).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antworten_als_json_und_sse() {
        let json = parse_message(r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#).unwrap();
        assert_eq!(json["result"]["ok"], true);
        let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/x\"}\n\n\
                   event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"tools\":[]}}\n\n";
        assert!(parse_message(sse).unwrap()["result"]["tools"].is_array());
        assert!(parse_message("kaputt").is_none());
    }

    #[test]
    fn adresse_nur_https_ausser_lokal() {
        assert!(check_url("https://ludmanager.de/api/proxy/mcp").is_ok());
        assert!(check_url("http://localhost:3001/mcp").is_ok());
        assert!(check_url("http://127.0.0.1/mcp").is_ok());
        assert!(check_url("http://ludmanager.de/mcp").is_err());
        assert!(check_url("ftp://x").is_err());
    }

    #[test]
    fn vorbelegte_adresse_ist_https() {
        assert!(check_url(LUDMANAGER_DEFAULT_URL).is_ok());
    }
}
