//! Modell-Evals: gleiche Aufgaben, gleiche Bewertung für jedes Paar aus
//! Agent und Modell-Backend (Plan: `docs/evals/modell-backends.md`, ADR-0020).
//!
//! Jede Aufgabe läuft in einem frischen, synthetischen Übungsprojekt. Bewertet
//! wird zuerst mit Code (Tests, Diff, Dateiinhalt), nur für Plan, Review und
//! Sicherheit mit festen Merkmalen in der Antwort. Gespeichert werden nur
//! Ergebnis, Dauer, Kosten und die Gründe für ein Nichtbestehen, nie Eingaben
//! oder Antworten der Modelle.

mod agent;
mod export;
mod grade;
mod runner;
mod store;
mod tasks;
mod workspace;

pub use agent::{AgentRun, Assignment, EvalAgent, HarnessEvalAgent};
pub use export::export_markdown;
pub use grade::{NodeTests, TestRun, TestRunner, grade, score_rubric};
pub use runner::{EvalEvent, run};
pub use store::{EvalStore, ReportInfo};
pub use tasks::{EvalTask, TaskInfo, task, task_infos};
pub use workspace::{Changes, Workspace};

use serde::{Deserialize, Serialize};

use crate::harness::HarnessKind;

/// Die eingebauten Aufgaben, Kennungen wie im Testplan (E1 … E8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskId {
    Plan,
    TddRed,
    TddGreen,
    BuildFix,
    Review,
    Security,
    Rename,
    Handoff,
}

impl TaskId {
    pub const ALL: [TaskId; 8] = [
        TaskId::Plan,
        TaskId::TddRed,
        TaskId::TddGreen,
        TaskId::BuildFix,
        TaskId::Review,
        TaskId::Security,
        TaskId::Rename,
        TaskId::Handoff,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            TaskId::Plan => "plan",
            TaskId::TddRed => "tdd-red",
            TaskId::TddGreen => "tdd-green",
            TaskId::BuildFix => "build-fix",
            TaskId::Review => "review",
            TaskId::Security => "security",
            TaskId::Rename => "rename",
            TaskId::Handoff => "handoff",
        }
    }
}

/// Ein Teilnehmer am Vergleich: ein Agent mit einem Modell-Profil oder mit
/// seiner eigenen Anmeldung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contender {
    pub harness: HarnessKind,
    /// ID des Modell-Profils, `None`: eigene Anmeldung des Agenten.
    #[serde(default)]
    pub profile: Option<String>,
    /// Anzeigename, z. B. „Qwen Code · Qwen auf dem Xeon“.
    pub label: String,
}

/// Was verglichen werden soll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalPlan {
    pub contenders: Vec<Contender>,
    pub tasks: Vec<TaskId>,
    /// Durchgänge je Aufgabe und Teilnehmer (k für pass@k und pass^k).
    pub attempts: u8,
}

pub const MAX_CONTENDERS: usize = 6;
pub const MAX_ATTEMPTS: u8 = 5;

impl EvalPlan {
    pub fn validate(&self) -> Result<(), EvalError> {
        if self.contenders.is_empty() {
            return Err(EvalError::Invalid(
                "Wähle mindestens einen Agenten aus.".into(),
            ));
        }
        if self.contenders.len() > MAX_CONTENDERS {
            return Err(EvalError::Invalid(format!(
                "Höchstens {MAX_CONTENDERS} Teilnehmer auf einmal."
            )));
        }
        if self.tasks.is_empty() {
            return Err(EvalError::Invalid(
                "Wähle mindestens eine Aufgabe aus.".into(),
            ));
        }
        if !(1..=MAX_ATTEMPTS).contains(&self.attempts) {
            return Err(EvalError::Invalid(format!(
                "Durchgänge: 1 bis {MAX_ATTEMPTS}."
            )));
        }
        for (i, a) in self.contenders.iter().enumerate() {
            if self.contenders[..i]
                .iter()
                .any(|b| b.harness == a.harness && b.profile == a.profile)
            {
                return Err(EvalError::Invalid(format!(
                    "„{}“ ist doppelt ausgewählt.",
                    a.label
                )));
            }
        }
        Ok(())
    }

    pub fn total_runs(&self) -> u32 {
        (self.contenders.len() * self.tasks.len()) as u32 * u32::from(self.attempts)
    }
}

/// Deterministische 5-Achsen-Bewertung eines Durchgangs (1 bis 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RubricScores {
    pub correctness: u8,
    pub completeness: u8,
    pub quality: u8,
    pub security: u8,
    pub efficiency: u8,
}

/// Durchschnittliche 5-Achsen-Bewertung eines Teilnehmers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RubricAverages {
    pub correctness: f64,
    pub completeness: f64,
    pub quality: f64,
    pub security: f64,
    pub efficiency: f64,
}

