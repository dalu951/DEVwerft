//! Nachrichten, die während der Arbeit geschrieben wurden und noch auf den
//! Agenten warten (ADR-0070). Sie stehen im Verlauf der Sitzung und überstehen
//! deshalb Abstürze. Was der Agent bekommt, verlässt die Warteschlange im
//! selben Schritt, in dem es als Auftrag im Verlauf erscheint.

use std::hash::{BuildHasher, Hasher, RandomState};

use serde::{Deserialize, Serialize};

use super::record::{Entry, SessionRecord};
use crate::attachments::Selection;

/// Mehr Nachrichten nimmt eine Sitzung nicht auf Vorrat an.
pub const MAX_QUEUED: usize = 20;
/// Ein eingefügtes Protokoll darf lang sein, aber nicht den Verlauf sprengen.
const MAX_CHARS: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Queued {
    /// UUID, unter der der Agent das Lesen bestätigt.
    pub id: String,
    pub text: String,
    /// Namen der Anhänge im Ordner der Sitzung.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Schon gesagt, aber vom Agenten noch nicht gelesen. Nach einem Neustart
    /// der App wartet die Nachricht wieder.
    #[serde(default, skip_deserializing)]
    pub said: bool,
    /// Vom Handy geschickt. Damit startet der Agent höchstens „Vorsichtig“,
    /// egal wie die Sitzung eingestellt ist (ADR-0078).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_phone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueueError {
    #[error("Die Nachricht ist leer.")]
    Empty,
    #[error("Die Nachricht ist zu lang. Hänge den Text als Datei an.")]
    TooLong,
    #[error("Es warten schon {MAX_QUEUED} Nachrichten.")]
    Full,
    #[error("Diese Nachricht wartet nicht mehr.")]
    Gone,
    #[error("Der Agent bekommt diese Nachricht gerade.")]
    Said,
    #[error("Nachrichten mit Anhang gehen erst nach dem laufenden Auftrag.")]
    HasFiles,
}

/// Eine neue ID für [`Queued::id`]. Claude Code nimmt nur UUIDs an.
pub fn message_id() -> String {
    let random = || RandomState::new().build_hasher().finish();
    let mut bytes = (u128::from(random()) << 64 | u128::from(random())).to_be_bytes();
    // Kennzeichen für eine zufällige UUID (RFC 9562, Version 4).
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let parts = [
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..],
    ];
    parts.join("-")
}

