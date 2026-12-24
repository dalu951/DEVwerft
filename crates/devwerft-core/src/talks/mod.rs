//! Gespräche in Pull Requests abarbeiten (ADR-0088): offene Anmerkungen
//! auswählen, den Agenten in einer eigenen Kopie nachbessern und Antworten
//! entwerfen lassen, und erst nach der Freigabe übertragen und antworten.

mod brief;
mod place;
mod send;
mod store;
mod work;

pub use brief::{Answer, brief, parse};
pub use place::{place, place_in};
pub use send::{Approval, SendError, answer_now, send};
pub use store::{Pull, TalkStore};
pub use work::{changes, own_branch, work};

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::automation::CheckNote;
use crate::automation::work::SECRET_SCAN;
use crate::flow::CheckOutcome;
use crate::foreign::Hidden;
use crate::forge::{Talk, TalkComment};
use crate::harness::HarnessKind;

/// Mehr Gespräche bekommt der Agent nicht auf einmal.
pub const AT_ONCE: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Stage {
    Working,
    /// Wartet auf die Freigabe des Menschen.
    Ready,
    Failed,
}

/// Eine Antwort, die auf Freigabe wartet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub talk: Talk,
    pub reply: String,
    /// Der Agent hält es für erledigt.
    pub done: bool,
    /// Schon beim Dienst. Ein zweiter Anlauf sendet sie nicht noch einmal.
    #[serde(default)]
    pub sent: bool,
}

/// Ein Durchgang über die Anmerkungen eines Pull Requests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub number: u64,
    pub title: String,
    /// Branch des Pull Requests beim Dienst.
    pub branch: String,
    pub harness: HarnessKind,
    pub stage: Stage,
    /// Unix-Sekunden, zuletzt geändert.
    pub at: i64,
    pub summary: String,
    pub drafts: Vec<Draft>,
    /// Arbeitskopie mit den Änderungen.
    pub worktree: Option<String>,
    /// Commit, von dem der Agent ausging.
    pub start: Option<String>,
    /// Was nach der Freigabe übertragen wird. `None`: Am Code änderte sich nichts.
    pub commit: Option<String>,
    #[serde(default)]
    pub pushed: bool,
    pub files: Vec<String>,
    pub checks: Vec<CheckNote>,
    /// Aus den Kommentaren entfernter, versteckter Text (ADR-0046).
    pub hidden: Vec<Hidden>,
}

impl Round {
    /// Mit Zugangsdaten im Code überträgt DEVwerft nichts.
    pub fn leaks(&self) -> bool {
        self.commit.is_some()
            && self
                .checks
                .iter()
                .any(|c| c.name == SECRET_SCAN && c.outcome == CheckOutcome::Failed)
    }
}

/// Ein Gespräch, wie die Oberfläche es zeigt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TalkView {
    #[serde(flatten)]
    pub talk: Talk,
    /// Wartet noch auf eine Antwort oder Änderung.
    pub open: bool,
    /// Vorschlag für den nächsten Durchgang.
    pub chosen: bool,
}

/// Der neueste Kommentar eines anderen. An ihm hängt, ob eine Antwort noch gilt.
fn last_foreign(talk: &Talk) -> Option<&TalkComment> {
    talk.comments.iter().rev().find(|c| !c.mine)
}

fn is_bot(author: &str) -> bool {
    author.ends_with("[bot]") || author.contains("_bot_")
}

/// Ordnet ein, was noch offen ist. `answered` kennt je Gespräch den Kommentar,
/// auf den schon geantwortet wurde; nötig ist das bei allgemeinen Kommentaren,
/// die kein Dienst als erledigt führt. `own` heißt: Der Pull Request ist von mir.
///
/// Eigene allgemeine Kommentare fallen weg, etwa die Übersicht eines Reviews.
pub fn view(talks: Vec<Talk>, answered: &HashMap<String, String>, own: bool) -> Vec<TalkView> {
    talks
        .into_iter()
        .filter_map(|talk| {
            let foreign = last_foreign(&talk);
            if foreign.is_none() && talk.spot.is_none() {
                return None;
            }
            let done = match foreign {
                Some(last) => {
                    answered.get(&talk.id) == Some(&last.id)
                        || talk.comments.last().is_some_and(|c| c.mine)
                }
                // Nur Eigenes, z. B. Befunde aus einem Review mit DEVwerft.
                None => talk.comments.len() > 1 || answered.contains_key(&talk.id),
            };
            let open = !talk.resolved && !done;
            let chosen = open
                && match foreign {
                    Some(last) => talk.spot.is_some() || !is_bot(&last.author),
                    None => own,
                };
            Some(TalkView { talk, open, chosen })
        })
        .collect()
}
