//! Wer in einem Projektordner gerade arbeitet und wen er daneben duldet
//! (ADR-0098). „Mein Produkt“, „Feature bauen“ und die CI-Reparatur wechseln
//! Branches und sichern alles, was im Ordner liegt. Schreibt dort noch jemand,
//! landet dessen halbe Arbeit in fremden Commits.

use std::path::{Path, PathBuf};

use crate::git::Repo;
use crate::harness::Autonomy;

/// Was jemand mit dem Projektordner tut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// Wechselt Branches und sichert alles: braucht den Ordner für sich.
    Alone,
    /// Ändert Dateien auf dem Branch, der gerade aktiv ist.
    Writes,
    /// Liest nur oder arbeitet in einer eigenen Arbeitskopie.
    Reads,
}

impl Use {
    /// Eine freie Sitzung mit dieser Freiheitsstufe.
    pub fn of_session(autonomy: Autonomy) -> Self {
        match autonomy {
            Autonomy::ReadOnly => Self::Reads,
            _ => Self::Writes,
        }
    }

    fn tolerates(self, other: Self) -> bool {
        match (self, other) {
            (Self::Reads, _) | (_, Self::Reads) => true,
            // Mehrere freie Sitzungen teilen sich den Ordner bewusst.
            (Self::Writes, Self::Writes) => true,
            (Self::Alone, _) | (_, Self::Alone) => false,
        }
    }
}

/// Wer den Ordner belegt. Bestimmt nur, was der Mensch zu lesen bekommt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occupant {
    Product,
    Flow,
    Repair,
    Session,
    /// Ein kurzer Eingriff ohne Agent, etwa Übernehmen oder Zurückgehen.
    Handover,
}

impl Occupant {
    fn refusal(self) -> &'static str {
        match self {
            Self::Product => {
                "„Mein Produkt“ arbeitet gerade in diesem Projekt und braucht den Ordner für sich. Warte, bis es fertig ist, oder halte es dort an."
            }
            Self::Flow => {
                "„Feature bauen“ arbeitet gerade in diesem Projekt und braucht den Ordner für sich. Warte, bis es fertig ist, oder halte es dort an."
            }
            Self::Repair => {
                "Gerade wird die CI dieses Projekts repariert. Warte, bis das fertig ist, oder halte es an."
            }
            Self::Session => {
                "In diesem Projekt arbeitet gerade ein Agent. Warte, bis er fertig ist, oder halte ihn an."
            }
            Self::Handover => {
                "In diesem Projekt wird gerade ein anderer Stand eingespielt. Versuch es gleich noch einmal."
            }
        }
    }
}

/// Ein belegter Projektordner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occupancy {
    root: PathBuf,
    usage: Use,
    occupant: Occupant,
}

impl Occupancy {
    /// Ein Unterordner zählt zu seinem Repository, denn dort gelten dieselben
    /// Branches. Eine Arbeitskopie ist ein eigener Ordner.
    pub fn new(dir: &Path, usage: Use, occupant: Occupant) -> Self {
        let root = Repo::open(dir)
            .and_then(|repo| repo.info())
            .map_or_else(|_| dir.to_path_buf(), |info| info.root);
        Self {
            root: root.canonicalize().unwrap_or(root),
            usage,
            occupant,
        }
    }

    /// Warum dieser Eintrag neben `others` nicht geht. `None`, wenn Platz ist.
    pub fn obstacle<'a>(
        &self,
        others: impl IntoIterator<Item = &'a Occupancy>,
    ) -> Option<&'static str> {
        others
            .into_iter()
            .find(|o| o.root == self.root && !self.usage.tolerates(o.usage))
            .map(|o| o.occupant.refusal())
    }
}
