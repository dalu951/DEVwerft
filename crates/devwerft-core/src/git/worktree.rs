//! Parallele Arbeitskopien (Git-Worktrees): Jeder Agent bekommt einen eigenen
//! Ordner mit eigenem Branch, damit mehrere gleichzeitig am selben Projekt
//! arbeiten können, ohne sich in die Quere zu kommen (ADR-0019).

use std::fs;
use std::path::{Path, PathBuf};

use git2::{BranchType, Repository, RepositoryState, WorktreeAddOptions, build::CheckoutBuilder};

use super::config;
use super::error::GitError;
use super::leftover::Leftover;
use super::native::command_error;
use super::repo::Repo;
use super::types::{ChangeKind, FileChange, MergeOutcome, Worktree};
use super::withheld::Withheld;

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
        self.add_worktree_from(base_dir, task, agent, None)
    }

    /// Wie [`Repo::add_worktree`], startet aber beim Branch `from`. Gibt es ihn
    /// nur auf einem Server (`origin/thema`), fließt die Arbeit später in den
    /// gleichnamigen Branch hier zurück.
    pub fn add_worktree_from(
        &self,
        base_dir: &Path,
        task: &str,
        agent: &str,
        from: Option<&str>,
    ) -> Result<Worktree, GitError> {
        let main = self.main()?;
        let (head, base) = match from {
            Some(name) => {
                let (branch, base) = start_branch(&main, name)?;
                (branch.get().peel_to_commit()?, Some(base))
            }
            None => {
                let head = main
                    .head()
                    .ok()
                    .and_then(|h| h.peel_to_commit().ok())
                    .ok_or_else(|| {
                        GitError::Git("Parallele Agenten brauchen mindestens einen Commit".into())
                    })?;
                (head, head_branch(&main))
            }
        };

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
            // Ein Absturz ließ die Sperre des Branches liegen. Darunter ginge nichts mehr.
            || main
                .commondir()
                .join(format!("refs/heads/{WORKTREE_BRANCH_PREFIX}{name}.lock"))
                .exists()
        {
            name = format!("{slug}-{n}");
            n += 1;
        }
        let branch_name = format!("{WORKTREE_BRANCH_PREFIX}{name}");
        fs::create_dir_all(base_dir).map_err(|e| GitError::Git(e.to_string()))?;
        let branch = main.branch(&branch_name, &head, false)?;
        let path = base_dir.join(&name);
        if let Err(err) = self.check_out_worktree(&main, &name, &path, &branch) {
            let _ = main
                .find_branch(&branch_name, BranchType::Local)
                .and_then(|mut b| b.delete());
            return Err(err);
        }

        let first_line = task.lines().next().unwrap_or_default().trim();
        let key = |key: &str| format!("branch.{branch_name}.{key}");
        config::edit(&main, |config| {
            config.set_str(&key("description"), task.trim())?;
            config.set_str(&key(TASK_KEY), first_line)?;
            config.set_str(&key(AGENT_KEY), agent)?;
            base.iter()
                .try_for_each(|base| config.set_str(&key(BASE_KEY), base))
        })?;
        self.worktree(&name)
    }

    pub fn has_remote_branch(&self, remote: &str, branch: &str) -> bool {
        self.inner
            .find_branch(&format!("{remote}/{branch}"), BranchType::Remote)
            .is_ok()
    }

    /// Branches, bei denen eine Arbeitskopie starten kann: alle hier und die,
    /// die es nur auf einem Server gibt. Die der Arbeitskopien selbst fehlen.
    pub fn start_points(&self) -> Result<Vec<String>, GitError> {
        let main = self.main()?;
        let mut local = Vec::new();
        for entry in main.branches(Some(BranchType::Local))? {
            if let Ok(name) = entry?.0.name() {
                local.push(name.to_string());
            }
        }
        let mut remote = Vec::new();
        for entry in main.branches(Some(BranchType::Remote))? {
            let (branch, _) = entry?;
            // `origin/HEAD` verweist nur auf einen anderen Branch.
            if branch.get().symbolic_target()?.is_some() {
                continue;
            }
            if let Ok(name) = branch.name()
                && let Ok((_, here)) = start_branch(&main, name)
                && !local.contains(&here)
            {
                remote.push(name.to_string());
            }
        }
        local.sort();
        remote.sort();
        local.extend(remote);
        local.retain(|name| !name.contains(WORKTREE_BRANCH_PREFIX));
        Ok(local)
    }

    fn check_out_worktree(
        &self,
        main: &Repository,
        name: &str,
        path: &Path,
        branch: &git2::Branch<'_>,
    ) -> Result<(), GitError> {
        if self.has_git() {
            // Über Git, damit LFS-Dateien ihren Inhalt bekommen.
            let path = path.to_string_lossy();
            let branch = branch.name().unwrap_or_default();
            if path.is_empty() || path.starts_with('-') || path.contains('\0') {
                return Err(GitError::InvalidPath(path.into_owned()));
            }
            check_ref_arg(branch)?;
            return self
                .git(&["worktree", "add", "--quiet", "--", &path, branch], None)
                .map(drop)
                .map_err(command_error);
        }
        let mut opts = WorktreeAddOptions::new();
        opts.reference(Some(branch.get()));
        main.worktree(name, path, Some(&opts))?;
        Ok(())
    }

    /// Alle Arbeitskopien, die Devwerft für parallele Agenten angelegt hat.
    pub fn worktrees(&self) -> Result<Vec<Worktree>, GitError> {
        let main = self.main()?;
        let mut list = Vec::new();
        for name in main.worktrees()?.iter().flatten() {
            if let Ok(wt) = self.worktree(name) {
                list.push(wt);
            }
        }
        list.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(list)
    }

    /// Eine Arbeitskopie mit Stand gegenüber dem Branch des Hauptordners.
    pub fn worktree(&self, name: &str) -> Result<Worktree, GitError> {
        if name.is_empty() || name.contains(['/', '\\', '\0']) || name == "." || name == ".." {
            return Err(GitError::InvalidName(name.to_string()));
        }
        let main = self.main()?;
        let wt = main
            .find_worktree(name)
            .map_err(|_| GitError::BranchNotFound(name.to_string()))?;
        let path = wt.path().to_path_buf();
        if fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(GitError::InvalidPath(path.display().to_string()));
        }
        let missing = !path.exists();
        let config = config::patiently(|| main.config()?.snapshot())?;
        let own = format!("{WORKTREE_BRANCH_PREFIX}{name}");
        let (branch, tip, changes) = if missing {
            let tip = branch_tip(&main, &own);
            (own, tip, Vec::new())
        } else {
            let repo = Repo::from(config::patiently(|| Repository::open_from_worktree(&wt))?);
            // Manche Agenten benennen den Branch um oder arbeiten auf einem
            // eigenen weiter. Die Arbeitskopie bleibt trotzdem unsere (ADR-0101).
            let ours = |branch: &String| {
                branch.starts_with(WORKTREE_BRANCH_PREFIX)
                    || config
                        .get_string(&format!("branch.{branch}.{TASK_KEY}"))
                        .is_ok()
            };
            let branch = match head_branch(&repo.inner).filter(ours) {
                Some(branch) => branch,
                None if branch_tip(&main, &own).is_some() => own,
                None => return Err(GitError::BranchNotFound(name.to_string())),
            };
            let mut changes = repo.conflicted_paths()?;
            changes.extend(repo.status()?.into_iter().map(|c| c.path));
            changes.sort();
            changes.dedup();
            (branch, repo.head_commit()?.map(|c| c.id()), changes)
        };
        let get = |key: &str| config.get_string(&format!("branch.{branch}.{key}")).ok();
        // Ist der Ausgangs-Branch gelöscht, ließe sich die Arbeit sonst nie mehr
        // übernehmen.
        let base = get(BASE_KEY)
            .filter(|base| base_tip(&main, Some(base)).is_some())
            .or_else(|| head_branch(&main));
        let (ahead, behind) = match (tip, base_tip(&main, base.as_deref())) {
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

    /// Dateien, in denen ein Merge in der Arbeitskopie noch auf eine Entscheidung
    /// wartet.
    pub fn worktree_conflicts(&self, name: &str) -> Result<Vec<String>, GitError> {
        let wt = self.worktree(name)?;
        if wt.missing {
            return Ok(Vec::new());
        }
        Repo::open(&wt.path)?.conflicted_paths()
    }

    /// Holt Arbeit, die der Agent auf einem anderen Branch gemacht hat, auf den
    /// der Arbeitskopie. Dateien und Index bleiben, wie sie sind.
    fn gather(&self, wt: &Worktree) -> Result<(), GitError> {
        let repo = Repo::open(&wt.path)?;
        if !repo.conflicted_paths()?.is_empty() || repo.rebasing() {
            return Err(GitError::Git(
                "In der Arbeitskopie ist ein Merge oder Rebase noch nicht abgeschlossen. Bitte den Agenten, ihn zu beenden."
                    .into(),
            ));
        }
        if head_branch(&repo.inner).as_deref() == Some(wt.branch.as_str()) {
            return Ok(());
        }
        let main = self.main()?;
        let head = repo.head_commit()?.map(|c| c.id());
        let (Some(head), Some(old)) = (head, branch_tip(&main, &wt.branch)) else {
            return Err(GitError::BranchNotFound(wt.branch.clone()));
        };
        // Auf einem fremden Branch käme auch dessen Arbeit mit.
        if head != old && !main.graph_descendant_of(head, old)? {
            return Err(GitError::Git(format!(
                "Der Agent ist in der Arbeitskopie auf einen anderen Stand gewechselt. \
                 Bitte ihn, seine Arbeit auf „{}“ zu bringen.",
                wt.branch
            )));
        }
        let branch = format!("refs/heads/{}", wt.branch);
        repo.inner
            .reference(&branch, head, true, "devwerft: Arbeit des Agenten")?;
        Ok(repo.inner.set_head(&branch)?)
    }

    /// Sichert alle offenen Änderungen der Arbeitskopie als einen Commit.
    /// Gibt `None` zurück, wenn es nichts zu sichern gab.
    pub fn commit_worktree(&self, name: &str, message: &str) -> Result<Option<String>, GitError> {
        self.commit_worktree_without(name, message, &Withheld::default())
    }

    /// Wie [`Repo::commit_worktree`], lässt aber Geheimdateien liegen, auch wenn
    /// der Agent sie schon bereitgestellt hat.
    pub fn commit_worktree_without(
        &self,
        name: &str,
        message: &str,
        withheld: &Withheld,
    ) -> Result<Option<String>, GitError> {
        let wt = self.worktree(name)?;
        self.gather(&wt)?;
        let repo = Repo::open(&wt.path)?;
        let (secret, paths): (Vec<&str>, Vec<&str>) = wt
            .changes
            .iter()
            .map(String::as_str)
            .partition(|path| withheld.covers(&wt.path, path));
        if !secret.is_empty() {
            repo.unstage(&secret)?;
        }
        if paths.is_empty() {
            return Ok(None);
        }
        repo.stage(&paths)?;
        repo.commit(message).map(Some)
    }

    /// Führt den Branch der Arbeitskopie in den aktuellen Branch des
    /// Hauptordners zusammen. Bei Konflikten bleibt alles unverändert.
    pub fn merge_worktree(&self, name: &str) -> Result<MergeOutcome, GitError> {
        self.merge_worktree_without(name, &Withheld::default(), &[])
    }

    /// Wie [`Repo::merge_worktree`]. Steht eine Geheimdatei in einem Commit der
    /// Arbeitskopie oder blieben Konfliktzeichen stehen, wird nichts übernommen.
    /// `accepted` hat der Mensch als Absicht bestätigt.
    pub fn merge_worktree_without(
        &self,
        name: &str,
        withheld: &Withheld,
        accepted: &[Leftover],
    ) -> Result<MergeOutcome, GitError> {
        let wt = self.worktree(name)?;
        if wt.changes.iter().any(|c| !withheld.covers(&wt.path, c)) {
            return Err(GitError::Git(
                "Die Arbeitskopie hat noch ungesicherte Änderungen".into(),
            ));
        }
        if !wt.missing {
            self.gather(&wt)?;
        }
        let main = self.main()?;
        if main.head_detached().unwrap_or(false) {
            return Err(GitError::Git(
                "Im Projekt ist kein Branch ausgecheckt. Wechsle zuerst auf einen Branch.".into(),
            ));
        }
        // Sonst käme mit der Arbeit auch alles andere aus ihrem Basis-Branch mit.
        if let (Some(base), Some(current)) = (&wt.base, head_branch(&main))
            && *base != current
        {
            return Err(GitError::Git(format!(
                "Diese Arbeit gehört zu „{base}“, im Projekt ist aber „{current}“ aktiv. \
                 Wechsle dort zuerst auf „{base}“."
            )));
        }
        let files = self.committed_secrets(&wt, withheld)?;
        if !files.is_empty() {
            return Ok(MergeOutcome::Secrets { files });
        }
        let main_repo = Repo::from(self.main()?);
        main_repo.require_clean_operation()?;
        let ours = main.head()?.peel_to_commit()?;
        let theirs_id = branch_tip(&main, &wt.branch)
            .ok_or_else(|| GitError::BranchNotFound(wt.branch.clone()))?;
        let theirs = main.find_commit(theirs_id)?;

        if ours.id() == theirs.id() || main.graph_descendant_of(ours.id(), theirs.id())? {
            return Ok(MergeOutcome::UpToDate);
        }
        // Erst was der Agent klären muss, dann was im Projekt im Weg liegt.
        let copy = (!wt.missing).then(|| Repo::open(&wt.path)).transpose()?;
        let found = copy
            .as_ref()
            .unwrap_or(&main_repo)
            .leftovers_between(ours.id(), theirs.id())?;
        let found = Leftover::open(found, accepted);
        if !found.is_empty() {
            return Ok(MergeOutcome::Markers { found });
        }
        let files = changed_between(&main, &ours, &theirs)?;
        // Neue Dateien stören nur, wenn die Arbeit dieselben mitbringt.
        let in_the_way = |c: &FileChange| {
            c.staged.is_some()
                || c.unstaged != Some(ChangeKind::Untracked)
                || files.contains(&c.path)
        };
        let unsaved: Vec<String> = main_repo
            .status()?
            .into_iter()
            .filter(in_the_way)
            .map(|c| c.path)
            .collect();
        if !unsaved.is_empty() {
            return Ok(MergeOutcome::Unsaved {
                files: unsaved,
                rewound: false,
            });
        }

        if main_repo.has_git() {
            return main_repo.merge_branch(&wt, files);
        }
        main_repo.require_committable()?;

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

    /// Merge über das installierte Git, mit Hooks und Signatur. Geht etwas
    /// schief, ist der Hauptordner danach wieder wie zuvor.
    fn merge_branch(&self, wt: &Worktree, files: Vec<String>) -> Result<MergeOutcome, GitError> {
        check_ref_arg(&wt.branch)?;
        let message = format!(
            "Merge: {}\n\nBranch {} zusammengeführt.",
            wt.task, wt.branch
        );
        let result = self.git(
            &[
                "merge",
                "--quiet",
                "--ff",
                "--no-commit",
                "--no-edit",
                "-m",
                &message,
                "--end-of-options",
                &wt.branch,
            ],
            None,
        );
        let merging = self.inner.state() == RepositoryState::Merge;
        let outcome = match result {
            Ok(_) if merging => self.commit_merge().map(|commit| MergeOutcome::Merged {
                commit,
                files,
                fast_forward: false,
            }),
            Ok(_) => Ok(MergeOutcome::Merged {
                commit: self
                    .head_commit()?
                    .map(|c| c.id().to_string())
                    .unwrap_or_default(),
                files,
                fast_forward: true,
            }),
            Err(out) => match self.conflicted_paths()? {
                paths if paths.is_empty() => Err(command_error(out)),
                files => Ok(MergeOutcome::Conflicts { files }),
            },
        };
        if merging && !matches!(outcome, Ok(MergeOutcome::Merged { .. })) {
            self.git(&["merge", "--abort"], None)
                .map_err(command_error)?;
        }
        outcome
    }

    /// Bringt diese Arbeitskopie auf den letzten Commit von `branch`. Alles
    /// Ungesicherte ist danach weg, Ignoriertes wie `node_modules` bleibt.
    pub(crate) fn rewind(&self, branch: &str) -> Result<(), GitError> {
        self.clear_abandoned_locks()?;
        self.git(&["reset", "--hard", "--quiet"], None)
            .map_err(command_error)?;
        self.return_to(branch)?;
        self.git(&["clean", "-ffdq"], None)
            .map(drop)
            .map_err(command_error)
    }

    /// Checkt `branch` aus. Änderungen an verwalteten Dateien gehen verloren.
    pub(crate) fn return_to(&self, branch: &str) -> Result<(), GitError> {
        check_ref_arg(branch)?;
        self.git(
            &[
                "checkout",
                "--quiet",
                "--force",
                "--end-of-options",
                branch,
                "--",
            ],
            None,
        )
        .map(drop)
        .map_err(command_error)
    }

    /// Zeigt `commit`, ohne dass ein Branch sich bewegt. Änderungen an
    /// verwalteten Dateien gehen verloren.
    pub(crate) fn visit(&self, commit: &str) -> Result<(), GitError> {
        check_ref_arg(commit)?;
        let args = [
            "checkout",
            "--quiet",
            "--force",
            "--detach",
            "--end-of-options",
            commit,
            "--",
        ];
        self.git(&args, None).map(drop).map_err(command_error)
    }

    /// Setzt den ausgecheckten Branch dieser Arbeitskopie auf `commit`.
    pub(crate) fn start_over_at(&self, commit: &str) -> Result<(), GitError> {
        check_ref_arg(commit)?;
        self.git(
            &["reset", "--hard", "--quiet", "--end-of-options", commit],
            None,
        )
        .map(drop)
        .map_err(command_error)
    }

    /// Enthält der Stand `head` diesen Commit?
    pub(crate) fn has_commit(&self, head: &str, commit: &str) -> bool {
        let id = |name: &str| self.commit_named(name).ok()?.parse::<git2::Oid>().ok();
        match (id(head), id(commit)) {
            (Some(head), Some(old)) => {
                head == old || self.inner.graph_descendant_of(head, old).unwrap_or(false)
            }
            _ => false,
        }
    }

    /// Holt `commit` in den Branch dieser Arbeitskopie. Stoßen sich nur Dateien,
    /// die so heißen wie in `yields`, gilt dort die Fassung aus `commit`. `false`
    /// bei anderen Konflikten, dann ist alles wie vorher.
    pub(crate) fn take_in(&self, commit: &str, yields: &[&str]) -> Result<bool, GitError> {
        check_ref_arg(commit)?;
        let Err(out) = self.git(
            &["merge", "--no-edit", "--quiet", "--end-of-options", commit],
            None,
        ) else {
            return Ok(true);
        };
        let files = self.conflicted_paths()?;
        if files.is_empty() {
            return Err(command_error(out));
        }
        let name = |path: &String| path.rsplit('/').next().unwrap_or_default().to_string();
        if files.iter().all(|f| yields.contains(&name(f).as_str())) {
            for file in &files {
                self.resolve_with_side(file, true)?;
            }
            self.git(&["commit", "--no-edit", "--quiet"], None)
                .map_err(command_error)?;
            return Ok(true);
        }
        self.git(&["merge", "--abort"], None)
            .map_err(command_error)?;
        Ok(false)
    }

    /// Entfernt Arbeitskopie und Ordner. Mit `delete_branch` auch den Branch,
    /// sonst bleibt die Arbeit im Branch erhalten.
    pub fn remove_worktree(&self, name: &str, delete_branch: bool) -> Result<(), GitError> {
        let wt = self.worktree(name)?;
        let main = self.main()?;
        if safe_worktree_dir(&main, &wt)? {
            fs::remove_dir_all(&wt.path).map_err(|e| GitError::Git(e.to_string()))?;
        }
        let handle = main.find_worktree(name)?;
        let mut prune = git2::WorktreePruneOptions::new();
        prune.valid(true).working_tree(true).locked(false);
        handle.prune(Some(&mut prune))?;
        if delete_branch {
            // Vor dem Branch: Sonst räumt libgit2 hier auf und tauscht die Datei aus.
            config::edit(&main, |config| {
                for key in ["description", TASK_KEY, AGENT_KEY, BASE_KEY] {
                    let _ = config.remove(&format!("branch.{}.{key}", wt.branch));
                }
                Ok(())
            })?;
            if let Ok(mut branch) = main.find_branch(&wt.branch, BranchType::Local) {
                branch.delete()?;
            }
        }
        Ok(())
    }

    pub(super) fn main(&self) -> Result<Repository, GitError> {
        let root = self.main_root()?;
        Ok(config::patiently(|| Repository::open(&root))?)
    }
}

fn check_ref_arg(name: &str) -> Result<(), GitError> {
    if name.is_empty() || name.starts_with('-') || name.contains('\0') {
        return Err(GitError::InvalidName(name.to_string()));
    }
    Ok(())
}

/// Prüft vor dem rekursiven Löschen, dass `wt.path` kein Symlink, kein
/// Wurzel-/Projektordner ist und seine `.git`-Datei auf genau diesen
/// Worktree-Eintrag des Hauptrepositorys zeigt.
fn safe_worktree_dir(main: &Repository, wt: &Worktree) -> Result<bool, GitError> {
    let invalid = || GitError::InvalidPath(wt.path.display().to_string());
    let meta = match fs::symlink_metadata(&wt.path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(GitError::Git(err.to_string())),
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(invalid());
    }
    let real_wt = dunce::canonicalize(&wt.path).map_err(|_| invalid())?;
    if real_wt.parent().is_none() {
        return Err(invalid());
    }
    let main_root = main
        .workdir()
        .ok_or_else(|| GitError::Git("Bare-Repositories werden nicht unterstützt".into()))?;
    let real_main = dunce::canonicalize(main_root).map_err(|_| invalid())?;
    if real_main.starts_with(&real_wt) {
        return Err(invalid());
    }
    let dot_git = wt.path.join(".git");
    if !fs::symlink_metadata(&dot_git)
        .map_err(|_| invalid())?
        .is_file()
    {
        return Err(invalid());
    }
    let text = fs::read_to_string(&dot_git).map_err(|_| invalid())?;
    let raw = text.trim().strip_prefix("gitdir:").ok_or_else(invalid)?;
    let real_pointed = dunce::canonicalize(real_wt.join(raw.trim())).map_err(|_| invalid())?;
    let expected = dunce::canonicalize(main.commondir().join("worktrees").join(&wt.name))
        .map_err(|_| invalid())?;
    if real_pointed != expected {
        return Err(invalid());
    }
    Ok(true)
}

/// Branch, bei dem eine Arbeitskopie startet, und der Name hier im Projekt, in
/// den ihre Arbeit zurückfließt.
fn start_branch<'r>(
    repo: &'r Repository,
    name: &str,
) -> Result<(git2::Branch<'r>, String), GitError> {
    if let Ok(branch) = repo.find_branch(name, BranchType::Local) {
        return Ok((branch, name.to_string()));
    }
    let missing = || GitError::BranchNotFound(name.to_string());
    let branch = repo
        .find_branch(name, BranchType::Remote)
        .map_err(|_| missing())?;
    let local = repo
        .remotes()?
        .iter()
        .flatten()
        .find_map(|remote| name.strip_prefix(&format!("{remote}/")))
        .ok_or_else(missing)?
        .to_string();
    Ok((branch, local))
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

pub(super) fn branch_tip(repo: &Repository, branch: &str) -> Option<git2::Oid> {
    repo.find_branch(branch, BranchType::Local)
        .ok()?
        .get()
        .target()
}

pub(super) fn base_tip(repo: &Repository, base: Option<&str>) -> Option<git2::Oid> {
    match base {
        // Den Basis-Branch gibt es vielleicht erst auf dem Server.
        Some(b) => branch_tip(repo, b).or_else(|| {
            repo.remotes().ok()?.iter().flatten().find_map(|remote| {
                repo.find_branch(&format!("{remote}/{b}"), BranchType::Remote)
                    .ok()?
                    .get()
                    .target()
            })
        }),
        None => repo.head().ok()?.target(),
    }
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

    #[test]
    fn lehnt_ungueltige_refs_ab() {
        assert!(super::check_ref_arg("main").is_ok());
        for bad in ["", "-f", "--upload-pack=x", "a\0b"] {
            assert!(
                matches!(
                    super::check_ref_arg(bad),
                    Err(super::GitError::InvalidName(_))
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn safe_worktree_dir_schuetzt_hauptordner_und_fremde_ziele() {
        let dir = tempfile::tempdir().unwrap();
        let wts = tempfile::tempdir().unwrap();
        let main_git = git2::Repository::init(dir.path()).unwrap();
        let sig = git2::Signature::now("Test", "t@example.com").unwrap();
        std::fs::write(dir.path().join("a.txt"), "1\n").unwrap();
        let mut idx = main_git.index().unwrap();
        idx.add_path(std::path::Path::new("a.txt")).unwrap();
        idx.write().unwrap();
        let tree = main_git.find_tree(idx.write_tree().unwrap()).unwrap();
        main_git
            .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
        let repo = super::Repo::open(dir.path()).unwrap();
        let wt = repo.add_worktree(wts.path(), "Test", "claude").unwrap();

        assert!(super::safe_worktree_dir(&main_git, &wt).unwrap());

        let mut main_wt = wt.clone();
        main_wt.path = dir.path().to_path_buf();
        assert!(matches!(
            super::safe_worktree_dir(&main_git, &main_wt),
            Err(super::GitError::InvalidPath(_))
        ));

        let other = tempfile::tempdir().unwrap();
        let mut other_wt = wt.clone();
        other_wt.path = other.path().to_path_buf();
        assert!(matches!(
            super::safe_worktree_dir(&main_git, &other_wt),
            Err(super::GitError::InvalidPath(_))
        ));

        #[cfg(unix)]
        {
            let link_parent = tempfile::tempdir().unwrap();
            let link = link_parent.path().join("symlink-wt");
            std::os::unix::fs::symlink(&wt.path, &link).unwrap();
            let mut sym_wt = wt.clone();
            sym_wt.path = link;
            assert!(matches!(
                super::safe_worktree_dir(&main_git, &sym_wt),
                Err(super::GitError::InvalidPath(_))
            ));
        }
    }
}
