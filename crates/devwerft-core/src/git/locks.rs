//! Sperrdateien, die nach einem Absturz liegen bleiben. Git hält sie nur für
//! Augenblicke und räumt sie sonst selbst weg.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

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

/// Wartet höchstens `limit` auf eine Sperrdatei, damit eine `mtime` in der
/// Zukunft keine Endlosschleife auslöst.
fn wait_for_lock(lock: &Path, limit: Duration) {
    let deadline = Instant::now() + limit;
    // Vielleicht arbeitet daran noch ein Git, das den Absturz überlebt hat.
    while lock.exists() && !abandoned(lock) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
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
            wait_for_lock(&lock, ABANDONED);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn zukunfts_mtime_laeuft_in_zeitgrenze_aus() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("index.lock");
        let file = fs::File::create(&lock).unwrap();
        file.set_modified(SystemTime::now() + Duration::from_secs(3600))
            .unwrap();
        assert!(!abandoned(&lock));

        let started = Instant::now();
        wait_for_lock(&lock, Duration::from_millis(120));
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
