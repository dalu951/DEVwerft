//! Durchsucht alte Commits nach Zugangsdaten. Jede Fassung einer Datei wird nur
//! einmal gelesen, gesehen wird der Commit, mit dem sie dazukam.

use std::collections::{BTreeSet, HashSet};

use git2::{Commit, DiffOptions, Oid, Repository, Sort};

use super::{Origin, mark_id};
use crate::care::SecretFinding;
use crate::care::security::{MAX_FILE_SIZE, scan_marked};
use crate::git::WORKTREE_BRANCH_PREFIX;

/// Was in alten Commits steht, jede Fundstelle in der Reihenfolge der Commits.
#[derive(Debug, Default)]
pub(crate) struct Traced {
    pub found: Vec<(SecretFinding, Origin)>,
    seen_marks: HashSet<String>,
    /// Vom Menschen mit `devwerft:ignore` an einer konkreten Stelle markiert.
    pub marked: BTreeSet<String>,
}

/// Alle Stände, die es im Projekt gibt, auch die zuletzt vom Dienst geholten.
/// Arbeitskopien paralleler Agenten sind Zwischenstände.
pub(super) fn tips(repo: &Repository) -> Result<Vec<Oid>, git2::Error> {
    let internal = format!("refs/heads/{WORKTREE_BRANCH_PREFIX}");
    let mut tips = BTreeSet::new();
    for reference in repo.references()? {
        let reference = reference?;
        let name = String::from_utf8_lossy(reference.name_bytes()).into_owned();
        let known = ["refs/heads/", "refs/tags/", "refs/remotes/"];
        if known.iter().any(|k| name.starts_with(k)) && !name.starts_with(&internal) {
            // Ein Tag darf auch auf etwas anderes als einen Commit zeigen.
            tips.extend(reference.peel_to_commit().ok().map(|c| c.id()));
        }
    }
    // Ein Projekt ohne Commit hat noch keinen Kopf.
    let head = repo.head().and_then(|h| h.peel_to_commit());
    tips.extend(head.ok().map(|c| c.id()));
    Ok(tips.into_iter().collect())
}

/// Durchsucht alles, was von `tips` aus erreichbar ist, ohne das, was es schon
/// von `known` aus war.
pub(crate) fn trace(repo: &Repository, tips: &[Oid], known: &[Oid]) -> Result<Traced, git2::Error> {
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::REVERSE)?;
    for tip in tips {
        walk.push(*tip)?;
    }
    for old in known.iter().filter(|id| repo.find_commit(**id).is_ok()) {
        walk.hide(*old)?;
    }
    let mut out = Traced::default();
    let mut seen = HashSet::new();
    for id in walk {
        read(repo, &repo.find_commit(id?)?, &mut seen, &mut out)?;
    }
    Ok(out)
}

fn read(
    repo: &Repository,
    commit: &Commit,
    seen: &mut HashSet<(Oid, Vec<u8>)>,
    out: &mut Traced,
) -> Result<(), git2::Error> {
    // In einem flachen Klon fehlt der Vorgänger. Dann zählt der ganze Stand.
    let before = commit.parent(0).and_then(|p| p.tree()).ok();
    let mut options = DiffOptions::new();
    options.include_typechange(true).skip_binary_check(true);
    let diff =
        repo.diff_tree_to_tree(before.as_ref(), Some(&commit.tree()?), Some(&mut options))?;
    for delta in diff.deltas() {
        let file = delta.new_file();
        let path_bytes = file.path_bytes().unwrap_or_default().to_vec();
        if file.id().is_zero() || !seen.insert((file.id(), path_bytes)) {
            continue;
        }
        // Submodule haben hier keinen Inhalt.
        let Ok(blob) = repo.find_blob(file.id()) else {
            continue;
        };
        if blob.size() as u64 > MAX_FILE_SIZE {
            continue;
        }
        let Ok(text) = std::str::from_utf8(blob.content()) else {
            continue;
        };
        let path = String::from_utf8_lossy(file.path_bytes().unwrap_or_default());
        for (finding, marked) in scan_marked(&path, text) {
            let key = mark_id(&finding);
            if marked {
                out.marked.insert(key);
                continue;
            }
            if out.seen_marks.insert(key) {
                let origin = Origin {
                    commit: commit.id().to_string().chars().take(8).collect(),
                    at: commit.time().seconds(),
                    file: finding.file.clone(),
                    line: finding.line,
                };
                out.found.push((finding, origin));
            }
        }
    }
    Ok(())
}
