//! Die angefangene Aufgabe eines Produkts (ADR-0079). Der Weg zum Produkt räumt
//! nach jeder Unterbrechung auf den Hauptstand auf. Der Entwurf weiß, was auf
//! dem Arbeitsbranch schon geprüft ist, damit es dort weitergeht.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::trouble::Trouble;
use super::workshop::{failed, git};
use crate::diagnostics;
use crate::flow::{Journal, Progress};
use crate::git::Repo;
use crate::harness::HarnessKind;
use crate::storage::write_atomic;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Draft {
    /// Kennung der Aufgabe im Plan.
    pub task: String,
    /// Wer daran gearbeitet hat. Fehlt bei Entwürfen aus der Zeit vor ADR-0120.
    #[serde(default)]
    pub by: Option<HarnessKind>,
    pub progress: Progress,
}

/// Ablage für den einen Entwurf eines Projekts. Sie liegt außerhalb der
/// Reichweite des Agenten: Sonst könnte er sich Schritte als geprüft eintragen.
pub(super) struct DraftFile<'a>(pub &'a Path);

impl DraftFile<'_> {
    /// Ein unlesbarer Entwurf heißt nur, dass die Aufgabe neu beginnt.
    pub fn load(&self) -> Option<Draft> {
        let text = std::fs::read_to_string(self.0).ok()?;
        serde_json::from_str(&text)
            .map_err(|err| diagnostics::fault("Angefangene Aufgabe nicht lesbar", err))
            .ok()
    }

    fn save(&self, draft: &Draft) {
        let saved = serde_json::to_vec(draft)
            .map_err(std::io::Error::from)
            .and_then(|text| write_atomic(self.0, &text));
        if let Err(err) = saved {
            diagnostics::fault("Angefangene Aufgabe nicht gespeichert", err);
        }
    }

    pub fn clear(&self) {
        if let Err(err) = std::fs::remove_file(self.0)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            diagnostics::fault("Angefangene Aufgabe nicht gelöscht", err);
        }
    }
}

/// Schreibt den Zwischenstand einer Aufgabe mit.
pub(super) struct Notebook<'a> {
    pub file: DraftFile<'a>,
    pub task: String,
    pub by: HarnessKind,
}

impl Journal for Notebook<'_> {
    fn keep(&mut self, progress: &Progress) {
        self.file.save(&Draft {
            task: self.task.clone(),
            by: Some(self.by),
            progress: progress.clone(),
        });
    }
}

/// Holt den Arbeitsbranch zurück und löst auf, was das Aufräumen dort gesichert
/// hat. `false`, wenn der Entwurf nicht mehr zum Hauptstand passt; dann ist
/// nichts verändert.
pub(super) fn reopen(
    repo: &Repo,
    root: &Path,
    base: &str,
    progress: &Progress,
) -> Result<bool, Trouble> {
    let Some(start) = &progress.start else {
        return Ok(false);
    };
    let reference = format!("refs/heads/{}", progress.branch);
    let known = |args: &[&str]| git(root, args).is_ok();
    // Kamen inzwischen eigene Änderungen oder ein Wunsch dazu, ist auch der
    // Plan der Aufgabe überholt.
    if git(root, &["rev-parse", base])? != *start
        || !known(&["merge-base", "--is-ancestor", start, &reference])
    {
        return Ok(false);
    }
    let kept = progress.commit.as_ref().unwrap_or(start);
    if !known(&["merge-base", "--is-ancestor", kept, &reference]) {
        return Ok(false);
    }
    repo.switch_branch(&progress.branch).map_err(failed)?;
    // Ist die Aufgabe schon ausgetragen, gehört alles auf dem Branch dazu.
    if !progress.closed {
        git(root, &["reset", "--quiet", "--mixed", kept])?;
    }
    Ok(true)
}

/// Der Ort des Entwurfs in `dir`, je Projekt eine Datei.
pub fn draft_file(dir: &Path, project: &Path) -> PathBuf {
    dir.join(format!(
        "{}.json",
        crate::attachments::set_for_project(project)
    ))
}
