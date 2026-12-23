//! Zurückgesetzte Dateien im Verlauf einer Sitzung (ADR-0075). Der Verlauf
//! behält alles, aber was zurückgenommen ist, zählt danach nicht mehr.

use std::collections::HashMap;

use super::HistoryError;
use super::record::{Entry, SessionRecord, title_of};

impl SessionRecord {
    /// Hält fest, welcher Stand vor dem letzten Auftrag galt.
    pub fn set_checkpoint(&mut self, id: &str) {
        if let Some(Entry::Task { checkpoint, .. }) = self
            .entries
            .iter_mut()
            .rev()
            .find(|e| matches!(e, Entry::Task { .. }))
        {
            *checkpoint = Some(id.to_string());
        }
    }

    /// Ob ein Eintrag diesen Stand nennt.
    pub fn knows(&self, id: &str) -> bool {
        self.entries.iter().any(|e| checkpoint_of(e) == Some(id))
    }

    /// Die Dateien stehen wieder auf dem Stand `to`. `before` ist der Stand von
    /// eben. Liefert den Eintrag für die Anzeige.
    pub fn reset(&mut self, to: &str, before: &str, now: i64) -> Result<Entry, HistoryError> {
        let target = self
            .entries
            .iter()
            .rev()
            .find(|e| checkpoint_of(e) == Some(to));
        let task = match target.ok_or(HistoryError::NotFound)? {
            Entry::Task { text, .. } => Some(title_of(text)),
            _ => None,
        };
        let entry = Entry::Reset {
            task,
            to: to.to_string(),
            checkpoint: before.to_string(),
        };
        self.push(entry.clone());
        self.updated_at = now;
        Ok(entry)
    }

    /// Was vom Verlauf noch gilt: ohne die Aufträge, deren Arbeit der Mensch
    /// zurückgenommen hat.
    pub fn standing(&self) -> Vec<&Entry> {
        standing(&self.entries)
    }

    /// Was vor dem Auftrag mit dem Stand `checkpoint` galt, und dieser Auftrag.
    pub(super) fn before(&self, checkpoint: &str) -> Option<(Vec<&Entry>, &str)> {
        self.entries
            .iter()
            .enumerate()
            .rev()
            .find_map(|(at, e)| match e {
                Entry::Task { text, .. } if checkpoint_of(e) == Some(checkpoint) => {
                    Some((standing(&self.entries[..at]), text.as_str()))
                }
                _ => None,
            })
    }

    /// Der Auftrag, wie ihn der Agent bekommt. Hat der Mensch seit dem letzten
    /// die Dateien zurückgesetzt, muss er das wissen: In seiner Unterhaltung
    /// stehen noch die alten.
    pub fn brief_agent(&self, task: &str) -> String {
        let since = self
            .entries
            .iter()
            .rev()
            .take_while(|e| !matches!(e, Entry::Task { .. }));
        let mut resets = since.filter_map(|e| match e {
            Entry::Reset { task, .. } => Some(task.as_deref()),
            _ => None,
        });
        let Some(latest) = resets.next() else {
            return task.to_string();
        };
        let to = match latest {
            Some(earlier) => format!("auf den Stand vor dem Auftrag „{earlier}“"),
            None => "auf einen späteren Stand, den ich vorher zurückgenommen hatte".to_string(),
        };
        format!(
            "{task}\n\n(Hinweis: Ich habe die Dateien im Projekt inzwischen zurückgesetzt, {to}. \
             Commits und Branch sind geblieben. Lies Dateien neu, bevor du sie änderst, und stelle \
             Zurückgenommenes nicht von dir aus wieder her.)"
        )
    }
}

fn checkpoint_of(entry: &Entry) -> Option<&str> {
    match entry {
        Entry::Task { checkpoint, .. } => checkpoint.as_deref(),
        Entry::Reset { checkpoint, .. } => Some(checkpoint),
        _ => None,
    }
}

fn standing(entries: &[Entry]) -> Vec<&Entry> {
    let mut kept: Vec<&Entry> = Vec::new();
    // Was bei jedem Stand galt.
    let mut then: HashMap<&str, Vec<&Entry>> = HashMap::new();
    for entry in entries {
        if let Some(id) = checkpoint_of(entry) {
            then.insert(id, kept.clone());
        }
        match entry {
            Entry::Reset { to, .. } => {
                if let Some(earlier) = then.get(to.as_str()) {
                    kept.clone_from(earlier);
                }
            }
            _ => kept.push(entry),
        }
    }
    kept
}
