//! Durchgänge und schon Beantwortetes je Projekt. Beides liegt im
//! Git-Verzeichnis (`.git/devwerft/talks.json`), damit es nie in einen Commit
//! gerät.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Round, last_foreign};
use crate::forge::Talk;
use crate::harness::HarnessKind;
use crate::storage::{with_path_lock, write_atomic};

/// Zu so vielen Pull Requests merkt sich DEVwerft Beantwortetes.
const PULLS: usize = 200;

/// Was DEVwerft zu einem Pull Request weiß.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pull {
    pub round: Option<Round>,
    /// Gespräch zu dem Kommentar, auf den schon geantwortet wurde.
    pub answered: HashMap<String, String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Data {
    harness: Option<HarnessKind>,
    pulls: BTreeMap<u64, Pull>,
}

pub struct TalkStore {
    path: PathBuf,
}

impl TalkStore {
    /// Speicher für das Repository in `root`.
    pub fn open(root: &Path) -> Result<Self, String> {
        let repo = git2::Repository::discover(root).map_err(|e| e.message().to_string())?;
        Ok(Self::at(
            repo.commondir().join("devwerft").join("talks.json"),
        ))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// Eine unlesbare Datei ist ein Fehler: Darin kann stehen, was schon
    /// gesendet wurde.
    fn load(&self) -> Result<Data, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Data::default()),
            Err(err) => Err(err.to_string()),
        }
    }

    fn update<T>(&self, change: impl FnOnce(&mut Data) -> T) -> Result<T, String> {
        with_path_lock(&self.path, || {
            let mut data = self.load()?;
            let out = change(&mut data);
            data.pulls
                .retain(|_, p| p.round.is_some() || !p.answered.is_empty());
            while data.pulls.len() > PULLS {
                let oldest = data.pulls.iter().find(|(_, p)| p.round.is_none());
                let Some(number) = oldest.map(|(number, _)| *number) else {
                    break;
                };
                data.pulls.remove(&number);
            }
            let text = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
            write_atomic(&self.path, text.as_bytes()).map_err(|e| e.to_string())?;
            Ok(out)
        })
    }

    pub fn pull(&self, number: u64) -> Result<Pull, String> {
        Ok(self.load()?.pulls.remove(&number).unwrap_or_default())
    }

    pub fn rounds(&self) -> Result<Vec<Round>, String> {
        let pulls = self.load()?.pulls.into_values();
        Ok(pulls.filter_map(|p| p.round).collect())
    }

    /// Agent des letzten Durchgangs.
    pub fn harness(&self) -> Result<Option<HarnessKind>, String> {
        Ok(self.load()?.harness)
    }

    /// Hebt den Durchgang auf, ein früherer zum selben Pull Request geht.
    pub fn put(&self, round: &Round) -> Result<(), String> {
        self.update(|data| {
            data.harness = Some(round.harness);
            data.pulls.entry(round.number).or_default().round = Some(round.clone());
        })
    }

    pub fn drop_round(&self, number: u64) -> Result<(), String> {
        self.update(|data| {
            if let Some(pull) = data.pulls.get_mut(&number) {
                pull.round = None;
            }
        })
    }

    /// Vermerkt, dass auf das Gespräch in diesem Stand geantwortet wurde.
    pub fn answered(&self, number: u64, talk: &Talk) -> Result<(), String> {
        let last = last_foreign(talk).or(talk.comments.last());
        let last = last.map(|c| c.id.clone()).unwrap_or_default();
        self.update(|data| {
            let pull = data.pulls.entry(number).or_default();
            pull.answered.insert(talk.id.clone(), last);
        })
    }
}
