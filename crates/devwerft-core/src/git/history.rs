//! Tags und Commit-Nachrichten für Releases.

use std::path::Path;

use git2::{ObjectType, Oid};

use super::error::GitError;
use super::native::{Extra, command_error};
use super::repo::Repo;

/// Ein Tag mit dem Commit, auf den er zeigt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRef {
    pub name: String,
    pub commit: String,
}

/// Vollständige Nachricht eines Commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitMessage {
    pub id: String,
    pub message: String,
    /// Wann committet wurde, Sekunden seit 1970-01-01 UTC.
    pub time: i64,
}

impl Repo {
    /// Alle Tags, die auf einen Commit zeigen (leichte und annotierte).
    pub fn tags(&self) -> Result<Vec<TagRef>, GitError> {
        let mut tags = Vec::new();
        for name in self.inner.tag_names(None)?.iter().flatten() {
            let Ok(reference) = self.inner.find_reference(&format!("refs/tags/{name}")) else {
                continue;
            };
            if let Ok(commit) = reference.peel_to_commit() {
                tags.push(TagRef {
                    name: name.to_string(),
                    commit: commit.id().to_string(),
                });
            }
        }
        Ok(tags)
    }

    /// Commits ab HEAD bis ausschließlich `since` (oder alle), neueste zuerst.
    pub fn messages_since(&self, since: Option<&str>) -> Result<Vec<CommitMessage>, GitError> {
        match self.head_commit()? {
            Some(head) => self.messages_between(since, &head.id().to_string()),
            None => Ok(Vec::new()),
        }
    }

    /// Wie [`Self::messages_since`], ab dem Commit `until` statt HEAD.
    pub fn messages_between(
        &self,
        since: Option<&str>,
        until: &str,
    ) -> Result<Vec<CommitMessage>, GitError> {
        let mut walk = self.inner.revwalk()?;
        walk.push(Oid::from_str(until).map_err(|e| GitError::Git(e.message().to_string()))?)?;
        if let Some(since) = since {
            let oid = Oid::from_str(since).map_err(|e| GitError::Git(e.message().to_string()))?;
            walk.hide(oid)?;
        }
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)?;
        walk.map(|id| {
            let commit = self.inner.find_commit(id?)?;
            Ok(CommitMessage {
                id: commit.id().to_string(),
                message: String::from_utf8_lossy(commit.message_bytes()).into_owned(),
                time: commit.time().seconds(),
            })
        })
        .collect()
    }

    /// Geht von HEAD aus den ersten Eltern nach, solange `holds` für den Stand
    /// zutrifft, und nennt den ältesten davon. `holds` liest Dateien daraus.
    pub fn oldest_with(
        &self,
        mut holds: impl FnMut(&dyn Fn(&str) -> Option<String>) -> bool,
    ) -> Result<Option<String>, GitError> {
        let mut found = None;
        let mut next = self.head_commit()?;
        while let Some(commit) = next {
            let tree = commit.tree()?;
            let read = |path: &str| {
                let blob = tree.get_path(Path::new(path)).ok()?;
                let blob = self.inner.find_blob(blob.id()).ok()?;
                Some(String::from_utf8_lossy(blob.content()).into_owned())
            };
            if !holds(&read) {
                break;
            }
            found = Some(commit.id().to_string());
            next = commit.parent(0).ok();
        }
        Ok(found)
    }

    /// Legt einen annotierten Tag auf HEAD an. Ein vorhandener Tag wird nie überschrieben.
    pub fn create_tag(&self, name: &str, message: &str) -> Result<(), GitError> {
        let head = self
            .head_commit()?
            .ok_or_else(|| GitError::Git("Noch kein Commit".to_string()))?;
        self.create_tag_at(name, message, &head.id().to_string())
    }

    /// Wie [`Self::create_tag`], auf dem Commit `commit`.
    pub fn create_tag_at(&self, name: &str, message: &str, commit: &str) -> Result<(), GitError> {
        let target = self.inner.find_object(
            Oid::from_str(commit).map_err(|e| GitError::Git(e.message().to_string()))?,
            Some(ObjectType::Commit),
        )?;
        let target_id = target.id().to_string();
        if self
            .inner
            .find_reference(&format!("refs/tags/{name}"))
            .is_ok()
        {
            return Err(GitError::Git(format!("Den Tag {name} gibt es schon")));
        }
        if self.has_git() {
            // Über Git, damit `tag.gpgSign` gilt.
            return self
                .git_with(
                    &[
                        "-c",
                        "user.useConfigOnly=true",
                        "tag",
                        "--annotate",
                        "--cleanup=whitespace",
                        "--file=-",
                        "--end-of-options",
                        name,
                        &target_id,
                    ],
                    &Extra {
                        input: Some(message.as_bytes()),
                        ..Extra::default()
                    },
                )
                .map(drop)
                .map_err(command_error);
        }
        if self.config_flag("tag.gpgSign") {
            return Err(GitError::GitNeeded);
        }
        let signature = self
            .inner
            .signature()
            .map_err(|_| GitError::MissingIdentity)?;
        self.inner.tag(name, &target, &signature, message, false)?;
        Ok(())
    }
}
