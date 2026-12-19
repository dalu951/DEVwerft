//! Parallele Arbeitskopien (Git-Worktrees): Jeder Agent bekommt einen eigenen
//! Ordner mit eigenem Branch, damit mehrere gleichzeitig am selben Projekt
//! arbeiten können, ohne sich in die Quere zu kommen (ADR-0019).

use std::fs;
use std::path::{Path, PathBuf};

use git2::{BranchType, Repository, StatusOptions, WorktreeAddOptions, build::CheckoutBuilder};

use super::error::GitError;
use super::repo::Repo;
use super::types::{MergeOutcome, Worktree};

/// Präfix der Branches, die Devwerft für parallele Agenten anlegt.
pub const WORKTREE_BRANCH_PREFIX: &str = "devwerft/";

const TASK_KEY: &str = "devwerft-task";
const AGENT_KEY: &str = "devwerft-agent";
const BASE_KEY: &str = "devwerft-base";

impl Repo {
    /// Arbeitsordner des Hauptrepositorys, auch wenn `self` in einem
    /// Worktree geöffnet wurde.
    pub fn main_root(&self) -> Result<PathBuf, GitError> {
        if self.inner.is_worktree() {
            let common = self.inner.commondir();
            let root = common.parent().unwrap_or(common);
            return Ok(root.to_path_buf());
        }
        Ok(self.info()?.root)
    }

    /// Legt eine neue Arbeitskopie unter `base_dir` an. Der Branch
    /// `devwerft/<name>` startet beim aktuellen Stand von HEAD.
    pub fn add_worktree(
        &self,
        base_dir: &Path,
        task: &str,
        agent: &str,
    ) -> Result<Worktree, GitError> {
        let main = self.main()?;
        let head = main
            .head()
            .ok()
            .and_then(|h| h.peel_to_commit().ok())
            .ok_or_else(|| {
                GitError::Git("Parallele Agenten brauchen mindestens einen Commit".into())
            })?;
        let base = head_branch(&main);

        let slug = slugify(task);
        let mut name = slug.clone();
        let mut n = 2;
        while main.find_worktree(&name).is_ok()
            || main
                .find_branch(
                    &format!("{WORKTREE_BRANCH_PREFIX}{name}"),
                    BranchType::Local,
                )
                .is_ok()
            || base_dir.join(&name).exists()
        {
            name = format!("{slug}-{n}");
            n += 1;
        }
        let branch_name = format!("{WORKTREE_BRANCH_PREFIX}{name}");
        fs::create_dir_all(base_dir).map_err(|e| GitError::Git(e.to_string()))?;
        let branch = main.branch(&branch_name, &head, false)?;
        let path = base_dir.join(&name);
        let mut opts = WorktreeAddOptions::new();
        opts.reference(Some(branch.get()));
        if let Err(err) = main.worktree(&name, &path, Some(&opts)) {
            let _ = main
                .find_branch(&branch_name, BranchType::Local)
                .and_then(|mut b| b.delete());
            return Err(err.into());
        }

        let mut config = main.config()?;
        let first_line = task.lines().next().unwrap_or_default().trim();
        config.set_str(&format!("branch.{branch_name}.description"), task.trim())?;
        config.set_str(&format!("branch.{branch_name}.{TASK_KEY}"), first_line)?;
        config.set_str(&format!("branch.{branch_name}.{AGENT_KEY}"), agent)?;
        if let Some(base) = &base {
            config.set_str(&format!("branch.{branch_name}.{BASE_KEY}"), base)?;
        }
        self.worktree(&name)
    }

