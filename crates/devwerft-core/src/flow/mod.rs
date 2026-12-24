//! Geführter Feature-Ablauf: Aus einem Satz wie „Füge eine Suche hinzu“ wird
//! Plan → Branch → Tests zuerst → Umsetzung → Review → Prüfung → Übergabe.
//!
//! Der Agent (ein Harness, ADR-0002) erledigt die Arbeit, die ECC-Arbeitsweise
//! läuft im Hintergrund mit (ADR-0008). Devwerft prüft nach jedem Schritt selbst
//! nach, statt dem Agenten zu glauben: Tests müssen vor der Umsetzung scheitern
//! und danach grün sein, Build, Lint und Typprüfung laufen bei Devwerft, und
//! der Secret-Scan der Repo-Pflege sieht sich jede geänderte Datei an (ADR-0012).

mod agent;
pub(crate) mod checks;
mod engine;
mod limit;
mod progress;
mod prompts;
mod remote;
mod roadmap_task;
mod workspace;

pub use agent::{Agent, AgentReply, AgentStep, HarnessAgent, Spent};
pub use checks::{
    Check, CheckKind, CheckOutcome, CheckResult, Checker, SystemChecker, detect_checks,
};
pub(crate) use checks::{limit_hint, tool_missing};
pub(crate) use engine::is_test_path;
pub use engine::{
    Delivery, DeliveryReport, Flow, FlowLimits, FlowOutcome, Prover, TaskTracker, Workspace,
};
pub use limit::{CheckLimit, CheckLimitStore};
pub use progress::{Journal, Memory, Progress};
pub use prompts::{CONFLICT_MARKERS, branch_name, issue_branch_name};
pub(crate) use prompts::{
    IssueBrief, failure_report, lost_tests, remove_secrets, review as review_prompt, unresolved,
};
pub use remote::{RemoteRepo, parse_remote, repo_for_account};
pub use roadmap_task::RoadmapTask;
pub(crate) use workspace::PARKED;
pub use workspace::{ForgeDelivery, GitWorkspace};

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::attachments::Selection;
use crate::foreign::Hidden;
use crate::harness::{Autonomy, HarnessKind};
use crate::proof::{Alarm, ProofState};

/// Verknüpftes Issue eines Git-Dienstes (D6, ADR-0032).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedIssue {
    pub number: u64,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub labels: Vec<String>,
    /// Beschreibung, wie sie der Dienst liefert. In Aufträge kommt sie nur
    /// bereinigt (ADR-0046).
    #[serde(default)]
    pub body: String,
}

/// Auftrag für einen geführten Ablauf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowRequest {
    pub harness: HarnessKind,
    pub workdir: PathBuf,
    /// Was entstehen soll, in den Worten des Nutzers.
    pub goal: String,
    pub autonomy: Autonomy,
    /// Am Ende pushen und einen Pull Request öffnen, wenn ein Git-Dienst
    /// verbunden ist.
    #[serde(default)]
    pub publish: bool,
    /// ID einer Roadmap-Aufgabe (ADR-0013). Dann kommen Ziel, Titel und Branch
    /// aus der Roadmap, und der Fortschritt wird dort festgehalten.
    #[serde(default)]
    pub task: Option<String>,
    /// Ergebnis der vorgeschalteten Forschung (ADR-0030) als Kontext für
    /// alle Schritte.
    #[serde(default)]
    pub research: Option<String>,
    /// Verknüpftes Issue (ADR-0032). Branch heißt `issue-<n>-<slug>`, der PR
    /// schließt es mit `Closes #<n>`.
    #[serde(default)]
    pub issue: Option<LinkedIssue>,
    /// Bilder und Dateien zum Ziel (ADR-0065).
    #[serde(default)]
    pub attachments: Option<Selection>,
    /// Am Ende prüfen, ob die Tests eingebaute Fehler bemerken (ADR-0083).
    #[serde(default)]
    pub prove: bool,
}

impl FlowRequest {
    /// Ziel samt Forschungskontext. Die erste Zeile bleibt das Ziel, damit
    /// Branch und Commit-Titel daraus entstehen.
    pub fn goal_with_research(&self, goal: &str) -> String {
        match self
            .research
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            Some(research) => format!("{goal}\n\n<research>\n{research}\n</research>"),
            None => goal.to_string(),
        }
    }
}

/// Die Schritte des Ablaufs in fester Reihenfolge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Prepare,
    Plan,
    Tests,
    Implement,
    Review,
    Verify,
    Deliver,
}

impl Phase {
    pub const ALL: [Phase; 7] = [
        Phase::Prepare,
        Phase::Plan,
        Phase::Tests,
        Phase::Implement,
        Phase::Review,
        Phase::Verify,
        Phase::Deliver,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PhaseState {
    Running,
    Done,
    Failed,
    Skipped,
}

/// Was die Oberfläche vom Ablauf erfährt. Bewusst wenig: Fortschritt,
/// Ergebnis und genug, um bei Bedarf nachzusehen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FlowEvent {
    Phase {
        phase: Phase,
        state: PhaseState,
        detail: String,
    },
    /// Ein Arbeitsschritt des Agenten (Datei bearbeiten, Befehl …).
    Activity {
        phase: Phase,
        tool: String,
        detail: String,
    },
    /// Devwerft schickt den Agenten in eine weitere Runde.
    Retry {
        phase: Phase,
        round: u32,
        reason: String,
    },
    /// Ergebnis einer Prüfung, die Devwerft selbst ausgeführt hat.
    Check {
        phase: Phase,
        name: String,
        outcome: CheckOutcome,
    },
    /// Der Plan des Agenten, zum Nachlesen.
    Plan { text: String },
    /// Was im Issue versteckt war und deshalb nicht zum Agenten ging.
    Hidden { items: Vec<Hidden> },
    /// Tests, die fehlen oder abgeschaltet sind (ADR-0083). Ersetzt die
    /// vorige Liste, leer heißt: alles wieder in Ordnung.
    Alarms { items: Vec<Alarm> },
    /// Ob die Tests eingebaute Fehler bemerken.
    Proof { state: ProofState },
    /// Der Anbieter des Agenten nimmt gerade nichts mehr an (ADR-0079). Kommt
    /// unmittelbar vor [`FlowEvent::Finished`].
    Limit { until: Option<i64> },
    /// Ein unterbrochener Ablauf geht mit diesem Schritt weiter.
    Resumed { phase: Phase },
    Finished {
        success: bool,
        summary: String,
        branch: Option<String>,
        commit: Option<String>,
        pr_url: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FlowError {
    #[error("{0}")]
    Agent(String),
    #[error("{0}")]
    Workspace(String),
    #[error("{0}")]
    Delivery(String),
    /// Ein Hook des Projekts lehnt den Commit ab.
    #[error("Der Hook „{hook}“ hat den Commit abgelehnt: {reason}")]
    Hook { hook: String, reason: String },
    /// Der Agent steht an einer Nutzungsgrenze (ADR-0079).
    #[error("{message}")]
    Limit { message: String, until: Option<i64> },
    /// Das Budget ist aufgebraucht, der Agent wurde nicht gestartet (ADR-0049).
    #[error("{0}")]
    Budget(String),
    /// Das Projekt enthält Teile, die noch niemand freigegeben hat (ADR-0051).
    #[error("{0}")]
    Untrusted(String),
    #[error("Der Ablauf wurde angehalten.")]
    Cancelled,
}
