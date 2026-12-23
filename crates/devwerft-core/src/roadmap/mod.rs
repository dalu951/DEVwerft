//! Mitlaufende Projekt-Roadmaps (ADR-0013).
//!
//! Eine Roadmap übersetzt Ziele und Zeitrahmen eines Projekts in Stufen, Phasen
//! und Aufgaben mit Abhängigkeiten und Schätzungen (Aufbau einer bewährten Kunden-Roadmap). Sie liegt im Repository,
//! liefert dem geführten Ablauf die nächsten Aufgaben ([`next_tasks`]) und
//! nimmt dessen Rückmeldungen entgegen.

mod edit;
mod model;
mod next;
mod plan;
mod rewind;
mod schedule;
pub mod store;
mod template;
mod track;

pub use edit::{
    Applied, CHANGES_FILE, Change, ChangeSet, Origin, affected_phases, apply_agent_changes,
    apply_changes, changes_path, edit, next_task_id, ripple_brief,
};
pub use model::{
    Capacity, Decision, Evidence, EvidenceKind, Fact, Gate, GateKind, Goal, Guardrail,
    HistoryEntry, Lane, Level, Meta, Pause, Phase, PhaseKind, Placement, Priority, Requirement,
    RequirementGroup, Risk, Roadmap, SCHEMA_VERSION, Stage, Task, TaskStatus,
};
pub use next::{
    NextTask, branch_name, find_task, next_tasks, task_blocked, task_finished, task_started,
};
pub use plan::{
    DRAFT_FILE, Draft, PlanRequest, REQUEST_FILE, accept_draft, discard_draft, draft_path,
    has_draft, load_draft, maintenance_brief, planning_brief,
};
pub use rewind::{Rewound, rewind};
pub use schedule::{
    Calendar, Facts, Health, PhaseDates, Schedule, StageForecast, TaskDates, apply, schedule,
};
pub use template::{TemplateImport, export_template_html, export_template_json, import_template};
pub use track::{
    Activity, Finding, OpenPr, REOPENED, Severity, TRAILER, TaskCommit, check, collect, sync,
    task_for_branch, task_ids,
};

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

/// Ergebnis eines Pflegelaufs.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Refresh {
    pub roadmap: Roadmap,
    pub schedule: Schedule,
    pub findings: Vec<Finding>,
    /// Was der Abgleich und die Terminrechnung geändert haben.
    pub changes: Vec<String>,
}

/// Ein Pflegelauf: Fortschritt aus Git und offenen PRs übernehmen, Termine
/// nachziehen, Plan prüfen und speichern (nur wenn sich etwas geändert hat).
pub fn refresh(
    repo: &std::path::Path,
    open_prs: Vec<OpenPr>,
    today: chrono::NaiveDate,
) -> Result<Refresh, RoadmapError> {
    let mut roadmap = store::load(repo)?.ok_or(RoadmapError::Missing)?;
    let before = roadmap.clone();
    let default_branch = crate::git::Repo::open(repo)
        .ok()
        .and_then(|r| r.default_branch());
    let mut changes = Vec::new();
    if let Some(branch) = default_branch {
        let mut activity = collect(repo, &branch, 5_000)?;
        activity.open_prs = open_prs;
        changes.extend(sync(&mut roadmap, &activity, today));
    }
    let plan = schedule(&roadmap, today)?;
    changes.extend(apply(&mut roadmap, &plan));
    let findings = check(&roadmap, &plan, today);
    if roadmap != before {
        store::save(repo, &roadmap)?;
    }
    Ok(Refresh {
        roadmap,
        schedule: plan,
        findings,
        changes,
    })
}