    /// Alle Arbeitskopien, die Devwerft für parallele Agenten angelegt hat.
    pub fn worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        let main = self.main()?;
        let mut list = Vec::new();
        for name in main.worktrees()?.iter().flatten().flatten() {
            if let Ok(wt) = self.worktree(name) {
                list.push(wt);
            }
        }
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(list)
    }

    /// Eine Arbeitskopie mit Stand gegenüber dem Branch des Hauptordners.
    pub fn worktree(&self, name: &str) -> Result<Worktree, GitError> {
        let main = self.main()?;
        let wt = main
            .find_worktree(name)
            .map_err(|_| GitError::BranchNotFound(name.to_string()))?;
        let path = wt.path().to_path_buf();
        let missing = !path.exists();
        let (branch, changes) = if missing {
            (format!("{WORKTREE_BRANCH_PREFIX}{name}"), Vec::new())
        } else {
            let repo = Repository::open_from_worktree(&wt)?;
            let branch = head_branch(&repo).unwrap_or_default();
            (branch, changed_paths(&repo)?)
        };
        if !branch.starts_with(WORKTREE_BRANCH_PREFIX) {
            return Err(GitError::BranchNotFound(name.to_string()));
        }
        let config = main.config()?.snapshot()?;
        let get = |key: &str| config.get_string(&format!("branch.{branch}.{key}")).ok();
        let base = get(BASE_KEY).or_else(|| head_branch(&main));
        let (ahead, behind) = match (branch_tip(&main, &branch), base_tip(&main, base.as_deref())) {
            (Some(tip), Some(base)) => main.graph_ahead_behind(tip, base)?,
            _ => (0, 0),
        };
        Ok(Worktree {
            name: name.to_string(),
            path,
            task: get(TASK_KEY).unwrap_or_else(|| name.to_string()),
            agent: get(AGENT_KEY),
            branch,
            base,
            changes,
            ahead,
            behind,
            missing,
        })
    }

    /// Sichert alle offenen Änderungen der Arbeitskopie als einen Commit.
    /// Gibt `None` zurück, wenn es nichts zu sichern gab.
    pub fn commit_worktree(&self, name: &str, message: &str) -> Result<Option<String>, GitError> {
        let wt = self.worktree(name)?;
        if wt.changes.is_empty() {
            return Ok(None);
        }
        let repo = Repo::open(&wt.path)?;
        let paths: Vec<&str> = wt.changes.iter().map(String::as_str).collect();
        repo.stage(&paths)?;
        repo.commit(message).map(Some)
    }

    /// Führt den Branch der Arbeitskopie in den aktuellen Branch des
    /// Hauptordners zusammen. Bei Konflikten bleibt alles unverändert.
    pub fn merge_worktree(&self, name: &str) -> Result<MergeOutcome, GitError> {
        let wt = self.worktree(name)?;
        if !wt.changes.is_empty() {
            return Err(GitError::Git(
                "Die Arbeitskopie hat noch ungesicherte Änderungen".into(),
            ));
        }
        let main = self.main()?;
        if main.head_detached().unwrap_or(false) {
            return Err(GitError::Git(
                "Im Projekt ist kein Branch ausgecheckt. Wechsle zuerst auf einen Branch.".into(),
            ));
        }
        if !changed_paths_tracked(&main)?.is_empty() {
            return Err(GitError::Conflict(
                "Im Projektordner gibt es ungesicherte Änderungen. Committe oder verwirf sie zuerst."
                    .into(),
            ));
        }
        let ours = main.head()?.peel_to_commit()?;
        let theirs_id = branch_tip(&main, &wt.branch)
            .ok_or_else(|| GitError::BranchNotFound(wt.branch.clone()))?;
        let theirs = main.find_commit(theirs_id)?;

        if ours.id() == theirs.id() || main.graph_descendant_of(ours.id(), theirs.id())? {
            return Ok(MergeOutcome::UpToDate);
        }
        let files = changed_between(&main, &ours, &theirs)?;

        let mut checkout = CheckoutBuilder::new();
        checkout.safe();
        if main.graph_descendant_of(theirs.id(), ours.id())? {
            // Vorspulen: der Hauptbranch hat seit dem Start nichts Neues.
            main.checkout_tree(theirs.as_object(), Some(&mut checkout))
                .map_err(checkout_err)?;
            main.head()?
                .set_target(theirs.id(), &format!("devwerft: {} übernommen", wt.task))?;
            return Ok(MergeOutcome::Merged {
                commit: theirs.id().to_string(),
                files,
                fast_forward: true,
            });
        }

        let mut index = main.merge_commits(&ours, &theirs, None)?;
        if index.has_conflicts() {
            let mut paths: Vec<String> = index
                .conflicts()?
                .flatten()
                .filter_map(|c| c.our.or(c.their).or(c.ancestor))
                .filter_map(|e| String::from_utf8(e.path).ok())
                .collect();
            paths.sort();
            paths.dedup();
            return Ok(MergeOutcome::Conflicts { files: paths });
        }
        let tree_id = index.write_tree_to(&main)?;
        let tree = main.find_tree(tree_id)?;
        main.checkout_tree(tree.as_object(), Some(&mut checkout))
            .map_err(checkout_err)?;
        let signature = main.signature().map_err(|_| GitError::MissingIdentity)?;
        let message = format!(
            "Merge: {}\n\nBranch {} zusammengeführt.",
            wt.task, wt.branch
        );
        let commit = main.commit(
            Some("HEAD"),
            &signature,
            &signature,
            &message,
            &tree,
            &[&ours, &theirs],
        )?;
        // Index an den neuen Stand angleichen, damit nichts als geändert erscheint.
        let mut idx = main.index()?;
        idx.read_tree(&tree)?;
        idx.write()?;
        Ok(MergeOutcome::Merged {
            commit: commit.to_string(),
            files,
            fast_forward: false,
        })
    }

    /// Entfernt Arbeitskopie und Ordner. Mit `delete_branch` auch den Branch,
    /// sonst bleibt die Arbeit im Branch erhalten.
    pub fn remove_worktree(&self, name: &str, delete_branch: bool) -> Result<(), GitError> {
        let wt = self.worktree(name)?;
        let main = self.main()?;
        if wt.path.exists() {
            fs::remove_dir_all(&wt.path).map_err(|e| GitError::Git(e.to_string()))?;
        }
        let handle = main.find_worktree(name)?;
        let mut prune = git2::WorktreePruneOptions::new();
        prune.valid(true).working_tree(true).locked(false);
        handle.prune(Some(&mut prune))?;
        if delete_branch {
            if let Ok(mut branch) = main.find_branch(&wt.branch, BranchType::Local) {
                branch.delete()?;
            }
            if let Ok(mut config) = main.config() {
                for key in ["description", TASK_KEY, AGENT_KEY, BASE_KEY] {
                    let _ = config.remove(&format!("branch.{}.{key}", wt.branch));
                }
            }
        }
        Ok(())
    }

    fn main(&self) -> Result<Repository, GitError> {
        Ok(Repository::open(self.main_root()?)?)
    }
}

