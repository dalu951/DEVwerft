//! Was beim Ende der App noch lief (ADR-0099). Beim nächsten Start gilt es als
//! unterbrochen, und der Mensch erfährt davon genau einmal.

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

use super::{Entry, FlowRecord, FlowStore, HistoryStore, SessionRecord, SessionStatus};
use crate::harness::SessionEvent;

/// Steht im Verlauf, wo der Agent auf eine Antwort wartete.
pub const LEFT_OPEN: &str = "Ohne Antwort, DEVwerft wurde vorher beendet";

/// Eine Arbeit, die mit der App endete.
#[derive(Debug, Clone, PartialEq)]
pub struct CutOff {
    /// Verlaufs-ID.
    pub id: String,
    pub project: PathBuf,
    pub title: String,
    /// Die letzte Frage oder Freigabe, auf die der Agent noch wartete.
    pub asked: Option<SessionEvent>,
    /// Das letzte Lebenszeichen (Unix-Sekunden).
    pub at: i64,
}

impl SessionRecord {
    /// Hält fest, dass die Arbeit unterbrochen wurde. `None`, wenn sie zu Ende war.
    pub fn cut_off(&mut self) -> Option<CutOff> {
        if self.status != SessionStatus::Running {
            return None;
        }
        self.status = SessionStatus::Interrupted;
        self.unsay();
        let mut asked = None;
        for entry in &mut self.entries {
            if let Entry::Request {
                event,
                answered: answered @ None,
            } = entry
            {
                // Beantworten lässt sie sich nicht mehr, der Agent fragt neu.
                *answered = Some(LEFT_OPEN.into());
                asked = Some(event.clone());
            }
        }
        Some(CutOff {
            id: self.id.clone(),
            project: self.project.clone(),
            title: self.title.clone(),
            asked,
            at: self.updated_at,
        })
    }
}

impl FlowRecord {
    /// Wie bei [`SessionRecord::cut_off`]. „Mein Produkt“ geht nach dem Start von
    /// selbst weiter, seine Abläufe bleiben deshalb, wie sie sind.
    pub fn cut_off(&mut self) -> Option<CutOff> {
        if self.status != SessionStatus::Running || self.of_product() {
            return None;
        }
        self.status = SessionStatus::Interrupted;
        Some(CutOff {
            id: self.id.clone(),
            project: self.project.clone(),
            title: self.title.clone(),
            asked: None,
            at: self.updated_at,
        })
    }
}

/// Einträge, die noch als laufend gelten könnten. Der Verlauf kann groß sein und
/// der Start wartet hierauf, deshalb wird nur gelesen, was infrage kommt.
fn running<T: DeserializeOwned>(dir: &Path) -> Vec<T> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| fs::read_to_string(e.path()).ok())
        // In Texten stünden die Anführungszeichen maskiert.
        .filter(|text| text.contains(r#""running""#))
        .filter_map(|text| serde_json::from_str(&text).ok())
        .collect()
}

impl HistoryStore {
    /// Beim Start der App, bevor ein Agent läuft: Was noch als laufend gilt,
    /// brach mit ihr ab. `tell` erfährt es, bevor es gespeichert ist. Endet die
    /// App dazwischen, kommt es noch einmal, statt zu fehlen.
    pub fn recover(&self, mut tell: impl FnMut(CutOff)) -> Result<(), super::HistoryError> {
        for mut record in running::<SessionRecord>(self.dir()) {
            if let Some(cut) = record.cut_off() {
                tell(cut);
                self.save(&record)?;
            }
        }
        Ok(())
    }
}

impl FlowStore {
    /// Wie [`HistoryStore::recover`].
    pub fn recover(&self, mut tell: impl FnMut(CutOff)) -> Result<(), super::HistoryError> {
        for mut record in running::<FlowRecord>(self.dir()) {
            if let Some(cut) = record.cut_off() {
                tell(cut);
                self.save(&record)?;
            }
        }
        Ok(())
    }
}
