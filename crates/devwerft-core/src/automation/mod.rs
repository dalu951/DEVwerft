//! Eigene Automationen in Klartext (ADR-0077): Der Mensch schreibt in eigenen
//! Worten auf, was ein Agent tun soll, und sagt, wann: nach Zeitplan oder wenn
//! beim Git-Dienst, am Produkt oder in DEVwerft selbst etwas passiert (ADR-0139).
//!
//! [`words`] liest aus einem Satz, wann etwas laufen soll (ADR-0121),
//! [`schedule`] rechnet Termine aus, [`events`] findet Neues,
//! [`chain`] wacht über Automationen, die aufeinander folgen,
//! [`AutomationStore`] vergibt jeden Lauf genau einmal, [`again`] wiederholt ihn
//! nach einer Nutzungsgrenze (ADR-0152), [`brief`] schreibt den Auftrag und
//! [`work`] lässt ihn erledigen. [`suggest`] erkennt im Verlauf, was sich zu
//! automatisieren lohnt (ADR-0159). Die App stößt das nur an.

mod again;
pub mod brief;
mod chain;
pub mod events;
pub mod schedule;
mod store;
pub mod suggest;
pub mod words;
pub mod work;

use std::path::PathBuf;

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

use crate::flow::CheckOutcome;
use crate::foreign::Hidden;
use crate::harness::{Autonomy, HarnessKind, Tokens};

pub use schedule::{Monthly, Times};
pub(crate) use store::RUNS_KEPT;
pub use store::{AutomationStore, Claim, Hold, Moment, portable};

/// So viel Text darf ein Auftrag haben.
const MAX_TASK: usize = 8000;
const MAX_NAME: usize = 80;
const MAX_FILTER: usize = 100;
/// Mehr Läufe am Tag wären keine Grenze mehr.
const MAX_RUNS_PER_DAY: u32 = 50;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AutomationError {
    #[error("{0}")]
    Invalid(String),
    #[error("Diese Automation gibt es nicht mehr.")]
    Unknown,
    #[error("Diese Automation arbeitet gerade. Halte sie zuerst an.")]
    Busy,
    #[error("Wähle, auf welche Automation diese warten soll.")]
    NoPredecessor,
    #[error("Die Automation, auf die diese wartet, gibt es nicht mehr. Wähle eine andere.")]
    LostPredecessor,
    #[error("Diese Automationen würden sich im Kreis gegenseitig starten.")]
    Circle,
    #[error("Höchstens drei Automationen dürfen aufeinander folgen.")]
    ChainTooLong,
    /// Eine kaputte Datei wird nie überschrieben: In ihr steht, was schon lief.
    #[error("Die Automationen lassen sich nicht lesen: {0}")]
    Unreadable(String),
    #[error("Die Automationen lassen sich nicht speichern: {0}")]
    Io(String),
}

/// Welche neuen Issues oder Kommentare zählen.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// Nur, wenn dieser Text vorkommt (Titel, Text oder Label). Leer: alles.
    pub contains: String,
    /// Nur, was das eigene Konto geschrieben hat.
    pub mine_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CiResult {
    Red,
    Green,
    Any,
}

/// Was mit dem veröffentlichten Produkt passiert sein soll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProductChange {
    Down,
    /// Nach einer Störung wieder da.
    Up,
    Any,
}

/// Wann eine Automation läuft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Trigger {
    Schedule(Times),
    /// Einmal im Monat.
    Monthly(Monthly),
    Issue(Filter),
    Comment(Filter),
    Ci {
        on: CiResult,
    },
    /// Ein Pull Request wurde zusammengeführt.
    Merged(Filter),
    /// Eine neue Version des Projekts, erkennbar am Tag (`v1.2.0`).
    Release,
    /// Der Wächter meldet das Produkt gestört oder wieder da (ADR-0073).
    Product {
        on: ProductChange,
    },
    /// Der Autopilot hat das Projekt fertig geprüft (ADR-0028).
    Care,
    /// Eine andere Automation desselben Projekts ist fertig.
    After {
        automation: String,
    },
}

impl Trigger {
    /// Wartet auf ein Ereignis statt auf die Uhr.
    pub fn is_event(&self) -> bool {
        !matches!(self, Trigger::Schedule(_) | Trigger::Monthly(_))
    }

