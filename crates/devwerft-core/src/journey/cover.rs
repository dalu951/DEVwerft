//! Wer arbeitet, solange der eigene Agent an seiner Nutzungsgrenze steht
//! (ADR-0120). Die erlaubte Vertretung springt für ganze Schritte ein, danach
//! macht der eigene Agent weiter. Können beide nicht, zählt, wer zuerst wieder
//! frei ist.

use serde::{Deserialize, Serialize};

use super::model::{Journey, LogKind, Status, WaitReason};
use crate::harness::{HarnessKind, recognize_limit};

const MINUTE: i64 = 60;
/// Minuten bis zum nächsten Versuch, falls der Agent keine Zeit nennt.
const WAITS: [i64; 4] = [5, 15, 30, 60];

/// Ein Agent, der gerade nicht arbeiten kann.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Away {
    /// Ab dann ist er wieder an der Reihe (Unix-Zeit).
    pub until: i64,
    /// Grenzen in Folge, bestimmt den Abstand bis zum nächsten Versuch.
    #[serde(default)]
    pub tries: u32,
    /// Was ihn hindert, wenn es keine Nutzungsgrenze ist, etwa die Anmeldung.
    #[serde(default)]
    pub reason: Option<String>,
}

impl Journey {
    fn substitute(&self) -> Option<HarnessKind> {
        self.helper.filter(|kind| *kind != self.harness)
    }

    pub(super) fn free(&self, kind: HarnessKind, now: i64) -> bool {
        self.away.get(&kind).is_none_or(|away| away.until <= now)
    }

    /// Wer den nächsten Schritt machen kann, der eigene Agent zuerst.
    pub(super) fn next_worker(&self, now: i64) -> Option<HarnessKind> {
        [Some(self.harness), self.substitute()]
            .into_iter()
            .flatten()
            .find(|kind| self.free(*kind, now))
    }

    /// Teilt den nächsten Schritt ein. `true`, wenn sich etwas geändert hat.
    pub(super) fn relieve(&mut self, now: i64) -> bool {
        let next = self.next_worker(now);
        let cover = next.filter(|kind| *kind != self.harness);
        if cover == self.cover {
            return false;
        }
        self.cover = cover;
        match (cover, next) {
            (Some(kind), _) => self.note(now, LogKind::CoverTook, kind.label()),
            (None, Some(_)) => self.note(now, LogKind::CoverEnded, ""),
            (None, None) => {}
        }
        true
    }

    /// `kind` steht an seiner Nutzungsgrenze.
    pub(super) fn exhausted(&mut self, kind: HarnessKind, message: &str, now: i64) {
        let tries = self.away.get(&kind).map_or(0, |away| away.tries);
        let known = recognize_limit(message, now).and_then(|limit| limit.until);
        let until = known.map_or_else(
            || now + WAITS[(tries as usize).min(WAITS.len() - 1)] * MINUTE,
            |free| free + MINUTE,
        );
        let away = Away {
            until,
            tries: tries + 1,
            reason: None,
        };
        self.away.insert(kind, away);
    }

    /// Eine Vertretung ist aus anderem Grund nicht zu gebrauchen. Das löst sich
    /// nicht von selbst, deshalb hält sie den eigenen Agenten nie auf.
    pub(super) fn unfit(&mut self, kind: HarnessKind, reason: String, now: i64) {
        let own = self.away.get(&self.harness).map_or(0, |away| away.until);
        let away = Away {
            until: own.max(now + 60 * MINUTE),
            tries: 0,
            reason: Some(reason),
        };
        self.away.insert(kind, away);
    }

    /// Wer gerade gearbeitet hat, steht an keiner Grenze mehr.
    pub(super) fn proved(&mut self, now: i64) {
        let worker = self.cover.unwrap_or(self.harness);
        if self.free(worker, now) {
            self.away.remove(&worker);
        }
    }

    /// Niemand kann arbeiten: warten, bis der Erste wieder frei ist.
    pub(super) fn rest(&mut self, now: i64) {
        let until = [Some(self.harness), self.substitute()]
            .into_iter()
            .flatten()
            .map(|kind| self.away.get(&kind).map_or(now, |away| away.until))
            .min()
            .unwrap_or(now);
        self.status = Status::Waiting {
            until,
            reason: WaitReason::Limit,
        };
    }

    /// Bestimmt die Vertretung. Steht der eigene Agent gerade an seiner Grenze,
    /// kann sie gleich beginnen, dann ist das Ergebnis `true`.
    pub fn cover_with(&mut self, helper: Option<HarnessKind>, now: i64) -> bool {
        self.helper = helper;
        let Status::Waiting {
            until,
            reason: WaitReason::Limit,
        } = self.status
        else {
            return false;
        };
        // Pausen aus der Zeit vor ADR-0120 kennen nur den Zeitpunkt.
        self.away.entry(self.harness).or_insert(Away {
            until,
            tries: 1,
            reason: None,
        });
        self.away.retain(|_, away| away.reason.is_none());
        if self.substitute().is_some() && self.next_worker(now).is_some() {
            self.status = Status::Working;
            return true;
        }
        self.rest(now);
        false
    }
}
