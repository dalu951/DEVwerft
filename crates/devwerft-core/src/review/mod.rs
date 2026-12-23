//! Eingehende Pull/Merge Requests prüfen (ADR-0018): Devwerft holt die
//! Änderungen eines PRs per `git fetch` in das lokale Repository, ein Agent
//! liest den Diff nur lesend und antwortet mit Befunden, und Devwerft schreibt
//! sie als Kommentar zurück zum Dienst. Die Review-Arbeitsweise von ECC läuft
//! dabei unsichtbar im Hintergrund mit (ADR-0008).

mod report;
mod source;
mod store;
mod watch;

pub use report::ParsedReply;
pub use report::{inline_comments, parse_reply, render_comment, review_prompt};
pub use source::{GitPrSource, PrDiff, PrSource, pr_ref};
pub use store::{ReviewSettings, ReviewStore};
pub use watch::{Candidate, candidates};

use serde::{Deserialize, Serialize};

use crate::flow::{Agent, AgentStep, FlowError, Phase};
use crate::foreign::Hidden;
use crate::forge::PullRequest;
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

/// Gesamturteil des Reviews.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Approve,
    Comment,
    RequestChanges,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub file: String,
    #[serde(default)]
    pub line: Option<u32>,
    pub message: String,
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
    /// Der Diff war zu groß und wurde gekürzt.
    #[serde(default)]
    pub truncated: bool,
    /// Was im PR versteckt war und deshalb nicht zum Agenten ging (ADR-0045).
    #[serde(default)]
    pub hidden: Vec<Hidden>,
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

/// Lässt die schon geholten Änderungen eines PRs (siehe [`PrSource`]) vom
/// Agenten prüfen. `activity` sieht jeden Arbeitsschritt des Agenten.
pub fn review_diff(
    agent: &mut dyn Agent,
    harness: HarnessKind,
    pr: &PullRequest,
    diff: &PrDiff,
    now: i64,
    activity: &mut dyn FnMut(&str, &str),
) -> Result<Review, ReviewError> {
    let base = Review {
        number: pr.number,
        title: pr.title.clone(),
        head_sha: diff.head_sha.clone(),
        harness,
        verdict: Verdict::Approve,
        summary: String::new(),
        findings: Vec::new(),
        reviewed_at: now,
        posted: false,
        truncated: diff.truncated,
        hidden: Vec::new(),
    };
    if diff.diff.trim().is_empty() {
        return Ok(Review {
            summary: "Der Pull Request enthält keine Änderungen gegenüber dem Ziel-Branch.".into(),
            ..base
        });
    }
    let (prompt, hidden) = review_prompt(pr, diff);
    let step = AgentStep {
        phase: Phase::Review,
        prompt,
        read_only: true,
    };
    let reply = agent.run(&step, activity)?;
    if !reply.success {
        return Err(ReviewError::Agent(if reply.summary.trim().is_empty() {
            "Der Agent hat das Review abgebrochen.".into()
        } else {
            reply.summary
        }));
    }
    let parsed = parse_reply(&reply.summary);
    // Was der Agent nicht sehen konnte, darf er nicht freigeben.
    let verdict = match parsed.verdict {
        Verdict::Approve if !hidden.is_empty() => Verdict::Comment,
        verdict => verdict,
    };
    Ok(Review {
        verdict,
        hidden,
        summary: parsed.summary,
        findings: parsed.findings,
        ..base
    })
}
