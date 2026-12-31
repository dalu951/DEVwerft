//! Der Zwischenstand einer Umstellung (ADR-0157). Nach jedem Schritt steht hier
//! alles, was der Rest braucht. Endet die App oder kommt der Agent gerade nicht
//! weiter, geht es am letzten gesicherten Schritt weiter.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::brief::Partner;
use super::{Jump, State};
use crate::care::Want;
use crate::diagnostics;
use crate::storage::write_atomic;

/// Der letzte fertige Abschnitt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Mark {
    Measured,
    Planned,
    /// Die Version ist angehoben. Welche Schritte danach fertig sind, sagt
    /// [`State::steps`].
    Raised,
    /// Nach verlorenen Tests ist gefragt.
    Asked,
    Swept,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    /// Name der Arbeitskopie.
    pub copy: String,
    pub(super) branch: String,
    pub(super) jump: Jump,
    /// `None`: Es ist noch nichts fertig.
    pub(super) done: Option<Mark>,
    /// Stand des Hauptbranches, auf dem die Arbeit aufbaut.
    pub(super) start: String,
    /// Der letzte Commit der Arbeitskopie.
    pub(super) commit: String,
    pub(super) green: Vec<String>,
    pub(super) partners: Vec<Partner>,
    pub(super) raised: Vec<Want>,
    pub(super) sweeps: usize,
    pub(super) state: State,
}

impl Checkpoint {
    /// Gehört dieser Stand zu genau dieser Umstellung? Die jetzige Version kann
    /// sich inzwischen im Kleinen geändert haben.
    pub fn is_for(&self, jump: &Jump) -> bool {
        let key = |j: &Jump| (j.project.clone(), j.name.clone(), j.target.clone());
        key(&self.jump) == key(jump)
    }

    /// Wie weit es schon ging. Mehr heißt, dass seitdem etwas fertig wurde.
    pub fn reached(&self) -> usize {
        let steps = self.state.steps.iter().filter(|s| s.done).count();
        self.done.map_or(0, |mark| (mark as usize + 1) * 100)
            + steps
            + self.state.fixes
            + self.sweeps
    }
}

/// Ablage für einen Zwischenstand. Sie gehört in einen Ordner, den kein Agent
/// erreicht: Sonst könnte er sich Schritte als fertig eintragen.
pub struct CheckpointFile<P>(pub P);

impl<P: AsRef<Path>> CheckpointFile<P> {
    /// Ein unlesbarer Stand heißt nur, dass die Umstellung neu beginnt.
    pub fn load(&self) -> Option<Checkpoint> {
        let text = std::fs::read_to_string(self.0.as_ref()).ok()?;
        serde_json::from_str(&text)
            .map_err(|err| diagnostics::fault("Angefangene Umstellung nicht lesbar", err))
            .ok()
    }

    /// Klappt das nicht, läuft die Arbeit weiter; nur ein Fortsetzen begänne
    /// dann früher.
    pub fn save(&self, checkpoint: &Checkpoint) {
        let saved = serde_json::to_vec(checkpoint)
            .map_err(std::io::Error::from)
            .and_then(|text| write_atomic(self.0.as_ref(), &text));
        if let Err(err) = saved {
            diagnostics::fault("Angefangene Umstellung nicht gespeichert", err);
        }
    }

    pub fn clear(&self) {
        if let Err(err) = std::fs::remove_file(self.0.as_ref())
            && err.kind() != std::io::ErrorKind::NotFound
        {
            diagnostics::fault("Angefangene Umstellung nicht gelöscht", err);
        }
    }
}
