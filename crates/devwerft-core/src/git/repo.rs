use std::path::{Component, Path};

use git2::{
    BranchType, DiffFormat, DiffOptions, ErrorCode, Repository, Status, StatusOptions,
    build::CheckoutBuilder,
};

use super::error::GitError;
use super::types::{BranchInfo, ChangeKind, CommitInfo, FileChange, RepoInfo};

pub struct Repo {
    pub(super) inner: Repository,
}

impl std::fmt::Debug for Repo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Repo")
            .field("path", &self.inner.path())
            .finish()
    }
}

impl Repo {
    /// Öffnet das Repository, in dem `path` liegt (sucht auch in Elternordnern).
    pub fn open(path: &Path) -> Result<Self, GitError> {
        Repository::discover(path)
            .map(|inner| Self { inner })
            .map_err(|_| GitError::NotARepository(path.display().to_string()))
    }

    pub fn init(path: &Path) -> Result<Self, GitError> {
        Ok(Self {
            inner: Repository::init(path)?,
        })
    }

    /// Setzt Autor und E-Mail nur für dieses Repository.
    pub fn set_identity(&self, name: &str, email: &str) -> Result<(), GitError> {
        let mut config = self.inner.config()?;
        config.set_str("user.name", name)?;
        config.set_str("user.email", email)?;
        Ok(())
    }

    pub fn info(&self) -> Result<RepoInfo, GitError> {
        let root = self.workdir()?.to_path_buf();
        let detached = self.inner.head_detached().unwrap_or(false);
        let head_branch = if detached {
            None
        } else {
            self.head_branch_name()
        };
        Ok(RepoInfo {
            root,
            head_branch,
            detached,
        })
    }

    pub fn status(&self) -> Result<Vec<FileChange>, GitError> {
        let mut options = StatusOptions::new();
        options.include_untracked(true).recurse_untracked_dirs(true);
        let statuses = self.inner.statuses(Some(&mut options))?;
        Ok(statuses
            .iter()
            .filter_map(|entry| {
                let status = entry.status();
                let path = entry.path().ok()?.to_string();
                let staged = index_change(status);
                let unstaged = worktree_change(status);
                (staged.is_some() || unstaged.is_some()).then_some(FileChange {
                    path,
                    staged,
                    unstaged,
                })
            })
            .collect())
    }

    /// Unified Diff einer Datei: `staged` vergleicht HEAD mit dem Index,
    /// sonst den Index mit dem Arbeitsverzeichnis.
    pub fn diff(&self, path: &str, staged: bool) -> Result<String, GitError> {
        check_relative(path)?;
        let mut options = DiffOptions::new();
        options.pathspec(path).disable_pathspec_match(true);
        let diff = if staged {
            let head_tree = self.head_tree()?;
            self.inner
                .diff_tree_to_index(head_tree.as_ref(), None, Some(&mut options))?
        } else {
            options.include_untracked(true).show_untracked_content(true);
            self.inner.diff_index_to_workdir(None, Some(&mut options))?
        };
        let mut text = String::new();
        diff.print(DiffFormat::Patch, |_, _, line| {
            if matches!(line.origin(), '+' | '-' | ' ') {
                text.push(line.origin());
            }
            text.push_str(&String::from_utf8_lossy(line.content()));
            true
        })?;
        Ok(text)
    }

    /// Stellt Dateien bereit. Gelöschte Dateien werden aus dem Index entfernt.
    pub fn stage(&self, paths: &[&str]) -> Result<(), GitError> {
        let root = self.workdir()?.to_path_buf();
        let mut index = self.inner.index()?;
        for path in paths {
            check_relative(path)?;
            if root.join(path).exists() {
                index.add_path(Path::new(path))?;
            } else {
                index.remove_path(Path::new(path))?;
            }
        }
        index.write()?;
        Ok(())
    }

    pub fn unstage(&self, paths: &[&str]) -> Result<(), GitError> {
        for path in paths {
            check_relative(path)?;
        }
        match self.head_commit()? {
            Some(commit) => self.inner.reset_default(Some(commit.as_object()), paths)?,
            None => {
                let mut index = self.inner.index()?;
                for path in paths {
                    index.remove_path(Path::new(path))?;
                }
                index.write()?;
            }
        }
        Ok(())
    }

