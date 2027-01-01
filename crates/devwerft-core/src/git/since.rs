//! Was sich seit einem Commit geändert hat, gesichert oder nicht, und eine
//! Kopie des jetzigen Stands zum Ausprobieren (ADR-0083).

use std::cell::RefCell;
use std::fs;
use std::path::Path;

use git2::{Diff, Oid, RepositoryState};
use serde::Serialize;

use super::error::GitError;
use super::native::command_error;
use super::replay::Stage;
use super::repo::{Repo, contained_path, diff_options};

/// Größere Dateien schreibt niemand von Hand.
const MAX_BYTES: u64 = 1024 * 1024;

/// Eine geänderte Datei mit beiden Fassungen. Was kein Text ist, fehlt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileSince {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Neue oder geänderte Zeilen, ab 1 gezählt.
    pub added: Vec<u32>,
}

/// Womit der jetzige Stand verglichen wird.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Base {
    pub commit: String,
    /// Gesetzt, wenn die ganze Arbeit eines eigenen Branches zählt.
    pub branch: Option<String>,
}

impl Repo {
    /// Auf einem eigenen Branch zählt alles, was er dem Hauptbranch voraushat.
    /// Sonst nur, was noch nicht gesichert ist. `None` ohne ersten Commit.
    pub fn work_base(&self) -> Result<Option<Base>, GitError> {
        let Some(head) = self.log(1)?.into_iter().next() else {
            return Ok(None);
        };
        let main = self.default_branch().filter(|main| {
            self.info()
                .is_ok_and(|i| i.head_branch.as_ref() != Some(main))
        });
        let fork = main.and_then(|main| {
            let tip = self
                .inner
                .find_branch(&main, git2::BranchType::Local)
                .ok()?
                .get()
                .target()?;
            let fork = self
                .inner
                .merge_base(tip, Oid::from_str(&head.id).ok()?)
                .ok()?;
            Some(Base {
                commit: fork.to_string(),
                branch: Some(main),
            })
        });
        Ok(Some(fork.unwrap_or(Base {
            commit: head.id,
            branch: None,
        })))
    }

    /// Alle Dateien, die jetzt anders sind als in `commit`.
    pub fn since(&self, commit: &str) -> Result<Vec<FileSince>, GitError> {
        let root = self.workdir()?.to_path_buf();
        let diff = self.diff_since(commit)?;
        let files = RefCell::new(Vec::<FileSince>::new());
        diff.foreach(
            &mut |delta, _| {
                let (old, new) = (delta.old_file(), delta.new_file());
                let Some(path) = new.path().or(old.path()).and_then(|p| p.to_str()) else {
                    return true;
                };
                let before = (delta.status() != git2::Delta::Untracked)
                    .then(|| self.blob_text(&old.id().to_string()))
                    .flatten();
                let place = root.join(path);
                let after = place
                    .symlink_metadata()
                    .ok()
                    .filter(|meta| meta.is_file() && meta.len() <= MAX_BYTES)
                    .and_then(|_| fs::read_to_string(&place).ok());
                files.borrow_mut().push(FileSince {
                    path: path.replace('\\', "/"),
                    before,
                    after,
                    added: Vec::new(),
                });
                true
            },
            None,
            None,
            Some(&mut |_, _, line| {
                if line.origin() == '+'
                    && let (Some(number), Some(file)) =
                        (line.new_lineno(), files.borrow_mut().last_mut())
                {
                    file.added.push(number);
                }
                true
            }),
        )?;
        Ok(files.into_inner())
    }

    /// Bis zu welchem Commit von `base` diese Kopie schon alles enthält, auch
    /// wenn der Merge dafür noch offen ist.
    pub(crate) fn contains_up_to(&self, base: &str) -> Result<String, GitError> {
        if self.inner.state() == RepositoryState::Merge {
            return self.commit_named("MERGE_HEAD");
        }
        let id = |name: &str| Ok::<_, GitError>(Oid::from_str(&self.commit_named(name)?)?);
        Ok(self.inner.merge_base(id("HEAD")?, id(base)?)?.to_string())
    }

    /// Dateien, die in `new` anders sind als in `old`.
    pub(crate) fn changed_from(&self, old: &str, new: &str) -> Result<Vec<String>, GitError> {
        let tree = |id: &str| self.inner.find_commit(Oid::from_str(id)?)?.tree();
        let diff = self
            .inner
            .diff_tree_to_tree(Some(&tree(old)?), Some(&tree(new)?), None)?;
        Ok(diff
            .deltas()
            .filter_map(|d| d.new_file().path().or(d.old_file().path()))
            .map(|path| path.to_string_lossy().into_owned())
            .collect())
    }

    /// Stellt eine Datei so her, wie sie in `commit` war. Gab es sie dort nicht,
    /// ist sie danach weg.
    pub fn put_back(&self, commit: &str, path: &str) -> Result<(), GitError> {
        let target = contained_path(self.workdir()?, path)?;
        let tree = self.inner.find_commit(Oid::from_str(commit)?)?.tree()?;
        if tree.get_path(Path::new(path)).is_ok() {
            let args = ["--literal-pathspecs", "checkout", "--quiet", commit, "--"];
            self.git(&[&args[..], &[path]].concat(), None)
                .map_err(command_error)?;
            return Ok(());
        }
        match fs::remove_file(target) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                Err(GitError::Git(err.to_string()))
            }
            _ if self.tracks(path) => self.stage(&[path]),
            _ => Ok(()),
        }
    }

    pub(super) fn diff_since(&self, commit: &str) -> Result<Diff<'_>, GitError> {
        let tree = self.inner.find_commit(Oid::from_str(commit)?)?.tree()?;
        let mut options = diff_options();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .show_untracked_content(true)
            .ignore_submodules(true)
            .context_lines(0)
            .max_size(MAX_BYTES as i64);
        Ok(self
            .inner
            .diff_tree_to_workdir_with_index(Some(&tree), Some(&mut options))?)
    }

    /// Legt den jetzigen Stand samt ungesicherter Änderungen in `stage` ab. Was
    /// Git ausschließt, kommt nicht mit.
    pub(crate) fn mirror(&self, stage: &Stage) -> Result<(), GitError> {
        let head = self
            .log(1)?
            .into_iter()
            .next()
            .ok_or_else(|| GitError::Git("Es gibt noch keinen Commit.".into()))?;
        self.lay_out(stage, &head.id)?;
        let root = self.workdir()?;
        let tree = stage.tree();
        for delta in self.diff_since(&head.id)?.deltas() {
            let Some(path) = delta.new_file().path().or(delta.old_file().path()) else {
                continue;
            };
            let name = path.to_string_lossy().into_owned();
            let copied = crate::copies::replace_files(root, &tree, std::slice::from_ref(&name))
                .unwrap_or(false);
            // Gelöschtes und Verweise, die nach draußen führen könnten.
            if !copied
                && let Ok(target) = contained_path(&tree, &name)
                && target.symlink_metadata().is_ok_and(|m| !m.is_dir())
            {
                fs::remove_file(target).map_err(|e| GitError::Git(e.to_string()))?;
            }
        }
        Ok(())
    }
}
