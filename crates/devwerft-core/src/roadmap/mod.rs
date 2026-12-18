//! Mitlaufende Projekt-Roadmaps (ADR-0013).
//!
//! Eine Roadmap übersetzt Ziele und Zeitrahmen eines Projekts in Stufen, Phasen
//! und Aufgaben mit Abhängigkeiten und Schätzungen (Aufbau einer bewährten Kunden-Roadmap). Sie liegt im Repository,
//! liefert dem geführten Ablauf die nächsten Aufgaben ([`next_tasks`]) und
//! nimmt dessen Rückmeldungen entgegen.

mod model;
mod next;
pub mod store;

pub use model::{
    Capacity, Decision, Evidence, EvidenceKind, Gate, GateKind, Goal, Guardrail, HistoryEntry,
    Lane, Level, Meta, Pause, Phase, PhaseKind, Placement, Priority, Requirement, RequirementGroup,
    Risk, Roadmap, SCHEMA_VERSION, Stage, Task, TaskStatus,
};
pub use next::{NextTask, branch_name, next_tasks, task_blocked, task_finished, task_started};

use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum RoadmapError {
    #[error("Für dieses Projekt gibt es noch keine Roadmap")]
    Missing,
    #[error("Unbekannte Aufgabe: {0}")]
    UnknownTask(String),
    #[error("Aufgabe {task} wartet noch auf {}", waiting_for.join(", "))]
    NotReady {
        task: String,
        waiting_for: Vec<String>,
    },
    #[error("Aufgabe {0} ist bereits erledigt")]
    AlreadyDone(String),
    #[error("Die Roadmap ist nicht stimmig: {0}")]
    Invalid(String),
    #[error("Die Roadmap-Datei hat ein neueres Format (Version {0})")]
    UnsupportedSchema(u32),
    #[error("Die Roadmap-Datei ist beschädigt: {0}")]
    Format(String),
    #[error("Roadmap konnte nicht gelesen oder geschrieben werden: {0}")]
    Io(String),
}
