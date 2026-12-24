//! Der Stand, den der Autopilot prüft (ADR-0084): Erst holt er das Neueste vom
//! Dienst. Fehlt dem Arbeitsordner davon etwas, prüft er eine eigene Kopie des
//! Basis-Branches. Der Arbeitsordner selbst bleibt, wie er ist.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::findings::{Finding, Level};
use super::proposal::git;
use crate::care::GitAuth;
use crate::git::Repo;

const REMOTE: &str = "origin";
/// So lange darf das Holen höchstens dauern.
const LIMIT: Duration = Duration::from_secs(3 * 60);

pub struct Latest {
    root: PathBuf,
    copy: Option<PathBuf>,
    /// Warum womöglich nicht der neueste Stand geprüft wird.
    pub finding: Option<Finding>,
}

impl Latest {
    /// Holt `origin` und legt bei Bedarf unter `scratch` eine Kopie von
    /// `origin/<base>` an. Klappt etwas nicht, gilt der Arbeitsordner.
    pub fn fetch(
        repo: &Repo,
        root: &Path,
        base: Option<&str>,
        auth: Option<&GitAuth>,
        scratch: &Path,
    ) -> Self {
        let mut latest = Self {
            root: root.to_path_buf(),
            copy: None,
            finding: None,
        };
        if repo.remote_url(REMOTE).is_none() {
            return latest;
        }
        if let Err(err) = repo.fetch_unattended(REMOTE, auth, LIMIT) {
            latest.finding = Some(stale(&err.to_string()));
        }
        // Auch ohne Netz kann ein früheres Holen Neueres gebracht haben.
        let Some(base) = base else { return latest };
        let remote_base = format!("refs/remotes/{REMOTE}/{base}");
        let missing = git(
            root,
            &["rev-list", "--count", &remote_base, "--not", "HEAD", "--"],
        );
        if missing.is_ok_and(|count| count != "0") {
            let copy = scratch.to_string_lossy();
            match git(root, &["worktree", "add", "--detach", &copy, &remote_base]) {
                Ok(_) => {
                    latest.root = scratch.to_path_buf();
                    latest.copy = Some(root.to_path_buf());
                }
                Err(err) => latest.finding = Some(stale(&err.to_string())),
            }
        }
        latest
    }

    /// Wo geprüft wird: der Arbeitsordner oder die Kopie.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for Latest {
    fn drop(&mut self) {
        if let Some(home) = &self.copy {
            let copy = self.root.to_string_lossy();
            let _ = git(home, &["worktree", "remove", "--force", &copy]);
        }
    }
}

fn stale(reason: &str) -> Finding {
    Finding::new(
        "git",
        Level::Info,
        "git:nicht-geholt".into(),
        format!("Neuester Stand nicht geholt, geprüft wurde der auf diesem Rechner: {reason}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(repo: &Repo, root: &Path, file: &str, text: &str) {
        std::fs::write(root.join(file), text).unwrap();
        repo.stage(&[file]).unwrap();
        repo.commit(&format!("feat: {file}")).unwrap();
    }

    /// Ein Dienst mit einem Commit und ein Klon davon.
    fn cloned() -> (tempfile::TempDir, Repo, PathBuf, Repo, PathBuf, String) {
        let dir = tempfile::tempdir().unwrap();
        let home = dunce::canonicalize(dir.path()).unwrap();
        let (server, clone) = (home.join("dienst"), home.join("klon"));
        std::fs::create_dir_all(&server).unwrap();
        let there = Repo::init(&server).unwrap();
        there.set_identity("Test", "test@example.com").unwrap();
        commit(&there, &server, "a.txt", "alt");
        let base = there.info().unwrap().head_branch.unwrap();
        let url = server.to_string_lossy();
        git(&home, &["clone", "--quiet", &url, "klon"]).unwrap();
        let here = Repo::open(&clone).unwrap();
        here.set_identity("Test", "test@example.com").unwrap();
        (dir, there, server, here, clone, base)
    }

    #[test]
    fn prueft_neueres_vom_dienst_in_einer_kopie() {
        let (dir, there, server, here, clone, base) = cloned();
        commit(&there, &server, "a.txt", "neu");
        commit(&here, &clone, "eigenes.txt", "x");
        let scratch = dir.path().join("kopie");
        {
            let latest = Latest::fetch(&here, &clone, Some(&base), None, &scratch);
            assert!(latest.finding.is_none(), "{:?}", latest.finding);
            assert_eq!(latest.root(), scratch);
            let read = |root: &Path| std::fs::read_to_string(root.join("a.txt")).unwrap();
            assert_eq!(read(latest.root()), "neu");
            assert_eq!(read(&clone), "alt");
        }
        assert!(!scratch.exists(), "die Kopie verschwindet");
    }

    #[test]
    fn eigene_commits_obendrauf_werden_im_arbeitsordner_geprueft() {
        let (dir, _there, _server, here, clone, base) = cloned();
        commit(&here, &clone, "eigenes.txt", "x");
        let latest = Latest::fetch(&here, &clone, Some(&base), None, &dir.path().join("k"));
        assert_eq!(latest.root(), clone);
        assert!(latest.finding.is_none());
    }

    #[test]
    fn ohne_dienst_bleibt_ein_hinweis_und_der_alte_stand() {
        let (dir, _there, server, here, clone, base) = cloned();
        std::fs::rename(&server, dir.path().join("weg")).unwrap();
        let latest = Latest::fetch(&here, &clone, Some(&base), None, &dir.path().join("k"));
        assert_eq!(latest.root(), clone);
        let finding = latest.finding.as_ref().unwrap();
        assert_eq!((finding.area.as_str(), finding.level), ("git", Level::Info));

        let alone = dir.path().join("allein");
        std::fs::create_dir(&alone).unwrap();
        let repo = Repo::init(&alone).unwrap();
        let latest = Latest::fetch(&repo, &alone, None, None, &dir.path().join("k"));
        assert!(latest.finding.is_none());
    }
}
