//! Implementierungsforschung vor dem geführten Feature-Ablauf (ADR-0030).
//!
//! Der Nutzer nennt nur ein Feature. Devwerft nimmt den Bestand des Projekts
//! auf, holt passendes Wissen aus dem Ludmanager (nur mit Abo), lässt einen
//! Agenten Code und Doku nur lesend erkunden und entscheidet dann selbst:
//! welche Bibliotheken, Skills, Spezialisten und Teilaufgaben nötig sind und
//! ob das Feature direkt gebaut oder erst in die Roadmap eingeplant wird.

mod engine;
mod inventory;
mod knowledge;
mod plan;
mod prompts;
pub(crate) mod report;

pub use engine::{
    KNOWLEDGE_HITS, Research, ResearchEvent, ResearchOutcome, ResearchStep, SkillSource,
};
pub use inventory::{DocEntry, Inventory};
pub use knowledge::{
    Knowledge, KnowledgeHit, LUDMANAGER_DEFAULT_URL, LUDMANAGER_KEY_PREFIX, LUDMANAGER_SECRET,
    Ludmanager, LudmanagerStatus, check_url, status_text,
};
pub use plan::{Planned, plan_into_roadmap, roadmap_changes};
pub use report::{
    AgentNeed, DIRECT_MAX_SUBTASKS, Library, ResearchReport, Route, Scope, SkillNeed, SkillState,
    Subtask, parse_report,
};
