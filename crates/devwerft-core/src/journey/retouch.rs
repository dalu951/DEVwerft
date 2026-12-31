//! Kleine Änderungen, die der Mensch in der Vorschau selbst macht (ADR-0071):
//! ein Text oder ein Wert des Designs. Ohne Agent, je ein gesicherter Stand.

use super::model::{Journey, LogKind};
use super::workshop::{commit_all, git, settle_repo};
use crate::design::{self, DesignChoice};
use crate::diagnostics;
use crate::git::Repo;
use crate::preview::{self, Clues};
use crate::trial::{self, KEPT};

#[derive(Debug, Clone, PartialEq)]
pub enum Retouch {
    Text { clues: Clues, new: String },
    Design { choice: Box<DesignChoice> },
}

/// Nimmt die Änderung vor und hält sie im Weg fest. `label` benennt den Stand.
pub fn retouch(
    journey: &mut Journey,
    change: &Retouch,
    label: &str,
    now: i64,
) -> Result<(), String> {
    let root = journey.project.clone();
    let repo = Repo::open(&root).map_err(|e| e.to_string())?;
    // Eigene offene Änderungen bekommen vorher ihren eigenen Stand.
    if settle_repo(&repo, &root, &journey.base).map_err(|t| t.to_string())? {
        journey.note(now, LogKind::OwnChangesSaved, "");
    }
    let commit = match change {
        Retouch::Text { clues, new } => {
            let mut files = preview::replace(&root, clues, new).map_err(|e| e.to_string())?;
            let old = clues.text.as_deref().unwrap_or_default();
            match trial::follow(&root, old, new, &journey.language) {
                Ok(true) => files.push(KEPT.into()),
                Ok(false) => {}
                Err(err) => diagnostics::fault("Klickwege nicht nachgezogen", err),
            }
            let commit = commit_all(&repo, "fix: Text in der Vorschau geändert");
            if commit.is_err() {
                // Ein Hook des Projekts lehnt ab: Nichts Halbes liegen lassen.
                let mut args = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
                args.extend(files.iter().map(String::as_str));
                let _ = git(&root, &args);
            }
            let commit = commit.map_err(|t| t.to_string())?;
            follow(journey, old, new);
            commit
        }
        Retouch::Design { choice } => {
            design::save(&root, choice)
                .map_err(|e| e.to_string())?
                .commit
        }
    };
    if let Some(commit) = commit {
        journey.savepoint(now, &commit, label);
        journey.note(now, LogKind::Edited, label);
    }
    Ok(())
}

/// Gespeicherte Klickwege benennen Elemente nach ihrem Text.
fn follow(journey: &mut Journey, old: &str, new: &str) {
    let shown = journey.trial.iter_mut().flat_map(|t| &mut t.features);
    for route in shown.filter_map(|s| s.route.as_mut()) {
        route.follow(old, new);
    }
}
