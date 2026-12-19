//! Die Ideenliste eines Projekts und ihre Ablage.
//!
//! Die Liste liegt bewusst nicht im Repository, sondern im Datenordner der
//! App: Vorschläge sind Arbeitsstoff des Nutzers, keine Projektgeschichte.
//! Erst eine übernommene Idee wird als Roadmap-Aufgabe Teil des Repositorys.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::IdeaError;
use super::trigger::Trigger;

/// Höchstens so viele neue Ideen nimmt ein Lauf auf.
pub const MAX_PER_RUN: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IdeaKind {
    /// Was als Nächstes ansteht, damit das Projekt vorankommt.
    #[default]
    NextStep,
    /// Neue Funktion oder spürbare Verbesserung für Nutzer.
    Improvement,
    /// Qualität: Tests, Aufräumen, Fehlerbehandlung, Doku, Sicherheit.
    Quality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Small,
    #[default]
    Medium,
    Large,
}

impl Effort {
    /// Schätzung für die Roadmap-Aufgabe. Große Ideen bekommen die Obergrenze
    /// einer Aufgabe; das Einplanen teilt sie danach auf.
    pub fn hours(self) -> f32 {
        match self {
            Effort::Small => 2.0,
            Effort::Medium => 4.0,
            Effort::Large => 8.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IdeaStatus {
    #[default]
    New,
    /// Zurückgestellt: bleibt sichtbar, zählt aber nicht als offen.
    Later,
    /// Als Aufgabe in die Roadmap übernommen.
    Adopted,
    /// Verworfen: wird nicht wieder vorgeschlagen.
    Dismissed,
}

/// Ein Vorschlag, wie ihn der Agent liefert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    #[serde(default)]
    pub kind: IdeaKind,
    pub title: String,
    /// Was konkret zu tun ist.
    #[serde(default)]
    pub detail: String,
    /// Warum es sich lohnt, mit Bezug auf das, was im Projekt zu sehen ist.
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub effort: Effort,
    /// Passende Roadmap-Phase, falls der Agent eine erkennt.
    #[serde(default)]
    pub phase: Option<String>,
    /// Prüfbare Punkte, woran man sieht, dass es erledigt ist.
    #[serde(default)]
    pub acceptance: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Idea {
    pub id: String,
    pub kind: IdeaKind,
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub why: String,
    #[serde(default)]
    pub effort: Effort,
    #[serde(default)]
    pub phase: Option<String>,
    #[serde(default)]
    pub acceptance: Vec<String>,
    #[serde(default)]
    pub status: IdeaStatus,
    /// Was den Vorschlag ausgelöst hat.
    pub trigger: Trigger,
    /// Sekunden seit 1970 (UTC).
    pub created: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided: Option<i64>,
    /// Roadmap-Aufgabe nach der Übernahme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

/// Alle Ideen eines Projekts und wann zuletzt gesucht wurde.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct IdeaBook {
    #[serde(default)]
    pub ideas: Vec<Idea>,
    /// Letzter abgeschlossener Lauf (Sekunden seit 1970, UTC).
    #[serde(default)]
    pub last_run: Option<i64>,
    #[serde(default)]
    pub last_trigger: Option<Trigger>,
    /// Was der letzte Lauf meldete, wenn er scheiterte.
    #[serde(default)]
    pub last_error: Option<String>,
    /// Stand des Hauptbranchs beim letzten Blick, um Merges zu erkennen.
    #[serde(default)]
    pub branch_signature: Option<String>,
}

/// Wörter eines Titels für den Vergleich: klein, ohne Satzzeichen und
/// Füllwörter.
fn words(text: &str) -> BTreeSet<String> {
    const STOP: &[&str] = &[
        "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "und", "oder", "für",
        "mit", "von", "im", "in", "am", "an", "auf", "zu", "zum", "zur", "the", "a", "an", "and",
        "or", "for", "with", "to", "of", "in", "on",
    ];
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1 && !STOP.contains(w))
        .map(str::to_string)
        .collect()
}

/// Sind zwei Titel im Kern dieselbe Idee?
pub(super) fn similar(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let shared = a.intersection(&b).count() as f32;
    let smaller = a.len().min(b.len()) as f32;
    let union = a.union(&b).count() as f32;
    // Gleich oder fast gleich, oder der kürzere Titel steckt fast ganz im längeren.
    shared / union >= 0.6 || (smaller >= 2.0 && shared / smaller >= 0.85)
}

impl IdeaBook {
    pub fn get(&self, id: &str) -> Option<&Idea> {
        self.ideas.iter().find(|i| i.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Result<&mut Idea, IdeaError> {
        self.ideas
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| IdeaError::Unknown(id.into()))
    }

    /// Offene Ideen (neu), neueste zuerst.
    pub fn open(&self) -> Vec<&Idea> {
        let mut list: Vec<_> = self
            .ideas
            .iter()
            .filter(|i| i.status == IdeaStatus::New)
            .collect();
        list.sort_by_key(|i| std::cmp::Reverse(i.created));
        list
    }

    pub fn open_count(&self) -> usize {
        self.ideas
            .iter()
            .filter(|i| i.status == IdeaStatus::New)
            .count()
    }

    fn next_id(&self) -> String {
        let max = self
            .ideas
            .iter()
            .filter_map(|i| i.id.strip_prefix("I-")?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        format!("I-{:03}", max + 1)
    }

    /// Nimmt Vorschläge auf. Was es schon gibt (auch verworfen oder
    /// übernommen) oder was im selben Lauf doppelt kommt, fällt weg. Liefert
    /// die IDs der neuen Ideen.
    pub fn add(&mut self, proposals: Vec<Proposal>, trigger: Trigger, now: i64) -> Vec<String> {
        let mut added = Vec::new();
        for p in proposals {
            if added.len() >= MAX_PER_RUN {
                break;
            }
            let title = p.title.trim();
            if title.is_empty() || self.ideas.iter().any(|i| similar(&i.title, title)) {
                continue;
            }
            let id = self.next_id();
            self.ideas.push(Idea {
                id: id.clone(),
                kind: p.kind,
                title: title.chars().take(140).collect(),
                detail: p.detail.trim().to_string(),
                why: p.why.trim().to_string(),
                effort: p.effort,
                phase: p.phase.filter(|s| !s.trim().is_empty()),
                acceptance: p
                    .acceptance
                    .into_iter()
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .collect(),
                status: IdeaStatus::New,
                trigger,
                created: now,
                decided: None,
                task: None,
            });
            added.push(id);
        }
        added
    }

    /// Setzt den Status einer Idee (verwerfen, zurückstellen, wieder öffnen).
    pub fn set_status(&mut self, id: &str, status: IdeaStatus, now: i64) -> Result<(), IdeaError> {
        let idea = self.get_mut(id)?;
        if idea.status == IdeaStatus::Adopted && status != IdeaStatus::Adopted {
            return Err(IdeaError::AlreadyAdopted(
                idea.task.clone().unwrap_or_default(),
            ));
        }
        idea.status = status;
        idea.decided = (status != IdeaStatus::New).then_some(now);
        Ok(())
    }

    /// Merkt die Übernahme in die Roadmap.
    pub fn mark_adopted(&mut self, id: &str, task: &str, now: i64) -> Result<(), IdeaError> {
        let idea = self.get_mut(id)?;
        idea.status = IdeaStatus::Adopted;
        idea.task = Some(task.into());
        idea.decided = Some(now);
        Ok(())
    }

    /// Hält das Ende eines Laufs fest.
    pub fn finish_run(&mut self, trigger: Trigger, now: i64, error: Option<String>) {
        self.last_run = Some(now);
        self.last_trigger = Some(trigger);
        self.last_error = error;
    }
}

/// Datei der Ideenliste für ein Projekt im Ordner `dir`. Der Name leitet sich
/// stabil aus dem Projektpfad ab (FNV-1a), damit er Neustarts übersteht.
pub fn book_path(dir: &Path, project: &Path) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in project.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    dir.join(format!("{hash:016x}.json"))
}

/// Lädt die Ideenliste (leer, wenn es noch keine gibt).
pub fn load(path: &Path) -> Result<IdeaBook, IdeaError> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| IdeaError::Io(e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(IdeaBook::default()),
        Err(e) => Err(IdeaError::Io(e.to_string())),
    }
}

/// Speichert die Ideenliste über eine Zwischendatei, damit ein Absturz keine
/// halbe Datei hinterlässt.
pub fn save(path: &Path, book: &IdeaBook) -> Result<(), IdeaError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| IdeaError::Io(e.to_string()))?;
    }
    let text = serde_json::to_string_pretty(book).map_err(|e| IdeaError::Io(e.to_string()))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| IdeaError::Io(e.to_string()))?;
    fs::rename(&tmp, path).map_err(|e| IdeaError::Io(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(title: &str) -> Proposal {
        Proposal {
            kind: IdeaKind::Improvement,
            title: title.into(),
            detail: "Konkret".into(),
            why: "Weil".into(),
            effort: Effort::Small,
            phase: None,
            acceptance: vec!["  geht ".into(), "".into()],
        }
    }

    #[test]
    fn erkennt_aehnliche_titel() {
        assert!(similar(
            "Tests für den Export schreiben",
            "Tests für Export schreiben"
        ));
        assert!(similar("Dark Mode", "Dark Mode für die Einstellungen"));
        assert!(!similar("Dark Mode", "Export nach PDF"));
        assert!(!similar("", "Export"));
    }

    #[test]
    fn nimmt_neue_auf_und_ueberspringt_doppelte() {
        let mut book = IdeaBook::default();
        let added = book.add(
            vec![
                proposal("Export nach PDF"),
                proposal("Export nach PDF!"),
                proposal("  "),
                proposal("Ladezeiten messen"),
            ],
            Trigger::Manual,
            100,
        );
        assert_eq!(added, vec!["I-001", "I-002"]);
        assert_eq!(book.ideas[0].acceptance, vec!["geht"]);
        // Verworfenes kommt nicht wieder.
        book.set_status("I-001", IdeaStatus::Dismissed, 200)
            .unwrap();
        let again = book.add(vec![proposal("Export nach PDF")], Trigger::Interval, 300);
        assert!(again.is_empty());
        assert_eq!(book.open_count(), 1);
    }

    #[test]
    fn begrenzt_einen_lauf() {
        let mut book = IdeaBook::default();
        let many = (0..10)
            .map(|i| proposal(&format!("Idee Nummer {i} zu Thema{i}")))
            .collect();
        assert_eq!(book.add(many, Trigger::Manual, 1).len(), MAX_PER_RUN);
    }

    #[test]
    fn status_und_uebernahme() {
        let mut book = IdeaBook::default();
        book.add(vec![proposal("A b c")], Trigger::AfterStep, 1);
        book.set_status("I-001", IdeaStatus::Later, 2).unwrap();
        assert_eq!(book.get("I-001").unwrap().decided, Some(2));
        book.set_status("I-001", IdeaStatus::New, 3).unwrap();
        assert_eq!(book.get("I-001").unwrap().decided, None);
        book.mark_adopted("I-001", "T-007", 4).unwrap();
        assert!(matches!(
            book.set_status("I-001", IdeaStatus::Dismissed, 5),
            Err(IdeaError::AlreadyAdopted(t)) if t == "T-007"
        ));
        assert!(matches!(
            book.set_status("I-404", IdeaStatus::New, 5),
            Err(IdeaError::Unknown(_))
        ));
    }

    #[test]
    fn offene_neueste_zuerst() {
        let mut book = IdeaBook::default();
        book.add(vec![proposal("Erste Sache")], Trigger::Manual, 1);
        book.add(vec![proposal("Zweite Aufgabe")], Trigger::Manual, 2);
        let open: Vec<_> = book.open().iter().map(|i| i.id.clone()).collect();
        assert_eq!(open, vec!["I-002", "I-001"]);
    }

    #[test]
    fn speichert_und_laedt() {
        let dir = tempfile::tempdir().unwrap();
        let path = book_path(dir.path(), Path::new("/home/a/projekt"));
        assert_eq!(path, book_path(dir.path(), Path::new("/home/a/projekt")));
        assert_ne!(path, book_path(dir.path(), Path::new("/home/a/anderes")));
        assert_eq!(load(&path).unwrap(), IdeaBook::default());
        let mut book = IdeaBook::default();
        book.add(vec![proposal("Speichern")], Trigger::Merge, 9);
        book.finish_run(Trigger::Merge, 10, None);
        save(&path, &book).unwrap();
        assert_eq!(load(&path).unwrap(), book);
        fs::write(&path, "kaputt").unwrap();
        assert!(matches!(load(&path), Err(IdeaError::Io(_))));
    }
}