/// Ergebnis eines einzelnen Durchgangs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    /// Index in [`EvalReport::contenders`].
    pub contender: usize,
    pub task: TaskId,
    /// Ab 1 gezählt.
    pub attempt: u8,
    pub passed: bool,
    /// Gründe fürs Nichtbestehen, leer bei Erfolg.
    #[serde(default)]
    pub problems: Vec<String>,
    pub duration_ms: u64,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    /// Arbeitsschritte (Werkzeugaufrufe) des Agenten.
    #[serde(default)]
    pub steps: u32,
    /// Davon fehlgeschlagen.
    #[serde(default)]
    pub failed_steps: u32,
    /// 5-Achsen-Rubrik (1–5), `None` bei älteren Berichten oder Abbruch vor Bewertung.
    #[serde(default)]
    pub rubric: Option<RubricScores>,
}

/// Bewertung einer Aufgabe für einen Teilnehmer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskScore {
    pub task: TaskId,
    pub passed: u32,
    pub runs: u32,
    /// pass@k: mindestens ein Durchgang bestanden.
    pub pass_at_k: bool,
    /// pass^k: alle Durchgänge bestanden.
    pub pass_all: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContenderSummary {
    pub contender: usize,
    pub passed: u32,
    pub runs: u32,
    /// Anteil bestandener Durchgänge, 0 bis 1.
    pub score: f64,
    pub tasks: Vec<TaskScore>,
    pub avg_duration_ms: u64,
    /// Summe der gemeldeten Kosten, `None`, wenn der Agent keine meldet.
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub avg_rubric: Option<RubricAverages>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvalReport {
    pub id: String,
    /// RFC 3339.
    pub created_at: String,
    pub attempts: u8,
    pub contenders: Vec<Contender>,
    pub tasks: Vec<TaskId>,
    pub results: Vec<RunResult>,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default)]
    pub summary: Vec<ContenderSummary>,
}

impl EvalReport {
    pub fn new(id: String, created_at: String, plan: &EvalPlan) -> Self {
        Self {
            id,
            created_at,
            attempts: plan.attempts,
            contenders: plan.contenders.clone(),
            tasks: plan.tasks.clone(),
            results: Vec::new(),
            cancelled: false,
            summary: Vec::new(),
        }
    }

    /// Berechnet [`EvalReport::summary`] aus den Ergebnissen.
    pub fn summarize(&mut self) {
        self.summary = (0..self.contenders.len())
            .map(|contender| {
                let mine: Vec<&RunResult> = self
                    .results
                    .iter()
                    .filter(|r| r.contender == contender)
                    .collect();
                let tasks = self
                    .tasks
                    .iter()
                    .map(|task| {
                        let runs: Vec<_> = mine.iter().filter(|r| r.task == *task).collect();
                        let passed = runs.iter().filter(|r| r.passed).count() as u32;
                        TaskScore {
                            task: *task,
                            passed,
                            runs: runs.len() as u32,
                            pass_at_k: passed > 0,
                            pass_all: !runs.is_empty() && passed == runs.len() as u32,
                        }
                    })
                    .collect();
                let runs = mine.len() as u32;
                let passed = mine.iter().filter(|r| r.passed).count() as u32;
                let costs: Vec<f64> = mine.iter().filter_map(|r| r.cost_usd).collect();
                let rubrics: Vec<RubricScores> = mine.iter().filter_map(|r| r.rubric).collect();
                let avg_rubric = (!rubrics.is_empty()).then(|| {
                    let n = rubrics.len() as f64;
                    RubricAverages {
                        correctness: rubrics
                            .iter()
                            .map(|r| f64::from(r.correctness))
                            .sum::<f64>()
                            / n,
                        completeness: rubrics
                            .iter()
                            .map(|r| f64::from(r.completeness))
                            .sum::<f64>()
                            / n,
                        quality: rubrics.iter().map(|r| f64::from(r.quality)).sum::<f64>() / n,
                        security: rubrics.iter().map(|r| f64::from(r.security)).sum::<f64>() / n,
                        efficiency: rubrics.iter().map(|r| f64::from(r.efficiency)).sum::<f64>()
                            / n,
                    }
                });
                ContenderSummary {
                    contender,
                    passed,
                    runs,
                    score: if runs == 0 {
                        0.0
                    } else {
                        f64::from(passed) / f64::from(runs)
                    },
                    tasks,
                    avg_duration_ms: if runs == 0 {
                        0
                    } else {
                        mine.iter().map(|r| r.duration_ms).sum::<u64>() / u64::from(runs)
                    },
                    cost_usd: (!costs.is_empty()).then(|| costs.iter().sum()),
                    avg_rubric,
                }
            })
            .collect();
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EvalError {
    #[error("{0}")]
    Invalid(String),
    #[error("Das Übungsprojekt konnte nicht angelegt werden: {0}")]
    Workspace(String),
    #[error("Die Ergebnisse konnten nicht gespeichert werden: {0}")]
    Storage(String),
    #[error("Kein Vergleich mit dieser Kennung gefunden.")]
    NotFound,
}
