//! Was Agenten gemeinsam haben, mit denen die App während der Arbeit spricht
//! (ADR-0082, ADR-0086): JSON-RPC-Nachrichten über stdin und stdout, eine je
//! Zeile. Ein [`Dialog`] startet keine Programme und schreibt selbst nichts.

use std::fmt::Debug;

use serde_json::{Value, json};

use super::answer::{Answer, AnswerError};
use super::stream::{OpenRequest, SessionEvent, Tokens, shorten};

/// Wie weit das Gespräch gekommen ist. Davon hängt ab, ob der Auftrag noch auf
/// dem bisherigen Weg starten darf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// Der Agent hat noch nicht geantwortet.
    Silent,
    /// Der Agent antwortet, hat den Auftrag aber noch nicht.
    Greeted,
    /// Ohne Anmeldung hülfe auch der bisherige Weg nicht.
    LockedOut,
    /// Der Auftrag ist beim Agenten.
    Working,
}

pub(super) trait Dialog: Debug + Send {
    /// Verarbeitet eine Zeile des Agenten.
    fn line(&mut self, value: &Value) -> Vec<SessionEvent>;

    /// Text, der noch nicht als Ganzes gemeldet ist.
    fn flush(&mut self) -> Vec<SessionEvent>;

    /// Gibt die Antwort des Menschen weiter und fasst sie zusammen.
    fn answer(&mut self, open: &OpenRequest, answer: &Answer) -> Result<String, AnswerError>;

    /// Zeilen, die an den Agenten gehen.
    fn take_replies(&mut self) -> Vec<String>;

    fn take_requests(&mut self) -> Vec<OpenRequest>;

    fn reach(&self) -> Reach;

    fn session(&self) -> Option<&str>;

    fn tokens(&self) -> Option<Tokens>;

    fn cost_usd(&self) -> Option<f64> {
        None
    }

    /// Bis wann laut Agent eine erreichte Nutzungsgrenze gilt.
    fn limited_until(&self) -> Option<i64> {
        None
    }
}

/// Die Verbindung zum Agenten: nummeriert Anfragen und sammelt, was hinausgeht.
#[derive(Debug, Default)]
pub(super) struct Wire {
    last_id: u64,
    lines: Vec<String>,
}

impl Wire {
    pub fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.lines)
    }

    pub fn send(&mut self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        self.lines.push(message.to_string());
    }

    pub fn call(&mut self, method: &str, params: Value) -> u64 {
        self.last_id += 1;
        let id = self.last_id;
        self.send(json!({ "id": id, "method": method, "params": params }));
        id
    }

    pub fn reply(&mut self, id: &Value, result: Value) {
        self.send(json!({ "id": id, "result": result }));
    }

    pub fn refuse(&mut self, id: &Value) {
        self.send(json!({
            "id": id,
            "error": { "code": -32601, "message": "Method not found" },
        }));
    }
}

/// Unter diesem Namen kennt die App eine Anfrage des Agenten.
pub(super) fn request_key(id: &Value) -> String {
    match id.as_str() {
        Some(id) => format!("acp-{id}"),
        None => format!("acp-{id}"),
    }
}

pub(super) fn withdrawn(request_id: String) -> SessionEvent {
    SessionEvent::Answered {
        request_id,
        summary: "Vom Agenten zurückgezogen".into(),
    }
}

pub(super) fn notice(message: &str) -> Vec<SessionEvent> {
    if message.is_empty() {
        return Vec::new();
    }
    vec![SessionEvent::Notice {
        message: shorten(message, 300),
    }]
}

pub(super) fn not_logged_in(agent: &str, login: &str) -> String {
    format!(
        "{agent} ist nicht angemeldet. Führe im Terminal einmal „{login}“ aus oder wähle ein \
         eigenes Modell."
    )
}
