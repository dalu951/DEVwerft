//! Ideen und nächste Schritte (ADR-0030).
//!
//! Nach jedem abgeschlossenen Schritt (Sitzung, Feature-Ablauf, paralleler
//! Agent), nach einem Merge auf den Hauptbranch und in einem festen Abstand
//! schaut sich ein Agent das Projekt nur lesend an und schlägt nächste Schritte
//! und Verbesserungen vor. Die Vorschläge landen in einer Ideenliste je
//! Projekt; per Klick wird eine Idee zur Aufgabe in der Roadmap.
//!
//! Dieses Modul enthält nur die Logik ohne Seiteneffekte auf Agenten: Ablage,
//! Auftrag ([`brief`]), Auswertung der Antwort ([`parse_reply`]), Abgleich mit
//! vorhandenen Ideen ([`IdeaBook::add`]), Zeitpunkt-Regeln ([`due`]) und die
//! Übernahme in die Roadmap ([`to_task`]).

mod adopt;
mod book;
mod brief;
mod parse;
mod trigger;

pub use adopt::{adopt, choose_phase, to_task};
pub use book::{
    Effort, Idea, IdeaBook, IdeaKind, IdeaStatus, MAX_PER_RUN, Proposal, book_path, load, save,
};
pub use brief::{BriefContext, brief, context};
pub use parse::parse_reply;
pub use trigger::{IdeaSettings, Trigger, branch_signature, due};

use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum IdeaError {
    #[error("Unbekannte Idee: {0}")]
    Unknown(String),
    #[error("Die Antwort des Agenten enthielt keine verwertbaren Vorschläge: {0}")]
    Reply(String),
    #[error("Für dieses Projekt gibt es noch keine Roadmap. Lege zuerst eine an.")]
    NoRoadmap,
    #[error("Die Roadmap hat noch keine Phase, in die die Idee passt.")]
    NoPhase,
    #[error("Die Idee ist schon in der Roadmap: {0}")]
    AlreadyAdopted(String),
    #[error("{0}")]
    Roadmap(String),
    #[error("Ideen konnten nicht gelesen oder geschrieben werden: {0}")]
    Io(String),
}

impl From<crate::roadmap::RoadmapError> for IdeaError {
    fn from(err: crate::roadmap::RoadmapError) -> Self {
        match err {
            crate::roadmap::RoadmapError::Missing => IdeaError::NoRoadmap,
            other => IdeaError::Roadmap(other.to_string()),
        }
    }
}
