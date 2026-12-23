//! Tags und Commit-Nachrichten für Releases.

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
}

impl Repo {
    /// Alle Tags, die auf einen Commit zeigen (leichte und annotierte).
    pub fn tags(&self) -> Result<Vec<TagRef>, GitError> {
        let mut tags = Vec::new();
        for name in self.inner.tag_names(None)?.iter().flatten().flatten() {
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
        if self.head_commit()?.is_none() {
            return Ok(Vec::new());
        }
        let mut walk = self.inner.revwalk()?;
        walk.push_head()?;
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
            })
        })
        .collect()
    }

    /// Legt einen annotierten Tag auf HEAD an. Ein vorhandener Tag wird nie überschrieben.
    pub fn create_tag(&self, name: &str, message: &str) -> Result<(), GitError> {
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
        let head = self
            .head_commit()?
            .ok_or_else(|| GitError::Git("Noch kein Commit".to_string()))?;
        let signature = self
            .inner
            .signature()
            .map_err(|_| GitError::MissingIdentity)?;
        let target = self
            .inner
            .find_object(head.id(), Some(ObjectType::Commit))?;
        self.inner.tag(name, &target, &signature, message, false)?;
        Ok(())
    }
}
