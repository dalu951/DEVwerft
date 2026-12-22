//! Vorschlags-PRs: Abhängigkeits-Updates laufen in einem eigenen Git-Worktree,
//! damit der Arbeitsordner des Nutzers nie angefasst wird, auch wenn er gerade
//! ungesicherte Änderungen hat. Übrig bleibt nur ein Branch mit einem Commit.

use std::path::Path;

use crate::care::{DepsError, DirRunner, UpdateOutcome, commit_updates, detect_projects};
use crate::ecc::RunError;
use crate::forge::PullRequest;
use crate::git::{GitError, Repo};

/// Anfang aller Branches, die der Autopilot für Abhängigkeits-Updates anlegt.
pub const PROPOSAL_PREFIX: &str = "pflege/abhaengigkeiten-";

/// Ein noch offener Vorschlag eines früheren Laufs.
pub fn open_proposal(prs: &[PullRequest]) -> Option<&PullRequest> {
    prs.iter().find(|pr| {
        let branch = pr.head.rsplit(':').next().unwrap_or_default();
        branch.starts_with(PROPOSAL_PREFIX)
    })
}

fn git<R: DirRunner>(runner: &R, dir: &Path, args: &[&str]) -> Result<String, DepsError> {
    let out = runner.run_in(dir, "git", args).map_err(|err| match err {
        RunError::NotFound(_) => DepsError::ToolMissing("git".into()),
        RunError::Io(message) => DepsError::Tool {
            tool: "git".into(),
            message,
        },
    })?;
    if out.success {
        Ok(out.stdout.trim().to_string())
    } else {
        Err(DepsError::Tool {
            tool: "git".into(),
            message: out.stderr.trim().to_string(),
        })
    }
}

/// Legt `branch` auf dem Stand von `origin/<base>` (sonst `<base>`) in einem
/// Worktree unter `scratch` an, aktualisiert dort die Abhängigkeiten und
/// committet. Der Worktree wird immer wieder entfernt; ohne Änderungen auch der
/// Branch.
pub fn prepare_update_proposal<R: DirRunner>(
    root: &Path,
    base: &str,
    branch: &str,
    scratch: &Path,
    runner: &R,
) -> Result<UpdateOutcome, DepsError> {
    let remote_base = format!("refs/remotes/origin/{base}");
    let start = if git(
        runner,
        root,
        &["rev-parse", "--verify", "--quiet", &remote_base],
    )
    .is_ok()
    {
        format!("origin/{base}")
    } else {
        base.to_string()
    };
    let scratch_arg = scratch.to_string_lossy();
    git(
        runner,
        root,
        &[
            "worktree",
            "add",
            "--no-track",
            "-b",
            branch,
            &scratch_arg,
            &start,
        ],
    )?;

    let result = (|| {
        let repo = Repo::open(scratch)?;
        let (commit, files) = commit_updates(&repo, &detect_projects(scratch), &[], runner)?;
        Ok::<_, DepsError>(UpdateOutcome {
            branch: branch.to_string(),
            commit,
            files,
        })
    })();

    let removed = git(
        runner,
        root,
        &["worktree", "remove", "--force", &scratch_arg],
    );
    if result.is_err() {
        let _ = discard_branch(root, branch, runner);
    }
    let outcome = result?;
    removed?;
    Ok(outcome)
}

