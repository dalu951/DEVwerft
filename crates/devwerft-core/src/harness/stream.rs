//! Übersetzt die Stream-JSON-Ausgabe von `claude -p` und `qwen -p` in wenige,
//! einfache Ereignisse. Beide Harnesses nutzen dasselbe Grundformat
//! (`system`, `assistant`, `user`, `result`). Unbekanntes wird übersprungen,
//! damit neue Felder oder Ereignistypen die App nicht brechen.

use serde::Serialize;
use serde_json::Value;

const MAX_DETAIL: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SessionEvent {
    Started {
        session_id: String,
        model: Option<String>,
    },
    /// Text, den der Agent an den Menschen richtet.
    Text { text: String },
    /// Ein Arbeitsschritt, z. B. Datei bearbeiten oder Befehl ausführen.
    Tool { name: String, detail: String },
    /// Der letzte Arbeitsschritt ist fehlgeschlagen.
    ToolFailed,
    /// Hinweise am Rand, z. B. Wiederholungen oder Warnungen.
    Notice { message: String },
    Finished {
        success: bool,
        summary: String,
        session_id: Option<String>,
        cost_usd: Option<f64>,
    },
}

#[derive(Debug, Default)]
/// Liest Zeile für Zeile. Hält (noch) keinen Zustand, ist aber als Objekt
/// angelegt, damit spätere Teil-Nachrichten ohne API-Bruch dazukommen können.
pub struct StreamParser {
    _state: (),
}

impl StreamParser {
    pub fn line(&mut self, line: &str) -> Vec<SessionEvent> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return vec![SessionEvent::Notice {
                message: shorten(line, 300),
            }];
        };
        match value.get("type").and_then(Value::as_str) {
            Some("system") => system_event(&value).into_iter().collect(),
            Some("assistant") => content_blocks(&value).filter_map(assistant_block).collect(),
            Some("user") => content_blocks(&value)
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
                .filter(|b| b.get("is_error").and_then(Value::as_bool) == Some(true))
                .map(|_| SessionEvent::ToolFailed)
                .collect(),
            Some("result") => vec![result_event(&value)],
            _ => Vec::new(),
        }
    }
}

fn str_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn system_event(value: &Value) -> Option<SessionEvent> {
    match value.get("subtype").and_then(Value::as_str) {
        Some("init" | "session_start") => Some(SessionEvent::Started {
            session_id: str_field(value, "session_id").unwrap_or_default(),
            model: str_field(value, "model"),
        }),
        Some("api_retry") => {
            let attempt = value.get("attempt").and_then(Value::as_u64).unwrap_or(0);
            let max = value
                .get("max_retries")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let error = str_field(value, "error").unwrap_or_else(|| "unbekannt".into());
            Some(SessionEvent::Notice {
                message: format!("Verbindung wird erneut versucht ({attempt}/{max}): {error}"),
            })
        }
        Some("permission_denied") => Some(SessionEvent::Notice {
            message: "Ein Schritt wurde nicht erlaubt und übersprungen.".into(),
        }),
        _ => None,
    }
}

fn content_blocks(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn assistant_block(block: &Value) -> Option<SessionEvent> {
    match block.get("type").and_then(Value::as_str) {
        Some("text") => {
            let text = block.get("text").and_then(Value::as_str)?.trim();
            (!text.is_empty()).then(|| SessionEvent::Text {
                text: text.to_string(),
            })
        }
        Some("tool_use") => Some(SessionEvent::Tool {
            name: str_field(block, "name").unwrap_or_else(|| "Werkzeug".into()),
            detail: block.get("input").map(tool_detail).unwrap_or_default(),
        }),
        _ => None,
    }
}

/// Das aussagekräftigste Feld der Werkzeug-Eingabe, z. B. Pfad oder Befehl.
fn tool_detail(input: &Value) -> String {
    const KEYS: [&str; 8] = [
        "command",
        "file_path",
        "absolute_path",
        "path",
        "pattern",
        "url",
        "query",
        "description",
    ];
    KEYS.iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .map(|s| shorten(s, MAX_DETAIL))
        .unwrap_or_default()
}

fn result_event(value: &Value) -> SessionEvent {
    let is_error = value
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let subtype_ok = value.get("subtype").and_then(Value::as_str) == Some("success");
    SessionEvent::Finished {
        success: subtype_ok && !is_error,
        summary: str_field(value, "result").unwrap_or_default(),
        session_id: str_field(value, "session_id"),
        cost_usd: value.get("total_cost_usd").and_then(Value::as_f64),
    }
}

pub(crate) fn shorten(text: &str, max: usize) -> String {
    let single: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max {
        single
    } else {
        let mut cut: String = single.chars().take(max).collect();
        cut.push('…');
        cut
    }
}
