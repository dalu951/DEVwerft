//! Womit das Formular der Fehlersuche vorbelegt wird.

use std::path::Path;

use serde::Serialize;

use crate::flow::{CheckKind, detect_checks};
use crate::git::{ChangeKind, FileChange, GitError, Repo};

const MAX_CHANGED: usize = 12;
const MAX_TAGS: usize = 30;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Options {
    /// Befehle, die zum Projekt passen, Tests zuerst.
    pub checks: Vec<String>,
    /// Ungesicherte Dateien im Projekt, etwa ein neuer Test.
    pub changed: Vec<String>,
    /// Tags, neueste zuerst, als mögliche gute Stände.
    pub tags: Vec<String>,
}

/// Dateien des Projekts, die noch in keinem Commit stehen.
pub(super) fn new_files(repo: &Repo, project: &Path) -> Result<Vec<String>, GitError> {
    let new = [Some(ChangeKind::Untracked), Some(ChangeKind::Added)];
    changed_files(repo, project, |c| {
        c.unstaged != Some(ChangeKind::Deleted)
            && (new.contains(&c.unstaged) || new.contains(&c.staged))
    })
}

fn changed_files(
    repo: &Repo,
    project: &Path,
    wanted: impl Fn(&FileChange) -> bool,
) -> Result<Vec<String>, GitError> {
    let inside = repo.path_from(project, "x")?;
    let prefix = inside.strip_suffix('x').unwrap_or_default();
    Ok(repo
        .status()?
        .into_iter()
        .filter(wanted)
        .filter_map(|c| c.path.strip_prefix(prefix).map(String::from))
        .collect())
}

pub fn options(repo: &Repo, project: &Path) -> Result<Options, GitError> {
    let mut found: Vec<_> = detect_checks(project)
        .into_iter()
        // Befehle für Unterordner müsste der Mensch selbst angeben.
        .filter(|check| check.dir == project.join(""))
        .collect();
    found.sort_by_key(|check| check.kind != CheckKind::Test);
    let mut changed = changed_files(repo, project, |c| {
        c.unstaged.or(c.staged) != Some(ChangeKind::Deleted)
    })?;
    changed.truncate(MAX_CHANGED);
    let mut tags: Vec<(i64, String)> = repo
        .tags()?
        .into_iter()
        .filter_map(|tag| Some((repo.commit_info(&tag.commit).ok()?.time, tag.name)))
        .collect();
    tags.sort_by(|a, b| b.cmp(a));
    tags.truncate(MAX_TAGS);
    Ok(Options {
        checks: found
            .into_iter()
            .map(|check| format!("{} {}", check.program, check.args.join(" ")))
            .collect(),
        changed,
        tags: tags.into_iter().map(|(_, name)| name).collect(),
    })
}