/// Löscht den lokalen Vorschlags-Branch, z. B. nachdem er übertragen wurde.
pub fn discard_branch<R: DirRunner>(
    root: &Path,
    branch: &str,
    runner: &R,
) -> Result<(), DepsError> {
    if !branch.starts_with(PROPOSAL_PREFIX) {
        return Err(DepsError::Git(GitError::Git(format!(
            "{branch} ist kein Vorschlags-Branch"
        ))));
    }
    git(runner, root, &["branch", "-D", branch]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::SystemDirRunner;
    use crate::ecc::CommandOutput;

    /// Echtes git, aber `cargo update` schreibt nur eine neue Sperrdatei.
    struct FakeCargo {
        changes: bool,
    }

    impl DirRunner for FakeCargo {
        fn run_in(
            &self,
            dir: &Path,
            program: &str,
            args: &[&str],
        ) -> Result<CommandOutput, RunError> {
            if program == "git" {
                return SystemDirRunner.run_in(dir, program, args);
            }
            assert_eq!((program, args), ("cargo", &["update"][..]));
            if self.changes {
                std::fs::write(dir.join("Cargo.lock"), "version = 4\n# neu\n").unwrap();
            }
            Ok(CommandOutput {
                success: true,
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    fn repo_with_cargo() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        let repo = Repo::init(&root).unwrap();
        repo.set_identity("Test", "test@example.com").unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        std::fs::write(root.join("Cargo.lock"), "version = 4\n").unwrap();
        repo.stage(&["Cargo.toml", "Cargo.lock"]).unwrap();
        repo.commit("start").unwrap();
        // Ungesicherte Änderung im Arbeitsordner: darf nicht stören und bleibt.
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"y\"\n").unwrap();
        (dir, root)
    }

    fn head_branch(root: &Path) -> String {
        Repo::open(root)
            .unwrap()
            .info()
            .unwrap()
            .head_branch
            .unwrap()
    }

    #[test]
    fn vorschlag_entsteht_im_worktree_und_laesst_den_ordner_in_ruhe() {
        let (dir, root) = repo_with_cargo();
        let base = head_branch(&root);
        let branch = format!("{PROPOSAL_PREFIX}2026-12-19");
        let scratch = dir.path().join("wt");
        let out = prepare_update_proposal(
            &root,
            &base,
            &branch,
            &scratch,
            &FakeCargo { changes: true },
        )
        .unwrap();
        assert_eq!(out.files, vec!["Cargo.lock".to_string()]);
        assert!(!scratch.exists(), "Worktree wird entfernt");
        // Arbeitsordner unverändert: gleicher Branch, eigene Änderung noch da.
        assert_eq!(head_branch(&root), base);
        assert!(
            std::fs::read_to_string(root.join("Cargo.toml"))
                .unwrap()
                .contains("\"y\"")
        );
        assert_eq!(
            std::fs::read_to_string(root.join("Cargo.lock")).unwrap(),
            "version = 4\n"
        );
        let repo = Repo::open(&root).unwrap();
        assert!(repo.branches().unwrap().iter().any(|b| b.name == branch));

        discard_branch(&root, &branch, &SystemDirRunner).unwrap();
        assert!(!repo.branches().unwrap().iter().any(|b| b.name == branch));
    }

    #[test]
    fn ohne_aenderungen_bleibt_nichts_zurueck() {
        let (dir, root) = repo_with_cargo();
        let base = head_branch(&root);
        let branch = format!("{PROPOSAL_PREFIX}leer");
        let err = prepare_update_proposal(
            &root,
            &base,
            &branch,
            &dir.path().join("wt"),
            &FakeCargo { changes: false },
        )
        .unwrap_err();
        assert!(matches!(err, DepsError::NothingToUpdate));
        let repo = Repo::open(&root).unwrap();
        assert!(!repo.branches().unwrap().iter().any(|b| b.name == branch));
    }

    #[test]
    fn nur_vorschlags_branches_werden_geloescht() {
        let (_dir, root) = repo_with_cargo();
        let base = head_branch(&root);
        assert!(discard_branch(&root, &base, &SystemDirRunner).is_err());
    }

    #[test]
    fn offener_vorschlag_wird_erkannt() {
        let pr = |head: &str| PullRequest {
            number: 1,
            title: String::new(),
            state: "open".into(),
            draft: false,
            author: String::new(),
            head: head.into(),
            base: "main".into(),
            html_url: String::new(),
        };
        assert!(open_proposal(&[pr("feature/x")]).is_none());
        assert!(
            open_proposal(&[pr("feature/x"), pr("pflege/abhaengigkeiten-2026-12-19")]).is_some()
        );
        assert!(open_proposal(&[pr("dalu:pflege/abhaengigkeiten-1")]).is_some());
    }
}
