//! Große Versionssprünge geführt umstellen (ADR-0091): Anleitung lesen,
//! Fundstellen auflisten, Version anheben, in kleinen Schritten ändern, prüfen
//! und nach Resten suchen. Alles in einer Arbeitskopie, das Projekt selbst
//! bleibt, wie es ist. Klappt es nicht, sagt das Ergebnis, woran es lag.

mod brief;
mod checkpoint;
mod finds;
mod guide;
mod pr;
mod run;
mod store;

use serde::{Deserialize, Serialize};

use crate::care::Project;
use crate::flow::CheckOutcome;
use crate::foreign::Hidden;
use crate::hunt::Answer;
use crate::proof::Alarm;

pub use checkpoint::{Checkpoint, CheckpointFile};
pub(crate) use finds::muted;
pub use finds::{Finds, Hit};
pub use guide::{Guide, Leap, Origin, find as find_guide};
pub use pr::pull_request;
pub use run::{Desk, Tools, upgrade};
pub(crate) use store::CLOSED;
pub use store::{Upgrade, UpgradeError, UpgradeStore};

/// Was umgestellt werden soll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Jump {
    pub project: Project,
    pub name: String,
    pub current: String,
    pub target: String,
}

impl Jump {
    /// Kurz für Listen, Branch und Pull Request.
    pub fn title(&self) -> String {
        format!("{} {} → {}", self.name, self.current, self.target)
    }
}

/// Woran der Ablauf gerade arbeitet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    SettingUp,
    /// Prüfungen vor der Umstellung.
    Baseline,
    /// Fundstellen und Anleitung.
    Reading,
    Planning,
    Raising,
    Changing,
    Checking,
    Fixing,
    /// Der Agent liest die ganze Änderung noch einmal.
    Leftovers,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub title: String,
    pub detail: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckNote {
    pub name: String,
    pub outcome: CheckOutcome,
}

/// Eine Stelle mit alter Schreibweise, die mit Grund bleibt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(flatten)]
    pub hit: Hit,
    pub why: String,
}

/// Ein Paket, das mit angehoben wurde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Companion {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Ending {
    /// Geprüft und ohne Reste.
    Done,
    /// `reason` ist ein ganzer Satz, `detail` die Ausgabe oder die Worte des
    /// Agenten dazu.
    Stopped {
        reason: String,
        detail: String,
    },
    Cancelled,
}

/// Der Stand eines Ablaufs, für die Anzeige und zum Nachlesen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub stage: Option<Stage>,
    pub finds: Finds,
    pub origins: Vec<Origin>,
    /// Abschnitte der Anleitung, die nicht in den Auftrag passten.
    pub left_out: usize,
    pub hidden: Vec<Hidden>,
    pub summary: String,
    pub companions: Vec<Companion>,
    pub steps: Vec<Step>,
    /// Alte Schreibweisen, nach denen gesucht wird.
    pub old: Vec<String>,
    /// Stellen mit alter Schreibweise vor der Umstellung.
    pub old_total: usize,
    pub before: Vec<CheckNote>,
    pub after: Vec<CheckNote>,
    /// Keine Prüfung führt Tests aus.
    pub untested: bool,
    pub fixes: usize,
    pub leftovers: Vec<Hit>,
    pub kept: Vec<Kept>,
    pub alarms: Vec<Alarm>,
    pub muted: Vec<Hit>,
    /// Die Arbeit passte nicht mehr zum neuen Hauptstand und begann neu.
    pub restarted: bool,
    /// Beendet, aber es lag nicht an der Umstellung: Sie lässt sich fortsetzen.
    pub resumable: bool,
    pub ending: Option<Ending>,
}

/// In welcher Sprache der Agent antwortet.
fn language(answer: Answer) -> &'static str {
    match answer {
        Answer::De => "German",
        Answer::En => "English",
    }
}
