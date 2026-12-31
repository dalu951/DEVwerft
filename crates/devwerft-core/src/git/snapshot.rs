//! Gesicherte Stände lesen, ohne sie auszuchecken (ADR-0161).

use git2::{ObjectType, Oid, TreeWalkMode, TreeWalkResult};

use super::error::GitError;
use super::repo::Repo;

/// Größere Dateien schreibt niemand von Hand.
const MAX_BYTES: usize = 1024 * 1024;

impl Repo {
    /// Alle Textdateien im Commit `commit`, die `wanted` sind: Pfad mit `/` und
    /// Inhalt. Verweise und große Dateien fehlen.
    pub fn texts_at(
        &self,
        commit: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<Vec<(String, String)>, GitError> {
        const LINK: i32 = 0o120000;
        let tree = self.inner.find_commit(Oid::from_str(commit)?)?.tree()?;
        let mut texts = Vec::new();
        tree.walk(TreeWalkMode::PreOrder, |dir, entry| {
            let Ok(name) = entry.name() else {
                return TreeWalkResult::Skip;
            };
            let path = format!("{dir}{name}");
            if entry.kind() != Some(ObjectType::Blob) || entry.filemode() == LINK || !wanted(&path)
            {
                return TreeWalkResult::Ok;
            }
            if let Ok(blob) = self.inner.find_blob(entry.id())
                && blob.size() <= MAX_BYTES
                && let Ok(text) = std::str::from_utf8(blob.content())
            {
                texts.push((path, text.to_string()));
            }
            TreeWalkResult::Ok
        })?;
        Ok(texts)
    }

    /// Zu jedem Zeitpunkt in `times` (jüngster zuerst) der letzte Commit davor,
    /// ab `from` den ersten Eltern nach. Gab es noch keinen, endet die Liste.
    pub fn commits_at(&self, from: &str, times: &[i64]) -> Result<Vec<(String, i64)>, GitError> {
        let mut found = Vec::new();
        let mut next = Some(self.inner.find_commit(Oid::from_str(from)?)?);
        for time in times {
            while let Some(commit) = next.take_if(|c| c.time().seconds() > *time) {
                next = commit.parent(0).ok();
            }
            let Some(commit) = &next else { break };
            found.push((commit.id().to_string(), commit.time().seconds()));
        }
        Ok(found)
    }
}