    /// Bringt dieser Anlass Texte in den Auftrag, an denen Dritte
    /// mitgeschrieben haben können? Zum Produkt kommt nur, was der Wächter
    /// selbst gemessen hat.
    pub fn is_foreign(&self) -> bool {
        self.is_event() && !matches!(self, Trigger::Product { .. })
    }

    /// Fragt dieser Auslöser einen Dienst im Netz?
    pub fn is_remote(&self) -> bool {
        matches!(
            self,
            Trigger::Issue(_) | Trigger::Comment(_) | Trigger::Merged(_) | Trigger::Release
        )
    }

    fn due(&self, last: NaiveDateTime, now: NaiveDateTime) -> Option<NaiveDateTime> {
        match self {
            Trigger::Schedule(times) => times.due(last, now),
            Trigger::Monthly(monthly) => monthly.due(last, now),
            _ => None,
        }
    }

    fn next(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        match self {
            Trigger::Schedule(times) => times.next(now),
            Trigger::Monthly(monthly) => monthly.next(now),
            _ => None,
        }
    }

    /// Die nächsten Termine nach `now`, zum Nachsehen vor dem Speichern.
    pub fn upcoming(&self, now: NaiveDateTime, count: usize) -> Vec<NaiveDateTime> {
        std::iter::successors(self.next(now), |slot| self.next(*slot))
            .take(count)
            .collect()
    }
}

/// Eigene Grenzen, zusätzlich zum Budget der App und des Projekts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub runs_per_day: u32,
    pub monthly_usd: Option<f64>,
    pub monthly_tokens: Option<u64>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            runs_per_day: 5,
            monthly_usd: Some(5.0),
            monthly_tokens: None,
        }
    }
}

/// Was der Mensch einstellt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub project: PathBuf,
    #[serde(default)]
    pub name: String,
    /// Der Auftrag in den Worten des Nutzers.
    pub task: String,
    pub trigger: Trigger,
    pub harness: HarnessKind,
    pub autonomy: Autonomy,
    #[serde(default)]
    pub limits: Limits,
}

impl Draft {
    /// Prüft und glättet die Angaben.
    fn checked(mut self) -> Result<Self, AutomationError> {
        let invalid = |text: &str| Err(AutomationError::Invalid(text.into()));
        self.task = self.task.trim().to_string();
        if self.task.is_empty() {
            return invalid("Beschreibe, was die Automation tun soll.");
        }
        if self.task.chars().count() > MAX_TASK {
            return invalid("Der Auftrag ist zu lang (höchstens 8000 Zeichen).");
        }
        let name = match self.name.trim() {
            "" => self.task.lines().next().unwrap_or_default(),
            name => name,
        };
        self.name = crate::harness::shorten(name, MAX_NAME);
        match &mut self.trigger {
            Trigger::Schedule(times) => {
                times.days.sort_unstable();
                times.days.dedup();
                if times.days.is_empty() {
                    return invalid("Wähle mindestens einen Wochentag.");
                }
                if times.days.iter().any(|d| *d > 6) || times.hour > 23 || times.minute > 59 {
                    return invalid("Diese Uhrzeit oder dieser Wochentag ist ungültig.");
                }
            }
            Trigger::Monthly(monthly) => {
                if !(1..=31).contains(&monthly.day) || monthly.hour > 23 || monthly.minute > 59 {
                    return invalid("Diese Uhrzeit oder dieser Tag im Monat ist ungültig.");
                }
            }
            Trigger::Issue(filter) | Trigger::Comment(filter) | Trigger::Merged(filter) => {
                filter.contains = filter.contains.trim().to_string();
                if filter.contains.chars().count() > MAX_FILTER {
                    return invalid("Der Suchtext ist zu lang (höchstens 100 Zeichen).");
                }
            }
            // Ob es die andere Automation gibt, weiß erst der Speicher.
            Trigger::Ci { .. }
            | Trigger::Release
            | Trigger::Product { .. }
            | Trigger::Care
            | Trigger::After { .. } => {}
        }
        // Der Probelauf und „nur lesen“ brauchen einen Agenten, der das kann.
        if !self.harness.supports(Autonomy::ReadOnly) || !self.harness.supports(self.autonomy) {
            return invalid("Dieser Agent bietet die gewählte Freiheitsstufe nicht an.");
        }
        // Fremde Texte und freie Hand passen nicht zusammen (ADR-0077).
        if self.trigger.is_foreign() && self.autonomy == Autonomy::Autonomous {
            return invalid(
                "Bei diesem Auslöser können andere mitschreiben. Deshalb darf der Agent dort \
                 keine Befehle selbstständig ausführen.",
            );
        }
        if !(1..=MAX_RUNS_PER_DAY).contains(&self.limits.runs_per_day) {
            return invalid("Erlaube zwischen 1 und 50 Läufe am Tag.");
        }
        if self
            .limits
            .monthly_usd
            .is_some_and(|usd| !usd.is_finite() || usd <= 0.0)
            || self.limits.monthly_tokens == Some(0)
        {
            return invalid("Ein Budget muss größer als null sein.");
        }
        Ok(self)
    }
}

