//! Branches aufräumen: zusammengeführte, auf dem Server gelöschte und lange
//! liegen gebliebene Branches finden, sicher löschen und wiederherstellen.

use git2::{BranchType, Oid};

use super::error::GitError;
use super::repo::Repo;
use super::types::{BranchCleanup, CleanupReason, DeletedBranch};

const DAY: i64 = 86_400;

impl Repo {
    /// Basis-Branch des Repositorys: der Standard-Branch des Servers
    /// (`origin/HEAD`), sonst `main` oder `master`, sonst der aktuelle Branch.
    pub fn default_branch(&self) -> Option<String> {
        let from_remote = self
            .inner
            .find_reference("refs/remotes/origin/HEAD")
            .ok()
            .and_then(|r| r.symbolic_target().ok().flatten().map(String::from))
            .and_then(|t| t.strip_prefix("refs/remotes/origin/").map(String::from))
            .filter(|name| self.local_branch_tip(name).is_some());
        from_remote
            .or_else(|| {
                ["main", "master"]
                    .into_iter()
                    .find(|name| self.local_branch_tip(name).is_some())
                    .map(String::from)
            })
            .or_else(|| self.head_branch_name())
    }

    /// Schlägt Branches zum Aufräumen vor. Der aktuelle Branch und `base`
    /// werden nie vorgeschlagen. `now` sind Sekunden seit 1970-01-01 UTC.
    pub fn cleanup_candidates(
        &self,
        base: &str,
        stale_after_days: u32,
        now: i64,
    ) -> Result<Vec<BranchCleanup>, GitError> {
        let base_tip = self
            .local_branch_tip(base)
            .ok_or_else(|| GitError::BranchNotFound(base.to_string()))?;
        let head = self.head_branch_name();
        let stale_before = now - i64::from(stale_after_days) * DAY;

        let mut result = Vec::new();
        for entry in self.inner.branches(Some(BranchType::Local))? {
            let (branch, _) = entry?;
            let Ok(name) = branch.name().map(String::from) else {
                continue;
            };
            if name == base || head.as_deref() == Some(name.as_str()) {
                continue;
            }
            let Some(tip) = branch.get().target() else {
                continue;
            };
            let commit = self.inner.find_commit(tip)?;
            let (unique_commits, _) = self.inner.graph_ahead_behind(tip, base_tip)?;
            let last_commit = commit.time().seconds();

            let reason = if unique_commits == 0 {
                Some(CleanupReason::Merged)
            } else if self.upstream_gone(&name) {
                Some(CleanupReason::Gone)
            } else if last_commit < stale_before {
                Some(CleanupReason::Stale)
            } else {
                None
            };
            if let Some(reason) = reason {
                result.push(BranchCleanup {
                    name,
                    reason,
                    unique_commits,
                    last_commit,
                    summary: commit
                        .summary()
                        .ok()
                        .flatten()
                        .unwrap_or_default()
                        .to_string(),
                });
            }
        }
        result.sort_by(|a, b| (a.reason as u8, &a.name).cmp(&(b.reason as u8, &b.name)));
        Ok(result)
    }

    /// Löscht lokale Branches. Der aktuelle Branch und `base` sind geschützt.
    /// Branches mit Commits, die in `base` fehlen, werden nur mit
    /// `allow_unmerged` gelöscht. Gibt für jeden Branch den letzten Commit zurück.
    pub fn delete_branches(
        &self,
        names: &[&str],
        base: &str,
        allow_unmerged: bool,
    ) -> Result<Vec<DeletedBranch>, GitError> {
        let base_tip = self
            .local_branch_tip(base)
            .ok_or_else(|| GitError::BranchNotFound(base.to_string()))?;
        let head = self.head_branch_name();

        // Erst alles prüfen, dann löschen: entweder alle oder keiner.
        let mut planned = Vec::new();
        for name in names {
            if *name == base || head.as_deref() == Some(*name) {
                return Err(GitError::Protected(name.to_string()));
            }
            let branch = self
                .inner
                .find_branch(name, BranchType::Local)
                .map_err(|_| GitError::BranchNotFound(name.to_string()))?;
            let tip = branch
                .get()
                .target()
                .ok_or_else(|| GitError::BranchNotFound(name.to_string()))?;
            let (unique, _) = self.inner.graph_ahead_behind(tip, base_tip)?;
            if unique > 0 && !allow_unmerged {
                return Err(GitError::Unmerged(name.to_string()));
            }
            planned.push((branch, name.to_string(), tip));
        }

        let mut deleted = Vec::new();
        for (mut branch, name, tip) in planned {
            let upstream = self.upstream_config(&name);
            branch.delete()?;
            deleted.push(DeletedBranch {
                name,
                tip: tip.to_string(),
                upstream,
            });
        }
        Ok(deleted)
    }

    /// Legt gelöschte Branches wieder an. Bestehende Branches bleiben unberührt.
    pub fn restore_branches(&self, branches: &[DeletedBranch]) -> Result<(), GitError> {
        for entry in branches {
            if self.local_branch_tip(&entry.name).is_some() {
                continue;
            }
            let oid = Oid::from_str(&entry.tip)
                .map_err(|_| GitError::Git(format!("Ungültige Commit-ID: {}", entry.tip)))?;
            let commit = self.inner.find_commit(oid)?;
            self.inner.branch(&entry.name, &commit, false)?;
            if let Some((remote, merge)) = &entry.upstream {
                super::config::edit(&self.inner, |config| {
                    config.set_str(&format!("branch.{}.remote", entry.name), remote)?;
                    config.set_str(&format!("branch.{}.merge", entry.name), merge)
                })?;
            }
        }
        Ok(())
    }

    /// Verwirft alle Änderungen an versionierten Dateien, wechselt zurück auf
    /// `back_to` und löscht `branch`. Für fehlgeschlagene automatische Pflege.
    pub fn abandon_branch(&self, branch: &str, back_to: &str) -> Result<(), GitError> {
        let target = self
            .inner
            .find_branch(back_to, BranchType::Local)
            .map_err(|_| GitError::BranchNotFound(back_to.to_string()))?;
        let refname = target
            .get()
            .name()
            .map_err(|_| GitError::InvalidName(back_to.to_string()))?
            .to_string();
        let tree = target.get().peel_to_tree()?;
        let mut checkout = git2::build::CheckoutBuilder::new();
        checkout.force();
        self.inner
            .checkout_tree(tree.as_object(), Some(&mut checkout))?;
        self.inner.set_head(&refname)?;
        if back_to != branch
            && let Ok(mut doomed) = self.inner.find_branch(branch, BranchType::Local)
        {
            doomed.delete()?;
        }
        Ok(())
    }

    fn local_branch_tip(&self, name: &str) -> Option<Oid> {
        self.inner
            .find_branch(name, BranchType::Local)
            .ok()?
            .get()
            .target()
    }

    fn upstream_config(&self, name: &str) -> Option<(String, String)> {
        let config = self.inner.config().ok()?.snapshot().ok()?;
        let remote = config.get_string(&format!("branch.{name}.remote")).ok()?;
        let merge = config.get_string(&format!("branch.{name}.merge")).ok()?;
        Some((remote, merge))
    }

    /// Ein Upstream ist eingetragen, der Branch auf dem Server existiert aber nicht mehr.
    fn upstream_gone(&self, name: &str) -> bool {
        let refname = format!("refs/heads/{name}");
        match self.inner.branch_upstream_name(&refname) {
            Ok(upstream) => upstream
                .as_str()
                .is_ok_and(|up| self.inner.find_reference(up).is_err()),
            Err(_) => false,
        }
    }
}
