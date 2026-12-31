//! Merkt sich Aufräumversuche: Höchstens einer im Monat, und was einmal nicht
//! klappte, ruht länger.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Kind, Place, Sum, Target};
use crate::harness::HarnessKind;
use crate::storage::{with_path_lock, write_atomic};

const DAY: i64 = 24 * 60 * 60;
/// So viel Zeit liegt mindestens zwischen zwei Versuchen.
pub const REST: i64 = 30 * DAY;
/// So lange ruht ein Fund, bei dem es nicht geklappt hat.
const SHELVED: i64 = 180 * DAY;
/// So viele Versuche bleiben je Projekt stehen.
const HISTORY: usize = 12;

#[derive(Debug, thiserror::Error)]
pub enum HealthError {
    #[error("Die Liste der Aufräumversuche ist nicht lesbar: {0}")]
    Unreadable(String),
    #[error("Die Liste der Aufräumversuche ließ sich nicht speichern: {0}")]
    Unwritable(String),
    #[error("In diesem Projekt wird gerade schon aufgeräumt.")]
    Busy,
    #[error("In diesem Projekt wurde in den letzten 30 Tagen schon aufgeräumt.")]
    TooSoon,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Ending {
    /// Der Vorschlag liegt beim Git-Dienst.
    Proposed {
        url: String,
    },
    /// Der Vorschlag liegt als Arbeitskopie auf diesem Rechner.
    Ready,
    /// Verworfen, weil der Code nicht einfacher wurde oder etwas nicht mehr lief.
    Dropped {
        reason: String,
    },
    /// Es kam gar nicht so weit.
    Stopped {
        reason: String,
        detail: String,
    },
    Cancelled,
}

/// Ein Versuch, laufend oder beendet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tidy {
    pub id: u64,
    pub harness: HarnessKind,
    /// Von selbst gestartet, nicht auf Klick.
    pub alone: bool,
    /// Der Agent kam nicht zum Arbeiten, oder der Mensch hielt an: Der Versuch
    /// für diesen Monat bleibt.
    #[serde(default)]
    pub free: bool,
    pub kind: Kind,
    pub places: Vec<Place>,
    /// Kennungen der Funde, siehe [`super::Find::key`].
    keys: Vec<String>,
    pub started: i64,
    #[serde(default)]
    pub finished: Option<i64>,
    #[serde(default)]
    pub before: Sum,
    #[serde(default)]
    pub after: Option<Sum>,
    /// Name der Arbeitskopie, solange es sie gibt.
    #[serde(default)]
    pub copy: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub ending: Option<Ending>,
}

impl Tidy {
    pub fn running(&self) -> bool {
        self.ending.is_none()
    }

    /// Kurz, was aufgeräumt wird, wie im Commit.
    pub fn title(&self) -> &'static str {
        super::tidy::title(self.kind)
    }

    /// Worum es geht, ohne Worte einer Sprache.
    pub fn subject(&self) -> String {
        let mut paths: Vec<&str> = self.places.iter().map(|p| p.path.as_str()).collect();
        paths.dedup();
        paths.join(", ")
    }

    fn failed(&self) -> bool {
        matches!(
            self.ending,
            Some(Ending::Dropped { .. } | Ending::Stopped { .. })
        )
    }
}

/// Was zu einem Projekt gemerkt ist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    /// Neuester zuerst.
    pub tidies: Vec<Tidy>,
    /// Vorher sieht niemand nach, ob es etwas aufzuräumen gibt.
    pub rest_until: i64,
}

impl Page {
    /// Ab wann ein Mensch wieder aufräumen lassen kann. Vergangenes heißt: jetzt.
    pub fn open_from(&self) -> i64 {
        let spent = self.tidies.iter().find(|t| !t.free);
        spent.map_or(0, |t| t.started + REST)
    }

    /// Ab wann der Autopilot wieder nachsieht.
    pub fn next(&self) -> i64 {
        self.open_from().max(self.rest_until)
    }

