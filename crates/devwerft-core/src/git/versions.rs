//! Frühere Fassungen einer Datei und Commits, die nur ausgewählte Dateien
//! enthalten. Beides braucht das Design je Projekt (ADR-0041).

use std::path::Path;

use git2::{Index, RepositoryState, Signature, Sort};

use super::error::GitError;
use super::repo::{Repo, check_relative};

/// So viele Commits werden höchstens nach früheren Fassungen durchsucht.
const MAX_WALK: usize = 2_000;

/// Der Inhalt einer Datei nach einem Commit, der sie geändert hat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    pub commit: String,
    /// Unix-Zeit in Sekunden.
    pub time: i64,
    pub content: String,
}

impl Repo {
    /// Committet nur `paths`. Alles andere, auch schon Bereitgestelltes, bleibt
    /// unangetastet. `None`, wenn es nichts zu tun gibt oder gerade kein
    /// normaler Commit möglich ist (Merge läuft, kein Branch, noch kein Commit).
    pub fn commit_only(&self, paths: &[&str], message: &str) -> Result<Option<String>, GitError> {
        if self.inner.state() != RepositoryState::Clean
            || self.inner.head_detached().unwrap_or(false)
        {
            return Ok(None);
        }
        let Some(parent) = self.head_commit()? else {
            return Ok(None);
        };
        let root = self.workdir()?.to_path_buf();
        let mut real = self.inner.index()?;
        let mut only = Index::new()?;
        only.read_tree(&parent.tree()?)?;
        for path in paths {
            check_relative(path)?;
            let relative = Path::new(path);
            if !root.join(relative).is_file() || self.inner.is_path_ignored(relative)? {
                continue;
            }
            real.add_path(relative)?;
            if let Some(entry) = real.get_path(relative, 0) {
                only.add(&entry)?;
            }
        }
        let tree_id = only.write_tree_to(&self.inner)?;
        if tree_id == parent.tree_id() {
            return Ok(None);
        }
        // Wie beim ersten Commit eines Projekts: ohne Git-Identität zeichnet
        // Devwerft selbst, damit Einsteiger nichts einrichten müssen.
        let signature = self
            .inner
            .signature()
            .or_else(|_| Signature::now("DEVwerft", "devwerft@localhost"))?;
        let tree = self.inner.find_tree(tree_id)?;
        let id = self.inner.commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &[&parent],
        )?;
        real.write()?;
        Ok(Some(id.to_string()))
    }

    /// Fassungen von `path`, neueste zuerst, höchstens `limit`.
    pub fn file_versions(&self, path: &str, limit: usize) -> Result<Vec<FileVersion>, GitError> {
        check_relative(path)?;
        let relative = Path::new(path);
        if self.head_commit()?.is_none() {
            return Ok(Vec::new());
        }
        let mut walk = self.inner.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
        walk.push_head()?;
        let mut versions = Vec::new();
        for oid in walk.take(MAX_WALK) {
            if versions.len() >= limit {
                break;
            }
            let commit = self.inner.find_commit(oid?)?;
            let Ok(entry) = commit.tree()?.get_path(relative) else {
                continue;
            };
            let unchanged = commit.parents().any(|parent| {
                parent
                    .tree()
                    .and_then(|tree| tree.get_path(relative))
                    .is_ok_and(|before| before.id() == entry.id())
            });
            if unchanged {
                continue;
            }
            if let Ok(blob) = self.inner.find_blob(entry.id()) {
                versions.push(FileVersion {
                    commit: commit.id().to_string(),
                    time: commit.time().seconds(),
                    content: String::from_utf8_lossy(blob.content()).into_owned(),
                });
            }
        }
        Ok(versions)
    }
}
