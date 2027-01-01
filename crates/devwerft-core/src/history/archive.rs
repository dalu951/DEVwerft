//! Der ganze Verlauf an einer Stelle (ADR-0066): Sitzungen und Abläufe
//! auflisten, durchsuchen, in den Papierkorb legen und zurückholen.
//!
//! Von selbst löscht hier nichts. Die Aufräumregel verschiebt nur in den
//! Papierkorb; endgültig entfernt ausschließlich [`Archive::purge`], und das
//! ruft nur der Mensch auf.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::index::{Index, Row, SnippetPart};
use super::{
    Entry, FlowStore, FlowSummary, HistoryError, HistoryStore, SessionStatus, SessionSummary,
    is_valid_id,
};
use crate::storage::{with_path_lock, write_atomic};

const TRASH: &str = "papierkorb";
/// Kürzere Fristen bietet die Regel nicht an.
const MIN_DAYS: u32 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Freie Sitzung (ADR-0018).
    Session,
    /// Geführter Feature-Ablauf (ADR-0024).
    Flow,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Session, Kind::Flow];

    pub(super) fn key(self) -> &'static str {
        match self {
            Kind::Session => "session",
            Kind::Flow => "flow",
        }
    }

    pub(super) fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.key() == key)
    }

    fn folder(self) -> &'static str {
        match self {
            Kind::Session => "history",
            Kind::Flow => "flows",
        }
    }
}

/// Bezeichnet einen Eintrag eindeutig.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ItemRef {
    pub kind: Kind,
    pub id: String,
}

/// Kurzform eines Eintrags.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Summary {
    Session(SessionSummary),
    Flow(Box<FlowSummary>),
}

impl Summary {
    fn parse(kind: Kind, json: &str) -> Option<Self> {
        match kind {
            Kind::Session => serde_json::from_str(json).ok().map(Self::Session),
            Kind::Flow => serde_json::from_str(json).ok().map(Self::Flow),
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Session(s) => &s.id,
            Self::Flow(f) => &f.id,
        }
    }

    pub fn title(&self) -> &str {
        match self {
            Self::Session(s) => &s.title,
            Self::Flow(f) => &f.title,
        }
    }