fn checkout_err(err: git2::Error) -> GitError {
    match err.code() {
        git2::ErrorCode::Conflict => GitError::Conflict(err.message().to_string()),
        _ => GitError::from(err),
    }
}

fn head_branch(repo: &Repository) -> Option<String> {
    let head = repo.find_reference("HEAD").ok()?;
    let target = head.symbolic_target().ok()??;
    Some(target.trim_start_matches("refs/heads/").to_string())
}

fn branch_tip(repo: &Repository, branch: &str) -> Option<git2::Oid> {
    repo.find_branch(branch, BranchType::Local)
        .ok()?
        .get()
        .target()
}

fn base_tip(repo: &Repository, base: Option<&str>) -> Option<git2::Oid> {
    match base {
        Some(b) => branch_tip(repo, b),
        None => repo.head().ok()?.target(),
    }
}

/// Geänderte und neue Dateien, ohne ignorierte.
fn changed_paths(repo: &Repository) -> Result<Vec<String>, GitError> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    Ok(repo
        .statuses(Some(&mut opts))?
        .iter()
        .filter_map(|e| e.path().ok().map(String::from))
        .collect())
}

/// Wie `changed_paths`, aber nur versionierte Dateien. Neue, unversionierte
/// Dateien im Hauptordner stören ein Zusammenführen nicht.
fn changed_paths_tracked(repo: &Repository) -> Result<Vec<String>, GitError> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    Ok(repo
        .statuses(Some(&mut opts))?
        .iter()
        .filter_map(|e| e.path().ok().map(String::from))
        .collect())
}

/// Dateien, die der Branch gegenüber dem gemeinsamen Vorfahren ändert.
fn changed_between(
    repo: &Repository,
    ours: &git2::Commit<'_>,
    theirs: &git2::Commit<'_>,
) -> Result<Vec<String>, GitError> {
    let base = repo.merge_base(ours.id(), theirs.id())?;
    let base_tree = repo.find_commit(base)?.tree()?;
    let diff = repo.diff_tree_to_tree(Some(&base_tree), Some(&theirs.tree()?), None)?;
    let mut files: Vec<String> = diff
        .deltas()
        .filter_map(|d| {
            d.new_file()
                .path()
                .or_else(|| d.old_file().path())
                .map(|p| p.to_string_lossy().into_owned())
        })
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

/// Kurzer, git-tauglicher Name aus der Aufgabe, z. B. `suche-ueber-alle-repos`.
pub fn slugify(task: &str) -> String {
    let mut out = String::new();
    for ch in task
        .lines()
        .next()
        .unwrap_or_default()
        .to_lowercase()
        .chars()
    {
        let piece = match ch {
            'ä' => "ae",
            'ö' => "oe",
            'ü' => "ue",
            'ß' => "ss",
            c if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => "-",
        };
        out.push_str(piece);
    }
    let mut slug = String::new();
    for part in out.split('-').filter(|p| !p.is_empty()) {
        if slug.len() + part.len() + 1 > 40 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(part);
    }
    if slug.is_empty() {
        "aufgabe".to_string()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    use super::slugify;

    #[test]
    fn slug_aus_aufgabe() {
        assert_eq!(
            slugify("Füge eine Suche über alle Repos hinzu."),
            "fuege-eine-suche-ueber-alle-repos-hinzu"
        );
        assert_eq!(slugify("  ?!  "), "aufgabe");
        assert!(slugify(&"wort ".repeat(30)).len() <= 40);
    }
}
