use std::path::{Component, Path};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use git2::{
    BranchType, Delta, DiffFormat, DiffOptions, ErrorCode, Oid, Repository, Status, StatusOptions,
    build::CheckoutBuilder,
};

use super::error::GitError;
use super::native::{Extra, GitOutput, command_error};
use super::types::{
    BranchInfo, ChangeKind, CommitDetail, CommitFile, CommitInfo, FileChange, RepoInfo,
};

const MAX_COMMIT_DIFF_BYTES: usize = 200 * 1024;

pub struct Repo {
    pub(super) inner: Repository,
    /// Für Tests: so tun, als wäre kein `git` installiert.
    pub(super) without_git: bool,
    /// Bricht laufende Hooks und Übertragungen ab, siehe [`Repo::stoppable`].
    pub(super) cancel: Arc<AtomicBool>,
}

/// Status abfragen. Schreibt nie in den Index: Seit libgit2 2.0 frischt schon das
/// Nachsehen ihn auf und hielte dabei kurz die Sperre, an der ein gleichzeitiges
/// `git` eines Agenten scheitert.
pub(super) fn status_options() -> StatusOptions {
    let mut options = StatusOptions::new();
    options.update_index(false);
    options
}

/// Mit dem Arbeitsordner vergleichen, ohne in den Index zu schreiben, siehe
/// [`status_options`].
pub(super) fn diff_options() -> DiffOptions {
    let mut options = DiffOptions::new();
    options.update_index(false);
    options
}

impl std::fmt::Debug for Repo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Repo")
            .field("path", &self.inner.path())
            .finish()
    }
}

impl From<Repository> for Repo {
    fn from(inner: Repository) -> Self {
        Self {
            inner,
            without_git: false,
            cancel: Arc::default(),
        }
    }
}

impl Repo {
    /// Öffnet das Repository, in dem `path` liegt (sucht auch in Elternordnern).
    pub fn open(path: &Path) -> Result<Self, GitError> {
        super::config::patiently(|| Repository::discover(path))
            .map(Self::from)
            .map_err(|_| GitError::NotARepository(path.display().to_string()))
    }

    /// Hooks und Übertragungen dieses Repositorys enden, sobald `cancel` gesetzt
    /// ist. Sonst liefe ein Hook nach dem Anhalten bis zu seiner Zeitgrenze.
    pub fn stoppable(mut self, cancel: &Arc<AtomicBool>) -> Self {
        self.cancel = Arc::clone(cancel);
        self
    }

    pub fn init(path: &Path) -> Result<Self, GitError> {
        Ok(Repository::init(path)?.into())
    }

    /// Setzt Autor und E-Mail nur für dieses Repository.
    pub fn set_identity(&self, name: &str, email: &str) -> Result<(), GitError> {
        super::config::edit(&self.inner, |config| {
            config.set_str("user.name", name)?;
            config.set_str("user.email", email)
        })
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
        let mut options = status_options();
        options.include_untracked(true).recurse_untracked_dirs(true);
        let statuses = self.inner.statuses(Some(&mut options))?;
        let mut changes: Vec<FileChange> = statuses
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
            .collect();
        let same = self.only_seemingly_changed(
            changes
                .iter()
                .filter(|c| c.unstaged == Some(ChangeKind::Modified))
                .map(|c| c.path.as_str()),
        );
        changes.retain_mut(|change| {
            if same.contains(&change.path) {
                change.unstaged = None;
            }
            change.staged.is_some() || change.unstaged.is_some()
        });
        Ok(changes)
    }