impl SessionRecord {
    /// Reiht eine Nachricht hinten ein.
    pub fn enqueue(
        &mut self,
        id: &str,
        text: &str,
        chosen: Option<&Selection>,
    ) -> Result<(), QueueError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(QueueError::Empty);
        }
        if text.chars().count() > MAX_CHARS {
            return Err(QueueError::TooLong);
        }
        if self.queue.len() >= MAX_QUEUED {
            return Err(QueueError::Full);
        }
        let mut files = Vec::new();
        if let Some(chosen) = chosen.filter(|c| !c.files.is_empty()) {
            // Der Verlauf nennt den Ordner, damit niemand ihn aufräumt.
            self.attachments = Some(chosen.set.clone());
            files.clone_from(&chosen.files);
        }
        self.queue.push(Queued {
            id: id.to_string(),
            text: text.to_string(),
            files,
            said: false,
            from_phone: false,
        });
        Ok(())
    }

    /// Reiht eine Nachricht vom Handy ein.
    pub fn enqueue_from_phone(&mut self, id: &str, text: &str) -> Result<(), QueueError> {
        self.enqueue(id, text, None)?;
        if let Some(item) = self.queue.last_mut() {
            item.from_phone = true;
        }
        Ok(())
    }

    fn waiting(&self, id: &str) -> Result<usize, QueueError> {
        let at = self.queue.iter().position(|q| q.id == id);
        let at = at.ok_or(QueueError::Gone)?;
        if self.queue[at].said {
            return Err(QueueError::Said);
        }
        Ok(at)
    }

    /// Setzt eine Nachricht an die Stelle `to`.
    pub fn reorder(&mut self, id: &str, to: usize) -> Result<(), QueueError> {
        let at = self.waiting(id)?;
        let moved = self.queue.remove(at);
        self.queue.insert(to.min(self.queue.len()), moved);
        Ok(())
    }

    /// Zieht eine Nachricht zurück, solange der Agent sie nicht hat.
    pub fn withdraw(&mut self, id: &str) -> Result<Queued, QueueError> {
        let at = self.waiting(id)?;
        Ok(self.queue.remove(at))
    }

    /// Der Text einer Nachricht, die dem Agenten sofort gesagt werden kann.
    pub fn sayable(&self, id: &str) -> Result<&str, QueueError> {
        let item = &self.queue[self.waiting(id)?];
        if item.files.is_empty() {
            Ok(&item.text)
        } else {
            Err(QueueError::HasFiles)
        }
    }

    /// Merkt vor, dass die Nachricht unterwegs zum Agenten ist, oder nimmt das
    /// zurück.
    pub fn mark_said(&mut self, id: &str, said: bool) {
        if let Some(item) = self.queue.iter_mut().find(|q| q.id == id) {
            item.said = said;
        }
    }

    /// Der Agent hat sie gelesen: Ab jetzt ist sie ein Auftrag im Verlauf.
    pub(super) fn heard(&mut self, id: &str) {
        if let Some(at) = self.queue.iter().position(|q| q.id == id) {
            let item = self.queue.remove(at);
            self.push(Entry::Task {
                text: item.text,
                files: item.files,
                // Mitten in der Arbeit gibt es keinen eigenen Stand.
                checkpoint: None,
            });
        }
    }

    /// Der Lauf ist zu Ende. Was er nicht gelesen hat, wartet wieder.
    pub(super) fn unsay(&mut self) {
        for item in &mut self.queue {
            item.said = false;
        }
    }

    /// Stellt ganz nach vorn, dass der unterbrochene Auftrag weitergeht
    /// (ADR-0079). Kennt der Agent die Unterhaltung nicht mehr, bekommt er den
    /// Auftrag noch einmal, samt seinen Dateien. Nennt die Kennung der Nachricht.
    pub fn carry_on(&mut self, text: &str) -> String {
        let id = message_id();
        let last = self.standing().into_iter().rev().find_map(|e| match e {
            Entry::Task { text, files, .. } => Some((text.clone(), files.clone())),
            _ => None,
        });
        let (text, files) = match last {
            Some((task, files)) if self.resume_id.is_none() && !task.starts_with(text) => {
                (format!("{text}\n\n{task}"), files)
            }
            Some((task, files)) if self.resume_id.is_none() => (task, files),
            _ => (text.to_string(), Vec::new()),
        };
        self.queue.insert(
            0,
            Queued {
                id: id.clone(),
                text,
                files,
                said: false,
                from_phone: false,
            },
        );
        id
    }

    /// Macht die vorderste Nachricht zum nächsten Auftrag.
    pub fn begin_queued(&mut self, now: i64) -> Option<Queued> {
        if self.queue.is_empty() {
            return None;
        }
        let next = self.queue.remove(0);
        self.begin_turn(&next.text, now);
        if let Some(Entry::Task { files, .. }) = self.entries.last_mut() {
            files.clone_from(&next.files);
        }
        Some(next)
    }

    /// Der Agent ist mit `item` gar nicht erst gestartet: Es wartet wieder,
    /// ganz vorn.
    pub fn give_back(&mut self, item: Queued) {
        let last = self
            .entries
            .iter()
            .rposition(|e| matches!(e, Entry::Task { .. }));
        if let Some(at) = last
            && matches!(&self.entries[at], Entry::Task { text, .. } if *text == item.text)
        {
            // Hinweise aus der Vorbereitung gehören dazu.
            self.entries.truncate(at);
        }
        self.queue.insert(0, item);
    }
}
