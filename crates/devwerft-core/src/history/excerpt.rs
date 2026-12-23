//! Ein Stück einer Unterhaltung für das Handy (ADR-0078). Lange Sitzungen passen
//! nicht in eine Nachricht, und unterwegs zählt, was zuletzt geschah.

use serde::Serialize;
use serde_json::Value;

use super::record::{MAX_ENTRIES, SessionRecord};

/// So viele Einträge kommen auf einmal.
const PAGE: usize = 60;
/// Längere Texte kürzt der Auszug. Ganz stehen sie am Rechner.
const MAX_CHARS: usize = 6_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// Die letzten Einträge.
    End,
    /// Ab diesem Eintrag bis zum Ende, um einen bekannten Stand aufzufrischen.
    From(usize),
    /// Was davor steht.
    Before(usize),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Excerpt {
    /// Nummer des ersten Eintrags in `entries`.
    pub first: usize,
    /// Einträge der ganzen Unterhaltung.
    pub total: usize,
    pub entries: Vec<Value>,
    /// Der Verlauf ist voll. Alte Einträge fallen weg, Nummern verschieben sich.
    pub shifting: bool,
}

impl SessionRecord {
    /// Höchstens `max_bytes` als JSON, im Zweifel fehlt der Anfang des Stücks.
    pub fn excerpt(&self, window: Window, max_bytes: usize) -> Excerpt {
        let total = self.entries.len();
        let (start, end) = match window {
            Window::From(at) if at <= total => (at, total),
            Window::Before(at) => (at.min(total).saturating_sub(PAGE), at.min(total)),
            _ => (total.saturating_sub(PAGE), total),
        };
        let mut left = max_bytes;
        let mut entries = Vec::new();
        for entry in self.entries[start..end].iter().rev() {
            let mut entry = serde_json::to_value(entry).unwrap_or_default();
            shorten(&mut entry);
            let size = entry.to_string().len() + 1;
            if size > left {
                break;
            }
            left -= size;
            entries.push(entry);
        }
        entries.reverse();
        Excerpt {
            first: end - entries.len(),
            total,
            entries,
            shifting: total >= MAX_ENTRIES,
        }
    }
}

fn shorten(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let Some((cut, _)) = text.char_indices().nth(MAX_CHARS) {
                text.truncate(cut);
                text.push_str(" …");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(shorten),
        Value::Object(fields) => fields.values_mut().for_each(shorten),
        _ => {}
    }
}
