//! Die Pins am Handy (ADR-0144): was davon über die Leitung geht und was sich von
//! dort entscheiden lässt.

use std::cmp::Reverse;
use std::collections::HashMap;

use serde_json::{Value, json};

use super::board::{Board, Speaker, State, Thread};
use super::work::Stage;
use crate::care::mask_secrets;
use crate::harness::Autonomy;
use crate::journey::tidy;

/// Mehr Pins zeigt das Handy nicht, sonst wird die Nachricht zu groß.
const OPEN: usize = 40;
const ENDED: usize = 5;

/// Was das Handy schon in der Übersicht zeigt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Glance {
    /// Weder übernommen noch verworfen.
    pub open: usize,
    pub running: usize,
    /// Kommen ohne den Menschen nicht weiter.
    pub waits: usize,
}

impl Thread {
    /// Braucht er den Menschen? Wer von Hand angehalten wurde, fragt nichts.
    fn asks(&self) -> bool {
        match self.state {
            State::Ready | State::Stuck => true,
            State::Paused => !self.rests() && self.reason.is_some(),
            _ => false,
        }
    }

    fn excerpt(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "state": self.state,
            "reason": self.reason,
            "report": self.report,
            "again": self.again,
            "commit": self.commit.is_some(),
            "unread": self.notes.len(),
            "asks": self.asks(),
        })
    }
}

impl Board {
    /// `None`, solange es hier keine Projektleitung gibt.
    pub fn glance(&self) -> Option<Glance> {
        if self.threads.is_empty() && self.talk.is_empty() {
            return None;
        }
        let count = |wanted: fn(&Thread) -> bool| self.threads.iter().filter(|t| wanted(t)).count();
        // Sieht sich die Leitung gerade Ergebnisse an, hilft sie vielleicht selbst.
        let thinks = self.busy || self.call.is_some();
        Some(Glance {
            open: count(|t| !t.over()),
            running: count(|t| t.state == State::Running),
            waits: if thinks { 0 } else { count(Thread::asks) },
        })
    }

    /// Das Brett ohne Aufträge, Dateien und Ordner, in der Form der Oberfläche.
    /// `stages` nennt, was laufende Pins gerade tun.
    pub fn from_afar(&self, name: &str, stages: &HashMap<u64, Option<Stage>>) -> Value {
        let (mut open, mut ended): (Vec<&Thread>, Vec<&Thread>) =
            self.threads.iter().partition(|t| !t.over());
        // Fällt etwas weg, dann nicht, was den Menschen braucht.
        open.sort_by_key(|t| (!t.asks(), t.state != State::Running, t.id));
        ended.sort_by_key(|t| Reverse(t.ended));
        let more = open.len().saturating_sub(OPEN);
        let shown = open.iter().take(OPEN).chain(ended.iter().take(ENDED));
        let shown: Vec<&Thread> = shown.copied().collect();
        let waits: HashMap<u64, Vec<u64>> = shown
            .iter()
            .filter(|t| t.state == State::Waiting)
            .map(|t| (t.id, self.waits_for(t.id)))
            .collect();
        let at_work: HashMap<u64, Value> = stages
            .iter()
            .map(|(id, stage)| (*id, json!({ "stage": stage, "tool": "", "detail": "" })))
            .collect();
        let said = self.talk.iter().rev().find(|m| m.from != Speaker::User);
        let mut view = json!({
            "said": said.map(|m| json!({ "at": m.at, "from": m.from, "text": m.text })),
            "threads": shown.iter().map(|t| t.excerpt()).collect::<Vec<_>>(),
            "more": more,
            "busy": self.busy,
            "waits": waits,
            "at_work": at_work,
        });
        mask(&mut view);
        let copies = self.threads.iter().filter_map(|t| t.place.as_ref());
        let folders = copies.map(|p| &p.path).chain([&self.project]);
        for folder in folders {
            tidy(&mut view, &folder.display().to_string(), name);
        }
        view
    }

    /// Eine Nachricht vom Handy. Wer angehalten ist, macht damit weiter, außer er
    /// ruht an einer Nutzungsgrenze. Danach arbeitet er vorsichtig.
    pub fn note_from_afar(&mut self, id: u64, text: &str) -> Result<(), &'static str> {
        const DEAF: &str = "Dieser Pin liest keine Nachrichten mehr.";
        let trusted = self.settings.autonomy != Autonomy::Careful;
        let thread = self.thread(id).ok_or(DEAF)?;
        // Wie viel er darf, steht für diesen Lauf schon fest.
        if thread.state == State::Running && trusted && !thread.afar {
            return Err(
                "Dieser Pin darf gerade mehr, als vom Handy aus erlaubt ist. Halte ihn zuerst an, dann schreib ihm.",
            );
        }
        let goes_on = thread.state == State::Paused && !thread.rests();
        if !self.note(id, text) {
            return Err(DEAF);
        }
        if goes_on {
            self.resume(id);
        }
        self.careful(id);
        Ok(())
    }

    /// „Fortsetzen“ am Handy, ohne `id` alles Angehaltene. Fertige Arbeit
    /// übernimmt nur, wer sie am Rechner ansehen kann.
    pub fn go_on_from_afar(&mut self, id: Option<u64>) -> Result<(), &'static str> {
        const NOTHING: &str = "Hier ist nichts angehalten.";
        let ids: Vec<u64> = match id {
            Some(id) => {
                if self.thread(id).ok_or(NOTHING)?.state == State::Ready {
                    return Err("Fertige Arbeit übernimmst du am Rechner.");
                }
                vec![id]
            }
            None => {
                let paused = self.threads.iter().filter(|t| t.state == State::Paused);
                paused.map(|t| t.id).collect()
            }
        };
        let mut any = false;
        for id in ids {
            if self.resume(id) {
                self.careful(id);
                any = true;
            }
        }
        any.then_some(()).ok_or(NOTHING)
    }

    fn careful(&mut self, id: u64) {
        if let Some(thread) = self.thread_mut(id) {
            thread.afar = true;
        }
    }
}

/// Vor dem Kürzen, sonst bliebe ein halber Schlüssel unerkannt.
fn mask(value: &mut Value) {
    match value {
        Value::String(text) => *text = mask_secrets(text, "••••••"),
        Value::Array(items) => items.iter_mut().for_each(mask),
        Value::Object(fields) => fields.values_mut().for_each(mask),
        _ => {}
    }
}