    /// Unified Diff einer Datei: `staged` vergleicht HEAD mit dem Index,
    /// sonst den Index mit dem Arbeitsverzeichnis.
    pub fn diff(&self, path: &str, staged: bool) -> Result<String, GitError> {
        check_relative(path)?;
        let mut options = diff_options();
        options.pathspec(path)?.disable_pathspec_match(true);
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

    pub fn unstage(&self, paths: &[&str]) -> Result<(), GitError> {
        for path in paths {
            check_relative(path)?;
        }
        let head = self.head_commit()?;
        if self.has_git() {
            return self.reset_paths(head.as_ref(), paths);
        }
        match head {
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

    /// Setzt `paths` im Index auf den Stand von `commit`, ohne Commit auf leer.
    /// Was es dort nicht gibt, fällt aus dem Index.
    ///
    /// Das macht `git`, nicht libgit2: `git` vergleicht Zeiten auf die Sekunde,
    /// libgit2 genauer. Schreibt libgit2 den Index, hält `git` eine Datei, die
    /// sich in derselben Sekunde bei gleicher Größe geändert hat, für
    /// unverändert, und sie fehlt im nächsten Commit (ADR-0100).
    pub(super) fn reset_paths(
        &self,
        commit: Option<&git2::Commit<'_>>,
        paths: &[&str],
    ) -> Result<(), GitError> {
        // Eine leere Liste hieße für Git: alles.
        if paths.is_empty() {
            return Ok(());
        }
        let id = commit.map(|c| c.id().to_string());
        let mut args = vec![
            "--literal-pathspecs",
            "reset",
            "--quiet",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        args.extend(id.as_deref());
        self.git_with(
            &args,
            &Extra {
                input: Some(paths.join("\0").as_bytes()),
                ..Extra::default()
            },
        )
        .map(drop)
        .map_err(command_error)
    }

    /// Verwirft ungesicherte Änderungen einer einzelnen Datei (oder löscht eine
    /// ungetrackte Datei). Schützt `.git` und Pfade außerhalb des Repos.
    pub fn discard_file(&self, path: &str) -> Result<(), GitError> {
        check_relative(path)?;
        if path == ".git" || path.starts_with(".git/") || path.starts_with(".git\\") {
            return Err(GitError::InvalidPath(path.to_string()));
        }
        let root = self.workdir()?.to_path_buf();
        let target = root.join(path);
        let index = self.inner.index()?;
        let tracked = index.get_path(Path::new(path), 0).is_some();
        drop(index);
        if tracked {
            self.restore_from_index(path)?;
        } else if target.is_file() || target.is_symlink() {
            std::fs::remove_file(&target)
                .map_err(|e| GitError::Git(format!("Datei konnte nicht gelöscht werden: {e}")))?;
        } else if target.is_dir() {
            std::fs::remove_dir_all(&target)
                .map_err(|e| GitError::Git(format!("Ordner konnte nicht gelöscht werden: {e}")))?;
        }
        Ok(())
    }

    /// Metadaten, Dateiliste und begrenzter Diff eines einzelnen Commits.
    pub fn commit_detail(&self, sha: &str) -> Result<CommitDetail, GitError> {
        let oid = Oid::from_str(sha.trim())
            .map_err(|_| GitError::Git(format!("Ungültige Commit-ID: {sha}")))?;
        let commit = self.inner.find_commit(oid)?;
        let tree = commit.tree()?;
        let parent_tree = if commit.parent_count() > 0 {
            Some(commit.parent(0)?.tree()?)
        } else {
            None
        };
        let mut opts = DiffOptions::new();
        let diff =
            self.inner
                .diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), Some(&mut opts))?;

        let mut files: Vec<CommitFile> = Vec::new();
        let mut diff_text = String::new();
        let mut truncated = false;
        let mut file_index: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();

        for delta in diff.deltas() {
            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let kind = match delta.status() {
                Delta::Added => ChangeKind::Added,
                Delta::Deleted => ChangeKind::Deleted,
                Delta::Renamed => ChangeKind::Renamed,
                Delta::Typechange => ChangeKind::TypeChange,
                _ => ChangeKind::Modified,
            };
            file_index.insert(path.clone(), files.len());
            files.push(CommitFile {
                path,
                kind,
                additions: 0,
                deletions: 0,
            });
        }

        diff.print(DiffFormat::Patch, |delta, _hunk, line| {
            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Some(&idx) = file_index.get(&path) {
                match line.origin() {
                    '+' => files[idx].additions += 1,
                    '-' => files[idx].deletions += 1,
                    _ => {}
                }
            }
            if !truncated {
                if diff_text.len() >= MAX_COMMIT_DIFF_BYTES {
                    truncated = true;
                } else {
                    if matches!(line.origin(), '+' | '-' | ' ') {
                        diff_text.push(line.origin());
                    }
                    diff_text.push_str(&String::from_utf8_lossy(line.content()));
                }
            }
            true
        })?;

        let author = commit.author();
        Ok(CommitDetail {
            id: commit.id().to_string(),
            summary: commit
                .summary()
                .ok()
                .flatten()
                .unwrap_or_default()
                .to_string(),
            body: commit
                .body()
                .ok()
                .flatten()
                .unwrap_or_default()
                .trim()
                .to_string(),
            author: author.name().unwrap_or_default().to_string(),
            email: author.email().unwrap_or_default().to_string(),
            time: commit.time().seconds(),
            files,
            diff: diff_text,
            truncated,
        })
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
            let name = branch.name().unwrap_or_default().to_string();
            let upstream = branch.upstream().ok();
            let (ahead, behind) = match (&upstream, branch.get().target()) {
                (Some(up), Some(local)) => match up.get().target() {
                    Some(remote) => self.inner.graph_ahead_behind(local, remote)?,
                    None => (0, 0),
                },
                _ => (0, 0),
            };
            let upstream = upstream.and_then(|up| up.name().ok().map(String::from));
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
        if self.has_git() {
            return self
                .git(&["switch", "--quiet", "--no-guess", name], None)
                .map(drop)
                .map_err(switch_error);
        }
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

    /// Holt eine Datei aus dem Index zurück, bei Git LFS mit vollem Inhalt.
    pub(super) fn restore_from_index(&self, path: &str) -> Result<(), GitError> {
        if self.has_git() {
            return self
                .git(
                    &["--literal-pathspecs", "checkout", "--quiet", "--", path],
                    None,
                )
                .map(drop)
                .map_err(command_error);
        }
        let mut checkout = CheckoutBuilder::new();
        checkout.path(path)?.force().remove_untracked(false);
        self.inner.checkout_index(None, Some(&mut checkout))?;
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

    /// Ob `path` (oder etwas in diesem Ordner) versioniert ist.
    pub(crate) fn tracks(&self, path: &str) -> bool {
        // Ordner kommen auch als `name/`, damit Ausschlussregeln für Ordner greifen.
        let path = path.trim_end_matches('/');
        self.inner.index().is_ok_and(|index| {
            index.get_path(Path::new(path), 0).is_some()
                || index.find_prefix(format!("{path}/")).is_ok()
        })
    }

    /// Wann der Branch zuletzt gewechselt oder weiterbewegt wurde.
    pub(crate) fn last_moved(&self) -> Option<std::time::SystemTime> {
        let time = |name: &str| self.inner.path().join(name).metadata()?.modified();
        time("logs/HEAD").or_else(|_| time("HEAD")).ok()
    }

    /// Ob `path` ausgeschlossen und nicht trotzdem versioniert ist.
    pub(crate) fn ignores(&self, path: &str) -> bool {
        self.excludes(path) && !self.tracks(path)
    }

    /// Ob die Ausschlussregeln auf `path` zutreffen, versioniert oder nicht.
    pub(super) fn excludes(&self, path: &str) -> bool {
        self.inner.is_path_ignored(path).unwrap_or(false)
    }

    /// Dateien, die Git nicht verwaltet, auch ausgeschlossene. Ausgeschlossene
    /// Ordner wie `node_modules` bleiben zu.
    pub(crate) fn outside_git(&self) -> Result<Vec<String>, GitError> {
        let mut options = status_options();
        options
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .include_ignored(true)
            .recurse_ignored_dirs(false);
        let statuses = self.inner.statuses(Some(&mut options))?;
        let mut paths: Vec<String> = statuses
            .iter()
            .filter(|e| e.status().intersects(Status::WT_NEW | Status::IGNORED))
            .filter_map(|e| e.path().ok().map(String::from))
            .filter(|path| !path.ends_with('/'))
            .collect();
        paths.sort();
        Ok(paths)
    }

    /// Textinhalt eines Objekts, falls Git es noch hat.
    pub(crate) fn blob_text(&self, id: &str) -> Option<String> {
        let blob = self.inner.find_blob(Oid::from_str(id).ok()?).ok()?;
        String::from_utf8(blob.content().to_vec()).ok()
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

/// Kennung, unter der Git diesen Inhalt ablegt.
pub(crate) fn blob_id(content: &[u8]) -> Option<String> {
    Oid::hash_object(git2::ObjectType::Blob, content)
        .ok()
        .map(|id| id.to_string())
}

/// Unterschied zweier Texte als Patch.
pub(crate) fn text_diff(path: &str, old: &str, new: &str) -> Option<String> {
    let path = Some(Path::new(path));
    let mut patch =
        git2::Patch::from_buffers(old.as_bytes(), path, new.as_bytes(), path, None).ok()?;
    let buffer = patch.to_buf().ok()?;
    Some(String::from_utf8_lossy(&buffer).into_owned())
}

/// `git switch` nennt die betroffenen Dateien eingerückt.
fn switch_error(out: GitOutput) -> GitError {
    if !out.stderr.contains("would be overwritten") {
        return command_error(out);
    }
    let files: Vec<&str> = out
        .stderr
        .lines()
        .filter_map(|l| l.strip_prefix('\t'))
        .collect();
    GitError::Conflict(files.join(", "))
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