    /// Funde, die ruhen.
    pub fn shelved(&self, now: i64) -> Vec<String> {
        self.tidies
            .iter()
            .filter(|t| t.failed() && !t.free && now - t.started < SHELVED)
            .flat_map(|t| t.keys.iter().cloned())
            .collect()
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    last: u64,
    projects: BTreeMap<PathBuf, Page>,
}

pub struct HealthStore {
    path: PathBuf,
}

impl HealthStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn load(&self) -> Result<Book, HealthError> {
        crate::damaged::read(&self.path).map_err(|e| HealthError::Unreadable(e.to_string()))
    }

    fn change<T>(
        &self,
        work: impl FnOnce(&mut Book) -> Result<T, HealthError>,
    ) -> Result<T, HealthError> {
        with_path_lock(&self.path, || {
            let mut book = self.load()?;
            let out = work(&mut book)?;
            let text = serde_json::to_string_pretty(&book)
                .map_err(|e| HealthError::Unwritable(e.to_string()))?;
            write_atomic(&self.path, text.as_bytes())
                .map_err(|e| HealthError::Unwritable(e.to_string()))?;
            Ok(out)
        })
    }

    pub fn page(&self, project: &Path) -> Result<Page, HealthError> {
        Ok(self.load()?.projects.remove(project).unwrap_or_default())
    }

    /// Hält den Versuch fest, bevor der Agent startet. So kostet auch ein
    /// Absturz höchstens einen Versuch im Monat.
    pub fn begin(
        &self,
        project: &Path,
        target: &Target,
        harness: HarnessKind,
        alone: bool,
        now: i64,
    ) -> Result<Tidy, HealthError> {
        self.change(|book| {
            let page = book.projects.entry(project.to_path_buf()).or_default();
            if page.tidies.iter().any(Tidy::running) {
                return Err(HealthError::Busy);
            }
            let from = if alone { page.next() } else { page.open_from() };
            if from > now {
                return Err(HealthError::TooSoon);
            }
            book.last += 1;
            let tidy = Tidy {
                id: book.last,
                harness,
                alone,
                free: false,
                kind: target.kind,
                places: target.places(),
                keys: target.finds.iter().map(super::Find::key).collect(),
                started: now,
                finished: None,
                before: target.before,
                after: None,
                copy: None,
                branch: None,
                ending: None,
            };
            page.tidies.insert(0, tidy.clone());
            page.tidies.truncate(HISTORY);
            Ok(tidy)
        })
    }

    pub fn update(
        &self,
        project: &Path,
        id: u64,
        edit: impl FnOnce(&mut Tidy),
    ) -> Result<(), HealthError> {
        self.change(|book| {
            let page = book.projects.entry(project.to_path_buf()).or_default();
            if let Some(tidy) = page.tidies.iter_mut().find(|t| t.id == id) {
                edit(tidy);
            }
            Ok(())
        })
    }

    /// Vor `until` sieht der Autopilot nicht mehr nach.
    pub fn rest(&self, project: &Path, until: i64) -> Result<(), HealthError> {
        self.change(|book| {
            book.projects
                .entry(project.to_path_buf())
                .or_default()
                .rest_until = until;
            Ok(())
        })
    }

    /// Beim Start der App läuft noch nichts. Liefert, was sie unterbrach.
    pub fn interrupted(&self, now: i64) -> Result<Vec<(PathBuf, Tidy)>, HealthError> {
        let running = |page: &Page| page.tidies.iter().any(Tidy::running);
        if !self.load()?.projects.values().any(running) {
            return Ok(Vec::new());
        }
        self.change(|book| {
            let mut broken = Vec::new();
            for (project, page) in &mut book.projects {
                for tidy in page.tidies.iter_mut().filter(|t| t.running()) {
                    tidy.finished = Some(now);
                    tidy.ending = Some(Ending::Stopped {
                        reason: "DEVwerft wurde währenddessen beendet.".into(),
                        detail: String::new(),
                    });
                    broken.push((project.clone(), tidy.clone()));
                    tidy.copy = None;
                }
            }
            Ok(broken)
        })
    }
}
