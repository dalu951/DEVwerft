//! Frühere Fassungen einer Datei, z. B. für das Design je Projekt (ADR-0041).

use std::path::Path;

use git2::Sort;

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
