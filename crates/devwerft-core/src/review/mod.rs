//! Eingehende Pull/Merge Requests prüfen (ADR-0018): Devwerft holt die
//! Änderungen eines PRs per `git fetch` in das lokale Repository, ein Agent
//! liest den Diff nur lesend und antwortet mit Befunden, und Devwerft schreibt
//! sie als Kommentar zurück zum Dienst. Die Review-Arbeitsweise von ECC läuft
//! dabei unsichtbar im Hintergrund mit (ADR-0008). Große PRs prüft er in
//! Portionen, auf Wunsch prüft ein zweiter Agent unabhängig mit (ADR-0087).

mod compare;
mod cost;
mod report;
mod run;
mod source;
mod split;
mod store;
mod watch;

pub use cost::{Estimate, estimate};
pub use report::ParsedReply;
pub(crate) use report::extract_json;
pub use report::{inline_comments, parse_reply, render_comment};
pub use run::{Progress, Seat, review};
pub use source::{GitPrSource, PrDiff, PrSource, pr_ref};
pub use split::{Limits, Part, Plan, SkipReason, Skipped, plan};
pub use store::{ReviewSettings, ReviewStore};
pub use watch::{Candidate, candidates};

use serde::{Deserialize, Serialize};

use crate::flow::FlowError;
use crate::foreign::Hidden;
use crate::harness::HarnessKind;

/// Wie schwer ein Befund wiegt, schwerster zuerst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::Critical => "Kritisch",
            Severity::High => "Hoch",
            Severity::Medium => "Mittel",
            Severity::Low => "Hinweis",
        }
    }
}

/// Gesamturteil des Reviews, das strengste zuletzt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Approve,
    Comment,
    RequestChanges,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Approve => "Sieht gut aus",
            Verdict::Comment => "Hinweise",
            Verdict::RequestChanges => "Nachbessern",
        }
    }
}

/// Was der andere Agent zu einem Befund sagt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stance {
    Agree,
    Disagree,
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opinion {
    pub by: HarnessKind,
    pub stance: Stance,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub file: String,
    #[serde(default)]
    pub line: Option<u32>,
    pub message: String,
    /// Wer ihn gefunden hat. Nur gesetzt, wenn zwei Agenten geprüft haben.
    #[serde(default)]
    pub found_by: Option<HarnessKind>,
    /// Fehlt, solange der andere Agent nichts dazu gesagt hat.
    #[serde(default)]
    pub opinion: Option<Opinion>,
}

/// Einer von zwei Agenten, die unabhängig geprüft haben.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewer {
    pub harness: HarnessKind,
    /// Sein eigenes Urteil. Fehlt, wenn er nichts geprüft hat.
    pub verdict: Option<Verdict>,
    /// Dateien, die nur der andere geprüft hat.
    #[serde(default)]
    pub missed: Vec<String>,
    /// Warum er vorher aufgehört hat.
    #[serde(default)]
    pub error: Option<String>,
}

/// Ergebnis eines Reviews für einen bestimmten Stand (`head_sha`) eines PRs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub number: u64,
    pub title: String,
    pub head_sha: String,
    pub harness: HarnessKind,
    pub verdict: Verdict,
    pub summary: String,
    pub findings: Vec<Finding>,
    /// Sekunden seit 1970.
    pub reviewed_at: i64,
    /// Der Kommentar ist beim Dienst angekommen.
    #[serde(default)]
    pub posted: bool,
    /// Nur in Reviews vor ADR-0087: Geprüft wurde nur der Anfang des Diffs.
    #[serde(default)]
    pub truncated: bool,
    /// Was im PR versteckt war und deshalb nicht zum Agenten ging (ADR-0046).
    #[serde(default)]
    pub hidden: Vec<Hidden>,
    /// Vollständig geprüfte Dateien.
    #[serde(default)]
    pub files: Vec<String>,
    /// Nicht oder nur teilweise geprüfte Dateien.
    #[serde(default)]
    pub skipped: Vec<Skipped>,
    /// In so vielen Portionen wurde geprüft.
    #[serde(default)]
    pub parts: usize,
    /// Leer, wenn nur ein Agent geprüft hat.
    #[serde(default)]
    pub reviewers: Vec<Reviewer>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewError {
    #[error("Die Änderungen konnten nicht geholt werden: {0}")]
    Fetch(String),
    #[error("{0}")]
    Agent(String),
    #[error("Das Review wurde angehalten.")]
    Cancelled,
}

impl From<FlowError> for ReviewError {
    fn from(err: FlowError) -> Self {
        match err {
            FlowError::Cancelled => ReviewError::Cancelled,
            other => ReviewError::Agent(other.to_string()),
        }
    }
}
