//! Autopilot der Repo-Pflege (ADR-0028): prüft Projekte nach Zeitplan im
//! Hintergrund, meldet nur Neues und schlägt Abhängigkeits-Updates als Pull
//! Request vor. Alles läuft lokal, der Kern hier ist frei von Tauri.

mod findings;
mod latest;
mod mend;
mod merge;
mod proposal;
mod schedule;
mod store;
mod verdict;
mod version;
mod version_text;

pub use findings::{
    Finding, Level, Notice, Proposal, RunReport, branch_findings, dependency_findings,
    guide_findings, leak_findings, new_findings, notice_for, triage_findings, unchecked_findings,
    vulnerability_findings,
};
pub use latest::Latest;
pub use mend::{Built, Desk, MOST_RUNS, Made, Order, Search, Shelved, Yard, mend, without_shelved};
pub use merge::{Event, Hold, Merged, Outcome, OwnProposal, Service, Size, retry, step_size, tend};
pub use proposal::{
    PROPOSAL_PREFIX, Prepared, REVERT_PREFIX, VERSION_PREFIX, discard_branch, open_proposal,
    prepare_revert, prepare_update_proposal, rebuild_proposal,
};
pub use schedule::{Frequency, Settings, is_due, local_time, next_run};
pub(crate) use store::HISTORY;
pub use store::{AutopilotState, AutopilotStore, ProjectAutopilot, StoreError};
pub use version::{Counter, OwnVersion, Shop, Text, Versions, Why, prepare_version};