    /// Erstellt einen Commit aus dem Index und gibt die Commit-ID zurück.
    pub fn commit(&self, message: &str) -> Result<String, GitError> {
        if message.trim().is_empty() {
            return Err(GitError::EmptyMessage);
        }
        let mut index = self.inner.index()?;
        let tree_id = index.write_tree()?;
        let parent = self.head_commit()?;
        let unchanged = match &parent {
            Some(commit) => commit.tree_id() == tree_id,
            None => index.is_empty(),
        };
        if unchanged {
            return Err(GitError::NothingToCommit);
        }
        let signature = self
            .inner
            .signature()
            .map_err(|_| GitError::MissingIdentity)?;
        let tree = self.inner.find_tree(tree_id)?;
        let parents: Vec<_> = parent.iter().collect();
        let id = self.inner.commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parents,
        )?;
        Ok(id.to_string())
    }

    /// Die letzten `limit` Commits ab HEAD, neueste zuerst.
    pub fn log(&self, limit: usize) -> Result<Vec<CommitInfo>, GitError> {
        if self.head_commit()?.is_none() {
            return Ok(Vec::new());
        }
        let mut walk = self.inner.revwalk()?;
        walk.push_head()?;
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)?;
        walk.take(limit)
            .map(|id| {
                let commit = self.inner.find_commit(id?)?;
                Ok(CommitInfo {
                    id: commit.id().to_string(),
                    summary: commit
                        .summary()
                        .ok()
                        .flatten()
                        .unwrap_or_default()
                        .to_string(),
                    author: commit.author().name().unwrap_or_default().to_string(),
                    time: commit.time().seconds(),
                })
            })
            .collect()
    }

    pub fn branches(&self) -> Result<Vec<BranchInfo>, GitError> {
        let mut result = Vec::new();
        for entry in self.inner.branches(Some(BranchType::Local))? {
            let (branch, _) = entry?;
            let name = branch.name()?.unwrap_or_default().to_string();
            let upstream = branch.upstream().ok();
            let (ahead, behind) = match (&upstream, branch.get().target()) {
                (Some(up), Some(local)) => match up.get().target() {
                    Some(remote) => self.inner.graph_ahead_behind(local, remote)?,
                    None => (0, 0),
                },
                _ => (0, 0),
            };
            let upstream = upstream.and_then(|up| up.name().ok().flatten().map(String::from));
            result.push(BranchInfo {
                name,
                is_head: branch.is_head(),
                upstream,
                ahead,
                behind,
            });
        }
        result.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(result)
    }

    pub fn create_branch(&self, name: &str, checkout: bool) -> Result<(), GitError> {
        if !git2::Branch::name_is_valid(name)? {
            return Err(GitError::InvalidName(name.to_string()));
        }
        let commit = self.head_commit()?.ok_or_else(|| {
            GitError::Git("Ein Branch braucht mindestens einen Commit".to_string())
        })?;
        self.inner.branch(name, &commit, false)?;
        if checkout {
            self.switch_branch(name)?;
        }
        Ok(())
    }

    /// Wechselt den Branch. Ungesicherte Änderungen werden nie überschrieben.
    pub fn switch_branch(&self, name: &str) -> Result<(), GitError> {
        let branch = self
            .inner
            .find_branch(name, BranchType::Local)
            .map_err(|_| GitError::BranchNotFound(name.to_string()))?;
        let reference = branch.get();
        let refname = reference
            .name()
            .map_err(|_| GitError::InvalidName(name.to_string()))?
            .to_string();
        let tree = reference.peel_to_tree()?;
        let mut checkout = CheckoutBuilder::new();
        checkout.safe();
        self.inner
            .checkout_tree(tree.as_object(), Some(&mut checkout))
            .map_err(|err| match err.code() {
                ErrorCode::Conflict => GitError::Conflict(err.message().to_string()),
                _ => GitError::from(err),
            })?;
        self.inner.set_head(&refname)?;
        Ok(())
    }

    /// Alle versionierten Dateien laut Index, relativ zur Wurzel.
    pub fn tracked_files(&self) -> Result<Vec<String>, GitError> {
        let index = self.inner.index()?;
        Ok(index
            .iter()
            .filter_map(|entry| String::from_utf8(entry.path).ok())
            .collect())
    }

    /// Adresse eines Remotes, z. B. `origin`.
    pub fn remote_url(&self, name: &str) -> Option<String> {
        self.inner
            .find_remote(name)
            .ok()?
            .url()
            .ok()
            .map(String::from)
    }

    pub(super) fn workdir(&self) -> Result<&Path, GitError> {
        self.inner
            .workdir()
            .ok_or_else(|| GitError::Git("Bare-Repositories werden nicht unterstützt".to_string()))
    }

    pub(super) fn head_commit(&self) -> Result<Option<git2::Commit<'_>>, GitError> {
        match self.inner.head() {
            Ok(head) => Ok(Some(head.peel_to_commit()?)),
            Err(err) if matches!(err.code(), ErrorCode::UnbornBranch | ErrorCode::NotFound) => {
                Ok(None)
            }
            Err(err) => Err(err.into()),
        }
    }

    pub(super) fn head_tree(&self) -> Result<Option<git2::Tree<'_>>, GitError> {
        Ok(match self.head_commit()? {
            Some(commit) => Some(commit.tree()?),
            None => None,
        })
    }

    pub(super) fn head_branch_name(&self) -> Option<String> {
        let head = self.inner.find_reference("HEAD").ok()?;
        let target = head.symbolic_target().ok()??;
        Some(target.trim_start_matches("refs/heads/").to_string())
    }
}

/// Nur relative Pfade innerhalb des Repositorys sind erlaubt.
pub(super) fn check_relative(path: &str) -> Result<(), GitError> {
    let valid = !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    if valid {
        Ok(())
    } else {
        Err(GitError::InvalidPath(path.to_string()))
    }
}

fn index_change(status: Status) -> Option<ChangeKind> {
    if status.contains(Status::INDEX_NEW) {
        Some(ChangeKind::Added)
    } else if status.contains(Status::INDEX_MODIFIED) {
        Some(ChangeKind::Modified)
    } else if status.contains(Status::INDEX_DELETED) {
        Some(ChangeKind::Deleted)
    } else if status.contains(Status::INDEX_RENAMED) {
        Some(ChangeKind::Renamed)
    } else if status.contains(Status::INDEX_TYPECHANGE) {
        Some(ChangeKind::TypeChange)
    } else {
        None
    }
}

fn worktree_change(status: Status) -> Option<ChangeKind> {
    if status.contains(Status::WT_NEW) {
        Some(ChangeKind::Untracked)
    } else if status.contains(Status::WT_MODIFIED) {
        Some(ChangeKind::Modified)
    } else if status.contains(Status::WT_DELETED) {
        Some(ChangeKind::Deleted)
    } else if status.contains(Status::WT_RENAMED) {
        Some(ChangeKind::Renamed)
    } else if status.contains(Status::WT_TYPECHANGE) {
        Some(ChangeKind::TypeChange)
    } else {
        None
    }
}