    fn status(&mut self) -> &mut SessionStatus {
        match self {
            Self::Session(s) => &mut s.status,
            Self::Flow(f) => &mut f.status,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub kind: Kind,
    pub summary: Summary,
    /// Größe der Datei in Bytes.
    pub size: u64,
    /// Fundstelle, nur bei einer Suche.
    pub snippet: Vec<SnippetPart>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Amount {
    pub items: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Amounts {
    pub history: Amount,
    pub trash: Amount,
}

/// Wann Einträge von selbst in den Papierkorb wandern.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TidyRule {
    /// Tage seit der letzten Änderung, `None`: nie.
    #[serde(default)]
    pub after_days: Option<u32>,
    /// Aus dem Papierkorb Zurückgeholtes. Die Regel lässt es in Ruhe.
    #[serde(default)]
    pub kept: BTreeSet<ItemRef>,
}

/// Ordner des Verlaufs, Verzeichnis und Regel.
#[derive(Debug, Clone)]
pub struct Archive {
    data: PathBuf,
    index: PathBuf,
    rule: PathBuf,
}

impl Archive {
    /// `data`: Datenordner der App, `index`: Datei des Verzeichnisses, `rule`:
    /// Datei der Aufräumregel.
    pub fn new(data: &Path, index: &Path, rule: &Path) -> Self {
        Self {
            data: data.to_path_buf(),
            index: index.to_path_buf(),
            rule: rule.to_path_buf(),
        }
    }

    fn dir(&self, kind: Kind, trashed: bool) -> PathBuf {
        if trashed {
            self.data.join(TRASH).join(kind.folder())
        } else {
            self.data.join(kind.folder())
        }
    }

    fn file(&self, item: &ItemRef, trashed: bool) -> Result<PathBuf, HistoryError> {
        if !is_valid_id(&item.id) {
            return Err(HistoryError::InvalidId);
        }
        let name = format!("{}.json", item.id);
        Ok(self.dir(item.kind, trashed).join(name))
    }

    pub(super) fn synced(&self) -> Result<Index, HistoryError> {
        let mut index = Index::open(&self.index)?;
        for kind in Kind::ALL {
            index.sync(kind, &self.dir(kind, false), &self.dir(kind, true))?;
        }
        Ok(index)
    }

    /// Bringt Liste und Suche auf den neuesten Stand. Läuft beim Start der App
    /// im Hintergrund, damit die erste Suche nicht wartet.
    pub fn refresh(&self) -> Result<(), HistoryError> {
        self.synced()?.read_texts(|kind| self.dir(kind, false))
    }

    /// Einträge, zuletzt benutzte zuerst. Als laufend gespeicherte, die nicht in
    /// `live` stehen, gelten als unterbrochen.
    pub fn list(
        &self,
        kind: Option<Kind>,
        project: Option<&Path>,
        live: &[String],
    ) -> Result<Vec<Item>, HistoryError> {
        Ok(items(self.synced()?.list(kind, false, project)?, live))
    }

    /// Einträge, in denen alle Wörter aus `query` vorkommen.
    pub fn search(
        &self,
        query: &str,
        project: Option<&Path>,
        live: &[String],
    ) -> Result<Vec<Item>, HistoryError> {
        let mut index = self.synced()?;
        index.read_texts(|kind| self.dir(kind, false))?;
        Ok(items(index.search(query, project)?, live))
    }

    /// Womit der Mensch diese Arbeit begann, im vollen Wortlaut. `None`, wenn der
    /// Eintrag weg ist oder der Auftrag allein nicht genügt: mit Anhängen, aus
    /// einem Issue oder aus der Roadmap.
    pub fn opening(&self, item: &ItemRef) -> Option<String> {
        let store = |kind| self.dir(kind, false);
        match item.kind {
            Kind::Session => {
                let record = HistoryStore::new(&store(item.kind)).load(&item.id).ok()?;
                record.entries.into_iter().find_map(|entry| match entry {
                    Entry::Task { text, files, .. } => Some(files.is_empty().then_some(text)),
                    _ => None,
                })?
            }
            Kind::Flow => {
                let record = FlowStore::new(&store(item.kind)).load(&item.id).ok()?;
                let alone =
                    record.issue.is_none() && record.attachments.is_none() && record.task.is_none();
                alone.then_some(record.goal)
            }
        }
    }

    /// Liegt der Eintrag noch im Verlauf, also nicht im Papierkorb?
    pub fn holds(&self, item: &ItemRef) -> bool {
        self.file(item, false).is_ok_and(|file| file.is_file())
    }

    pub fn trash(&self) -> Result<Vec<Item>, HistoryError> {
        Ok(items(self.synced()?.list(None, true, None)?, &[]))
    }

    pub fn amounts(&self) -> Result<Amounts, HistoryError> {
        let index = self.synced()?;
        let amount = |trashed| {
            let (items, bytes) = index.amount(trashed)?;
            Ok::<_, HistoryError>(Amount { items, bytes })
        };
        Ok(Amounts {
            history: amount(false)?,
            trash: amount(true)?,
        })
    }

    /// Ordner mit Anhängen, die ein Eintrag im Verlauf oder im Papierkorb nennt.
    /// Der Papierkorb kommt zweimal dran: So fehlt auch keiner, der gerade
    /// zwischen beiden umzieht.
    pub fn attachment_sets(&self) -> Result<HashSet<String>, HistoryError> {
        let mut sets = self.trashed_attachments()?;
        sets.extend(self.sets(false)?);
        sets.extend(self.trashed_attachments()?);
        Ok(sets)
    }

    /// Nur die aus dem Papierkorb.
    pub fn trashed_attachments(&self) -> Result<HashSet<String>, HistoryError> {
        self.sets(true)
    }

    fn sets(&self, trashed: bool) -> Result<HashSet<String>, HistoryError> {
        let mut sets = HistoryStore::new(&self.dir(Kind::Session, trashed)).attachment_sets()?;
        sets.extend(FlowStore::new(&self.dir(Kind::Flow, trashed)).attachment_sets()?);
        Ok(sets)
    }

    /// IDs aller Sitzungen und Abläufe im Verlauf und im Papierkorb. Ist ein Ordner nicht
    /// lesbar, ist die Antwort ein Fehler: Sonst gälten ihre Stände als
    /// herrenlos (ADR-0075).
    pub fn session_ids(&self) -> Result<HashSet<String>, HistoryError> {
        let mut ids = self.trashed_sessions()?;
        ids.extend(self.ids(Kind::Session, false)?);
        ids.extend(self.ids(Kind::Flow, false)?);
        // Noch einmal, falls eine gerade umzieht.
        ids.extend(self.trashed_sessions()?);
        Ok(ids)
    }

    /// Nur die aus dem Papierkorb.
    pub fn trashed_sessions(&self) -> Result<HashSet<String>, HistoryError> {
        let mut ids = self.ids(Kind::Session, true)?;
        ids.extend(self.ids(Kind::Flow, true)?);
        Ok(ids)
    }

    fn ids(&self, kind: Kind, trashed: bool) -> Result<HashSet<String>, HistoryError> {
        let storage = |e: std::io::Error| HistoryError::Storage(e.to_string());
        let entries = match fs::read_dir(self.dir(kind, trashed)) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
            Err(e) => return Err(storage(e)),
        };
        let mut ids = HashSet::new();
        for entry in entries {
            let path = entry.map_err(storage)?.path();
            if path.extension().is_some_and(|x| x == "json")
                && let Some(id) = path.file_stem()
            {
                ids.insert(id.to_string_lossy().into_owned());
            }
        }
        Ok(ids)
    }

    /// Legt einen Eintrag in den Papierkorb.
    pub fn discard(&self, item: &ItemRef) -> Result<(), HistoryError> {
        let from = self.file(item, false)?;
        self.shift(&from, &self.file(item, true)?)?;
        self.update_rule(|rule| {
            rule.kept.remove(item);
        })
    }

    /// Holt einen Eintrag aus dem Papierkorb zurück. Die Aufräumregel fasst ihn
    /// danach nicht mehr an.
    pub fn restore(&self, item: &ItemRef) -> Result<(), HistoryError> {
        let from = self.file(item, true)?;
        let to = self.file(item, false)?;
        if !from.exists() {
            return Err(HistoryError::NotFound);
        }
        // Zuerst merken: Sonst könnte die Regel ihn gleich wieder wegräumen.
        self.update_rule(|rule| {
            rule.kept.insert(item.clone());
        })?;
        if to.exists() {
            // Etwa nach dem Einspielen einer Sicherung. Nichts überschreiben.
            return Err(HistoryError::Exists);
        }
        self.shift(&from, &to)
    }

    fn shift(&self, from: &Path, to: &Path) -> Result<(), HistoryError> {
        let io = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::NotFound => HistoryError::NotFound,
            _ => HistoryError::Storage(e.to_string()),
        };
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        fs::rename(from, to).map_err(io)
    }

    /// Entfernt Einträge endgültig aus dem Papierkorb, `None`: alle, die darin
    /// liegen. Liefert, wie viele es waren.
    pub fn purge(&self, items: Option<&[ItemRef]>) -> Result<usize, HistoryError> {
        let mut files = Vec::new();
        match items {
            Some(items) => {
                for item in items {
                    files.push(self.file(item, true)?);
                }
            }
            None => {
                for kind in Kind::ALL {
                    let dir = fs::read_dir(self.dir(kind, true));
                    files.extend(
                        dir.into_iter()
                            .flatten()
                            .flatten()
                            .map(|e| e.path())
                            .filter(|p| p.extension().is_some_and(|x| x == "json")),
                    );
                }
            }
        }
        let mut removed = 0;
        for file in files {
            match fs::remove_file(file) {
                Ok(()) => removed += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(HistoryError::Storage(e.to_string())),
            }
        }
        self.synced()?;
        Ok(removed)
    }

    /// Die Regel. Ohne lesbare Datei räumt nichts von selbst auf.
    pub fn rule(&self) -> Result<TidyRule, HistoryError> {
        crate::damaged::read(&self.rule).map_err(|e| HistoryError::Storage(e.to_string()))
    }

    pub fn set_rule(&self, after_days: Option<u32>) -> Result<(), HistoryError> {
        self.update_rule(|rule| rule.after_days = after_days.map(|d| d.max(MIN_DAYS)))
    }

    fn update_rule(&self, change: impl FnOnce(&mut TidyRule)) -> Result<(), HistoryError> {
        with_path_lock(&self.rule, || {
            let before = self.rule()?;
            let mut rule = before.clone();
            change(&mut rule);
            if rule == before {
                return Ok(());
            }
            serde_json::to_string_pretty(&rule)
                .map_err(std::io::Error::other)
                .and_then(|text| write_atomic(&self.rule, text.as_bytes()))
                .map_err(|e| HistoryError::Storage(e.to_string()))
        })
    }

    /// Was eine Frist von `after_days` Tagen jetzt treffen würde.
    pub fn due(
        &self,
        after_days: u32,
        now: i64,
        live: &[String],
    ) -> Result<(Vec<ItemRef>, Amount), HistoryError> {
        let kept = self.rule()?.kept;
        let before = now - i64::from(after_days.max(MIN_DAYS)) * 86_400;
        let mut amount = Amount::default();
        let mut due = Vec::new();
        for (kind, id, size) in self.synced()?.older_than(before)? {
            let item = ItemRef { kind, id };
            if !kept.contains(&item) && !live.contains(&item.id) {
                amount.items += 1;
                amount.bytes += size;
                due.push(item);
            }
        }
        Ok((due, amount))
    }

    /// Wendet die Regel an. Liefert, wie viele Einträge jetzt im Papierkorb sind.
    pub fn tidy(&self, now: i64, live: &[String]) -> Result<u64, HistoryError> {
        let Some(days) = self.rule()?.after_days else {
            return Ok(0);
        };
        let mut moved = 0;
        for item in self.due(days, now, live)?.0 {
            match self.shift(&self.file(&item, false)?, &self.file(&item, true)?) {
                Ok(()) => moved += 1,
                Err(HistoryError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(moved)
    }
}

fn items(rows: Vec<Row>, live: &[String]) -> Vec<Item> {
    rows.into_iter()
        .filter_map(|row| {
            let mut summary = Summary::parse(row.kind, &row.summary)?;
            let running = live.iter().any(|id| id == summary.id());
            let status = summary.status();
            if *status == SessionStatus::Running && !running {
                *status = SessionStatus::Interrupted;
            }
            Some(Item {
                kind: row.kind,
                summary,
                size: row.size,
                snippet: row.snippet,
            })
        })
        .collect()
}
