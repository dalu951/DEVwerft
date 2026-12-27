//! Sperrdateien, die nach einem Absturz liegen bleiben. Git hält sie nur für
//! Augenblicke und räumt sie sonst selbst weg.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::error::GitError;
use super::repo::Repo;

/// So alt wird keine Sperre, an der noch jemand arbeitet.
const ABANDONED: Duration = Duration::from_secs(5);

/// Gehört diese Sperre niemandem mehr?
pub(super) fn abandoned(lock: &Path) -> bool {
    fs::metadata(lock)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > ABANDONED))
}

impl Repo {
    /// Räumt in einer Arbeitskopie weg, was ein Absturz an Sperren hinterließ.
    /// Den Projektordner fasst das nie an, dort arbeitet auch der Mensch.
    pub(crate) fn clear_abandoned_locks(&self) -> Result<(), GitError> {
        if !self.inner.is_worktree() {
            return Ok(());
        }
        let mut locks = vec![
            self.inner.path().join("index.lock"),
            self.inner.path().join("HEAD.lock"),
        ];
        if let Some(branch) = self.info()?.head_branch {
            let name = format!("refs/heads/{branch}.lock");
            locks.push(self.inner.commondir().join(name));
        }
        for lock in locks {
            // Vielleicht arbeitet daran noch ein Git, das den Absturz überlebt hat.
            while lock.exists() && !abandoned(&lock) {
                std::thread::sleep(Duration::from_millis(50));
            }
            match fs::remove_file(&lock) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                    return Err(GitError::Git(err.to_string()));
                }
                _ => {}
            }
        }
        Ok(())
    }
}
