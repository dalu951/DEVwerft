//! Zwischenstand des Ablaufs (ADR-0079). Nach jedem abgeschlossenen Schritt
//! steht hier alles, was der Rest braucht. So geht es nach einer
//! Nutzungsgrenze, nach dem Anhalten oder nach einem Absturz am letzten
//! geprüften Stand weiter, ohne fertige Schritte zu wiederholen.

use serde::{Deserialize, Serialize};

use super::{Phase, Spent};
use crate::proof::{Alarm, TestFile};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// Der letzte abgeschlossene Schritt.
    pub done: Phase,
    pub branch: String,
    #[serde(default)]
    pub base: Option<String>,
    /// Commit, von dem der Branch ausgeht.
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub plan: String,
    /// Zusammenfassung der Umsetzung.
    #[serde(default)]
    pub implemented: String,
    /// Gesetzt, sobald die Arbeit committet ist.
    #[serde(default)]
    pub commit: Option<String>,
    /// Die Roadmap-Aufgabe ist als erledigt eingetragen und mit committet.
    #[serde(default)]
    pub closed: bool,
    /// Die Dateien am Ende des letzten Schritts (Kennung eines Stands, ADR-0075).
    #[serde(default)]
    pub files: Option<String>,
    /// Die Tests in geänderten Dateien nach „Tests zuerst“ (ADR-0083).
    #[serde(default)]
    pub tests: Vec<TestFile>,
    /// Hinweise zu Tests, die geblieben sind.
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    #[serde(default)]
    pub memory: Memory,
}

/// Womit der Agent dort weitermacht, wo er war.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub conversation: Option<String>,
    /// Manche Agenten melden die Kosten der ganzen Unterhaltung. Ohne den
    /// Stand von vorher zählten sie nach dem Fortsetzen doppelt.
    #[serde(default)]
    pub spent: Spent,
    /// Die eigene Unterhaltung eines kleineren Modells (ADR-0137).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<Box<Memory>>,
    /// Das starke Modell hat von ihm übernommen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raised: bool,
}

impl Progress {
    pub(super) fn new(branch: String, base: Option<String>, start: Option<String>) -> Self {
        Self {
            done: Phase::Prepare,
            branch,
            base,
            start,
            plan: String::new(),
            implemented: String::new(),
            commit: None,
            closed: false,
            files: None,
            tests: Vec::new(),
            alarms: Vec::new(),
            memory: Memory::default(),
        }
    }

    /// Der Schritt, mit dem es weitergeht.
    pub fn next(&self) -> Phase {
        Phase::ALL
            .into_iter()
            .find(|p| *p > self.done)
            .unwrap_or(Phase::Deliver)
    }

    /// Steht vor dem ersten Auftrag nach einer Unterbrechung. Der Plan gehört
    /// dazu, weil der Agent die Unterhaltung vergessen haben kann.
    pub(super) fn note(&self) -> Option<String> {
        if self.done < Phase::Plan {
            return None;
        }
        let finished = Phase::ALL
            .into_iter()
            .filter(|p| *p <= self.done && *p != Phase::Prepare)
            .map(|p| match p {
                Phase::Prepare | Phase::Plan => "planning",
                Phase::Tests => "writing the failing tests",
                Phase::Implement => "implementing",
                Phase::Review => "review",
                Phase::Verify => "verification",
                Phase::Deliver => "delivery",
            })
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "This feature workflow was interrupted and continues now on branch `{}`. Already \
             finished: {finished}. Do not repeat these steps. Part of the current step may already \
             be in the files, so look at the uncommitted changes first, keep what is right and \
             finish the rest.\nThe plan everyone agreed on:\n<plan>\n{}\n</plan>\n\n",
            self.branch, self.plan
        ))
    }
}

/// Bewahrt den Zwischenstand auf. Klappt das nicht, läuft die Arbeit weiter;
/// nur ein Fortsetzen begänne dann früher.
pub trait Journal {
    fn keep(&mut self, progress: &Progress);
}
