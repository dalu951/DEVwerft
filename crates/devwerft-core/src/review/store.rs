//! Einstellungen und letzte Reviews je Projekt. Sie liegen im Git-Verzeichnis
//! (`.git/devwerft/reviews.json`), damit sie nie versehentlich committet werden.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Review;
use super::source::git_dir;
use crate::harness::HarnessKind;

/// Reviews pro PR, ältere Stände fallen weg.
const KEEP_PER_PR: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReviewSettings {
    /// Neue PRs und neue Commits im Hintergrund prüfen.
    pub auto: bool,
    /// Ergebnis ohne Rückfrage als Kommentar zurückschreiben.
    pub post_automatically: bool,
    pub harness: HarnessKind,
    /// Prüft unabhängig noch einmal, wenn gewünscht (ADR-0087).
    pub second: Option<HarnessKind>,
    /// Auch eigene PRs prüfen (z. B. die der eigenen Agenten).
    pub include_own: bool,
}

impl Default for ReviewSettings {
    fn default() -> Self {
        Self {
            auto: false,
            post_automatically: false,
            harness: HarnessKind::Claude,
            second: None,
            include_own: true,
        }
    }
}

impl ReviewSettings {
    /// Wer prüft: einer oder zwei verschiedene Agenten.
    pub fn reviewers(&self) -> Vec<HarnessKind> {
        let second = self.second.filter(|h| *h != self.harness);
        [Some(self.harness), second].into_iter().flatten().collect()
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Data {
    #[serde(default)]
    settings: ReviewSettings,
    #[serde(default)]
    reviews: Vec<Review>,
}

pub struct ReviewStore {
    path: PathBuf,
}

impl ReviewStore {
    /// Speicher für das Repository in `root`.
    pub fn open(root: &Path) -> Result<Self, String> {
        let dir = git_dir(root).ok_or_else(|| "Der Ordner ist kein Git-Repository.".to_string())?;
        Ok(Self::at(dir.join("devwerft").join("reviews.json")))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    fn load(&self) -> Data {
        self.read().unwrap_or_default()
    }

    /// Vor dem Ändern: Was sich nicht lesen lässt, wird nicht überschrieben.
    fn read(&self) -> Result<Data, String> {
        crate::damaged::read(&self.path).map_err(|e| e.to_string())
    }

    fn save(&self, data: &Data) -> Result<(), String> {
        let text = serde_json::to_string_pretty(data).map_err(|e| e.to_string())?;
        crate::storage::write_atomic(&self.path, text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn settings(&self) -> ReviewSettings {
        self.load().settings
    }

    pub fn set_settings(&self, settings: ReviewSettings) -> Result<(), String> {
        crate::storage::with_path_lock(&self.path, || {
            let mut data = self.read()?;
            data.settings = settings;
            self.save(&data)
        })
    }

    /// Alle gespeicherten Reviews, neuestes zuerst.
    pub fn reviews(&self) -> Vec<Review> {
        let mut list = self.load().reviews;
        list.sort_by_key(|r| std::cmp::Reverse(r.reviewed_at));
        list
    }

    /// Neuestes Review eines PRs.
    pub fn latest(&self, number: u64) -> Option<Review> {
        self.reviews().into_iter().find(|r| r.number == number)
    }

    /// Speichert ein Review; ein früheres zum selben Commit wird ersetzt.
    pub fn record(&self, review: &Review) -> Result<(), String> {
        let mut data = self.read()?;
        data.reviews
            .retain(|r| !(r.number == review.number && r.head_sha == review.head_sha));
        data.reviews.push(review.clone());
        data.reviews
            .sort_by_key(|r| std::cmp::Reverse(r.reviewed_at));
        let mut seen = std::collections::HashMap::<u64, usize>::new();
        data.reviews.retain(|r| {
            let count = seen.entry(r.number).or_default();
            *count += 1;
            *count <= KEEP_PER_PR
        });
        self.save(&data)
    }

    /// Vermerkt, dass der Kommentar zu diesem Stand beim Dienst ist.
    pub fn mark_posted(&self, number: u64, head_sha: &str) -> Result<(), String> {
        let mut data = self.read()?;
        for r in &mut data.reviews {
            if r.number == number && r.head_sha == head_sha {
                r.posted = true;
            }
        }
        self.save(&data)
    }
}