/// Was schon dran war. Nur wer das hier speichert, darf starten.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Marks {
    /// Letzter vergebener Termin oder Zeitpunkt des Einschaltens, in Ortszeit.
    pub slot: Option<NaiveDateTime>,
    pub events: Option<events::Seen>,
}

/// Verbrauch und Läufe im laufenden Zeitraum.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    /// `2026-12-23`
    pub day: String,
    pub runs: u32,
    /// `2026-12`
    pub month: String,
    pub usd: f64,
    pub tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cause {
    Schedule,
    Issue,
    Comment,
    Ci,
    Merged,
    Release,
    Product,
    Care,
    After,
    /// Probelauf von Hand: liest nur und verbraucht keinen Termin.
    Trial,
}

impl Cause {
    /// Kein fremder Text ist im Spiel: Die Arbeitskopie darf eingerichtet
    /// werden und ihr Code laufen.
    pub fn is_trusted(self) -> bool {
        matches!(self, Cause::Schedule | Cause::Product)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RunStatus {
    Running,
    Done,
    Failed,
    Cancelled,
    /// Die App endete mittendrin. Der Lauf beginnt nicht von selbst noch einmal.
    Interrupted,
    /// An einer Nutzungsgrenze beendet und zur Wiederholung vorgemerkt (ADR-0152).
    Postponed,
}

/// Eine Prüfung von DEVwerft nach Änderungen des Agenten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckNote {
    pub name: String,
    pub outcome: CheckOutcome,
    /// Warum sie nicht lief.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// Was ein Lauf hinterlassen hat.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    /// Bericht des Agenten oder der Grund, warum es nicht ging.
    pub report: String,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
    /// Arbeitskopie mit den Änderungen, zu finden unter „Parallel“.
    pub worktree: Option<String>,
    pub files: Vec<String>,
    pub checks: Vec<CheckNote>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub started: i64,
    pub finished: Option<i64>,
    pub cause: Cause,
    pub status: RunStatus,
    /// Der planmäßige Termin, bei Läufen nach Zeitplan.
    #[serde(default)]
    pub slot: Option<NaiveDateTime>,
    /// Wiederholt einen Lauf, der an eine Nutzungsgrenze stieß.
    #[serde(default)]
    pub again: bool,
    /// Worum es ging, z. B. `#12 Suche fehlt`. Bereinigter Text von Dritten.
    #[serde(default)]
    pub subjects: Vec<String>,
    /// Weitere Ereignisse, die nicht mehr in die Liste passten.
    #[serde(default)]
    pub more: usize,
    /// Versteckter Text aus den Ereignissen, der nicht zum Agenten ging.
    #[serde(default)]
    pub hidden: Vec<Hidden>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Automation {
    pub id: String,
    #[serde(flatten)]
    pub draft: Draft,
    pub enabled: bool,
    pub created: i64,
    #[serde(default)]
    pub marks: Marks,
    #[serde(default)]
    pub tally: Tally,
    /// Warum gerade nicht nachgesehen werden kann, z. B. ohne Konto.
    #[serde(default)]
    pub problem: Option<String>,
    /// Zählt die Läufe, für ihre Kennung.
    #[serde(default)]
    counter: u64,
    /// Die Wiederholung nach einer Nutzungsgrenze.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    again: Option<again::Again>,
    /// Neueste zuerst.
    #[serde(default)]
    pub runs: Vec<Run>,
}

impl Automation {
    pub fn running(&self) -> bool {
        self.runs.iter().any(|r| r.status == RunStatus::Running)
    }

    /// Nächster Termin in Ortszeit. `None` bei Ereignissen und wenn sie aus ist.
    pub fn next_slot(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        self.enabled.then(|| self.draft.trigger.next(now)).flatten()
    }
}
