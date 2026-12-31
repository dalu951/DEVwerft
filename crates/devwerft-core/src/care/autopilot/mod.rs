//! Autopilot der Repo-Pflege (ADR-0028): prüft Projekte nach Zeitplan im
//! Hintergrund, meldet nur Neues und schlägt Abhängigkeits-Updates als Pull
//! Request vor. Alles läuft lokal, der Kern hier ist frei von Tauri.

mod findings;
mod latest;
mod proposal;
mod schedule;
mod store;

pub use findings::{
    Finding, Level, Notice, Proposal, RunReport, branch_findings, dependency_findings,
    guide_findings, new_findings, notice_for, secret_findings, triage_findings, unchecked_findings,
    vulnerability_findings,
};
pub use latest::Latest;
pub use proposal::{PROPOSAL_PREFIX, discard_branch, open_proposal, prepare_update_proposal};
pub use schedule::{Frequency, Settings, is_due, local_time, next_run};
pub(crate) use store::HISTORY;
pub use store::{AutopilotState, AutopilotStore, ProjectAutopilot, StoreError};
