//! Stände benennen und merken (ADR-0130). Gemerkte bleiben beim Aufräumen
//! erhalten, samt der Datenkopie, die zu ihnen gehört.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use super::model::{Journey, Savepoint};
use super::store::JourneyStore;
use super::travel::copy_for;
use super::workshop::git;
use crate::publish::Release;
use crate::vault::{Vault, VaultError};

/// Längere Namen passen in keine Zeile.
const MAX_NAME: usize = 60;
/// So weit zurück wird der Stand hinter einer Veröffentlichung gesucht.
const LOOK_BACK: &str = "--max-count=200";
const UNKNOWN: &str = "Dieser Stand ist nicht bekannt.";

/// Was der Mensch zu einem Stand festhält. Ein leerer Name nimmt ihn weg.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Mark {
    pub commit: String,
    pub name: String,
    pub starred: bool,
}

impl Journey {
    /// Übernimmt, was der Mensch inzwischen an den Ständen geändert hat, und
    /// holt Gemerktes zurück, das hier schon weggefallen war.
    pub(super) fn keep_marks(&mut self, stored: &[Savepoint]) {
        for theirs in stored {
            match self
                .savepoints
                .iter_mut()
                .find(|s| s.commit == theirs.commit)
            {
                Some(own) => {
                    own.name.clone_from(&theirs.name);
                    own.starred = theirs.starred;
                    own.copy.clone_from(&theirs.copy);
                }
                None if theirs.starred => {
                    // Vorn steht immer der jetzige Stand.
                    let older = self
                        .savepoints
                        .iter()
                        .skip(1)
                        .position(|s| s.at < theirs.at);
                    let place = older.map_or(self.savepoints.len(), |nr| nr + 1);
                    self.savepoints.insert(place, theirs.clone());
                }
                None => {}
            }
        }
    }
}

fn clean(name: &str) -> Option<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    let short: String = words
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect();
    Some(short.trim().to_string()).filter(|n| !n.is_empty())
}

/// Benennt oder merkt einen Stand. Geht auch, während gebaut wird.
pub fn remember(
    store: &JourneyStore,
    project: &Path,
    mark: &Mark,
    vault: &Vault,
) -> Result<(), String> {
    let text = |e: VaultError| e.to_string();
    let journey = store
        .get(project)
        .map_err(|e| e.to_string())?
        .ok_or("Für dieses Projekt läuft noch kein Weg.")?;
    let nr = journey
        .savepoints
        .iter()
        .position(|s| s.commit == mark.commit)
        .ok_or(UNKNOWN)?;
    let fresh = mark.starred && !journey.savepoints[nr].starred;
    let copy = if fresh {
        copy_for(&journey, nr, vault).map_err(text)?.map(|c| c.id)
    } else {
        None
    };
    store
        .update(project, |journey| {
            let state = journey
                .savepoints
                .iter_mut()
                .find(|s| s.commit == mark.commit)
                .ok_or(UNKNOWN)?;
            state.name = clean(&mark.name);
            if fresh || !mark.starred {
                state.copy = copy;
            }
            state.starred = mark.starred;
            // Unter derselben Sperre, damit zwei Klicks sich nicht überholen.
            vault.hold(&held(journey)).map_err(text)
        })
        .map_err(|e| e.to_string())?
}

fn held(journey: &Journey) -> Vec<&str> {
    journey
        .savepoints
        .iter()
        .filter_map(|s| s.copy.as_deref())
        .collect()
}

/// Welche Stände veröffentlicht wurden, je Commit mit der Zeit. Online geht der
/// Hauptstand, dort können nach dem Stand noch kleine Commits liegen, etwa für
/// den Plan. Dann zählt der nächste Stand davor.
pub fn published(journey: &Journey, releases: &[Release]) -> BTreeMap<String, i64> {
    let known = |commit: &str| journey.savepoints.iter().any(|s| s.commit == commit);
    let mut found = BTreeMap::new();
    for release in releases {
        let state = if known(&release.commit) {
            Some(release.commit.clone())
        } else {
            let args = ["rev-list", "--first-parent", LOOK_BACK, "--end-of-options"];
            git(
                &journey.project,
                &[&args[..], &[&release.commit, "--"]].concat(),
            )
            .ok()
            .and_then(|list| list.lines().find(|c| known(c)).map(str::to_string))
        };
        if let Some(state) = state {
            let at = found.entry(state).or_insert(release.at);
            *at = release.at.max(*at);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namen_sind_eine_kurze_zeile() {
        assert_eq!(
            clean("  vor dem\n Sommerfest "),
            Some("vor dem Sommerfest".into())
        );
        assert_eq!(clean(" \n\t"), None);
        assert_eq!(clean(&"ä".repeat(99)).unwrap().chars().count(), MAX_NAME);
    }
}
