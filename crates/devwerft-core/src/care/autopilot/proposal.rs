//! Vorschlags-PRs: Abhängigkeits-Updates laufen in einem eigenen Git-Worktree,
//! damit der Arbeitsordner des Nutzers nie angefasst wird, auch wenn er gerade
//! ungesicherte Änderungen hat. Übrig bleibt nur ein Branch mit einem Commit.

use std::path::Path;

use super::mend::{Built, Made, Order};
use super::merge::{Size, step_size};
use crate::care::{
    DepsError, DirRunner, Inspector, Scope, UpdateOutcome, commit_updates_within, detect_projects,
    git_command, scan_packages, steps,
};
use crate::forge::PullRequest;
use crate::git::{GitError, Repo};
use crate::process::HeldOutput;

/// Anfang aller Branches, die der Autopilot für Abhängigkeits-Updates anlegt.
pub const PROPOSAL_PREFIX: &str = "pflege/abhaengigkeiten-";

/// Anfang der Branches, die ein eigenes Update wieder zurücknehmen.
pub const REVERT_PREFIX: &str = "pflege/ruecknahme-";

/// Anfang der Branches, die eine neue Version vorbereiten (ADR-0160).
pub const VERSION_PREFIX: &str = "pflege/version-";

/// Ein fertiger Vorschlags-Branch und wie groß seine Versionssprünge sind.
#[derive(Debug)]
pub struct Prepared {
    pub update: UpdateOutcome,
    pub size: Size,
    pub made: Made,
}

/// Ein noch offener Vorschlag eines früheren Laufs.
pub fn open_proposal(prs: &[PullRequest]) -> Option<&PullRequest> {
    prs.iter().find(|pr| {
        let branch = pr.head.rsplit(':').next().unwrap_or_default();
        branch.starts_with(PROPOSAL_PREFIX)
    })
}

/// Git über die App, nie über den Ausführer der Prüfungen: So bleiben Hooks aus
/// dem Projekt aus (ADR-0045).
pub(super) fn git(dir: &Path, args: &[&str]) -> Result<String, DepsError> {
    let out = git_command(dir, None)
        .args(args)
        .held_output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                DepsError::ToolMissing("git".into())
            } else {
                DepsError::Tool {
                    tool: "git".into(),
                    message: err.to_string(),
                }
            }
        })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(DepsError::Tool {
            tool: "git".into(),
            message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        })
    }
}

/// Legt `branch` auf dem Stand von `origin/<base>` (sonst `<base>`) in einem
/// Worktree unter `scratch` an, aktualisiert dort, was `scope` erlaubt, und
/// committet. Der Worktree wird immer wieder entfernt; ohne Änderungen auch der
/// Branch.
#[allow(clippy::too_many_arguments)]
pub fn prepare_update_proposal<R: DirRunner>(
    root: &Path,
    base: &str,
    branch: &str,
    scratch: &Path,
    runner: &R,
    inspector: &Inspector<'_>,
    scope: &Scope,
) -> Result<Prepared, DepsError> {
    on_new_branch(root, &tip(root, base), branch, scratch, |repo| {
        let start = git(scratch, &["rev-parse", "HEAD"])?;
        let before = scan_packages(scratch);
        let projects = detect_projects(scratch);
        let updated = commit_updates_within(repo, &projects, &[], runner, inspector, scope)?;
        let after = scan_packages(scratch);
        Ok(Prepared {
            size: step_size(&before, &after, &updated.files),
            made: Made {
                start,
                as_of: inspector.now().timestamp(),
                steps: steps(&before.packages, &after.packages),
            },
            update: UpdateOutcome {
                branch: branch.to_string(),
                commit: updated.commit,
                files: updated.files,
                held: updated.held,
                skipped: updated.skipped,
            },
        })
    })
}

/// Baut einen Vorschlag nach `order` noch einmal. Der Commit bleibt ohne Branch
/// im Repository, bis er übertragen ist. `inspector` muss zu `order.as_of`
/// passen.
pub fn rebuild_proposal<R: DirRunner>(
    root: &Path,
    order: &Order,
    scratch: &Path,
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<Option<Built>, DepsError> {
    let branch = format!(
        "{PROPOSAL_PREFIX}neubau-{}",
        scratch
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    let start = &order.start;
    // Die Kennung nennt der Dienst. Sie darf nie als Schalter bei Git ankommen.
    if start.is_empty() || !start.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(DepsError::Git(GitError::InvalidName(start.clone())));
    }
    let made = prepare_update_proposal(
        root,
        start,
        &branch,
        scratch,
        runner,
        inspector,
        &order.scope,
    );
    let made = match made {
        Err(DepsError::NothingToUpdate | DepsError::Waiting(_)) => return Ok(None),
        other => other?,
    };
    discard_branch(root, &branch)?;
    Ok(Some(Built {
        sha: made.update.commit,
        size: made.size,
        steps: made.made.steps,
    }))
}

/// Nimmt `commit` auf einem eigenen Branch zurück, auf dem Stand von `base`.
pub fn prepare_revert(
    root: &Path,
    base: &str,
    branch: &str,
    scratch: &Path,
    commit: &str,
    message: &str,
) -> Result<(), DepsError> {
    on_new_branch(root, &tip(root, base), branch, scratch, |repo| {
        let family = git(scratch, &["rev-list", "--parents", "-n", "1", commit, "--"])?;
        let mut args = vec!["revert", "--no-commit"];
        if family.split_whitespace().count() > 2 {
            args.extend(["-m", "1"]);
        }
        args.push(commit);
        git(scratch, &args)?;
        repo.commit(message)?;
        Ok(())
    })
}

/// `origin/<base>`, wenn es das gibt, sonst `<base>`.
fn tip(root: &Path, base: &str) -> String {
    let remote_base = format!("refs/remotes/origin/{base}");
    if git(root, &["rev-parse", "--verify", "--quiet", &remote_base]).is_ok() {
        format!("origin/{base}")
    } else {
        base.to_string()
    }
}

/// Arbeitet in einem Worktree auf dem neuen Branch `branch` und räumt ihn
/// danach weg. Scheitert die Arbeit, verschwindet auch der Branch.
pub(super) fn on_new_branch<T>(
    root: &Path,
    start: &str,
    branch: &str,
    scratch: &Path,
    work: impl FnOnce(&Repo) -> Result<T, DepsError>,
) -> Result<T, DepsError> {
    let scratch_arg = scratch.to_string_lossy();
    git(
        root,
        &[
            "worktree",
            "add",
            "--no-track",
            "-b",
            branch,
            &scratch_arg,
            start,
        ],
    )?;

    let result = Repo::open(scratch)
        .map_err(DepsError::from)
        .and_then(|repo| work(&repo));

    let removed = git(root, &["worktree", "remove", "--force", &scratch_arg]);
    if result.is_err() {
        let _ = discard_branch(root, branch);
    }
    let outcome = result?;
    removed?;
    Ok(outcome)
}

/// Löscht den lokalen Vorschlags-Branch, z. B. nachdem er übertragen wurde.
pub fn discard_branch(root: &Path, branch: &str) -> Result<(), DepsError> {
    if ![PROPOSAL_PREFIX, REVERT_PREFIX, VERSION_PREFIX]
        .iter()
        .any(|own| branch.starts_with(own))
    {
        return Err(DepsError::Git(GitError::Git(format!(
            "{branch} ist kein Vorschlags-Branch"
        ))));
    }
    git(root, &["branch", "-D", branch]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::Cooldown;
    use crate::ecc::{CommandOutput, RunError};
    use crate::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse};

    struct NoNet;

    impl HttpClient for NoNet {
        fn send(&self, _: HttpRequest) -> Result<HttpResponse, ForgeError> {
            Err(ForgeError::Network("kein Netz im Test".into()))
        }
    }

    fn inspector() -> Inspector<'static> {
        Inspector::new(&NoNet, Cooldown::default(), chrono::Utc::now())
    }

    /// `cargo update` schreibt nur eine neue Sperrdatei.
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
            &inspector(),
            &Scope::default(),
        )
        .unwrap();
        assert_eq!(out.size, Size::Unclear, "keine Version hat sich geändert");
        assert_eq!(out.update.files, vec!["Cargo.lock".to_string()]);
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

        discard_branch(&root, &branch).unwrap();
        assert!(!repo.branches().unwrap().iter().any(|b| b.name == branch));
    }

    #[test]
    fn ruecknahme_entsteht_auf_eigenem_branch() {
        let (dir, root) = repo_with_cargo();
        let base = head_branch(&root);
        let repo = Repo::open(&root).unwrap();
        // Ein Update als Merge-Commit, danach arbeitet jemand weiter.
        git(&root, &["stash"]).unwrap();
        git(&root, &["switch", "-q", "-c", "update"]).unwrap();
        std::fs::write(root.join("Cargo.lock"), "version = 4\n# neu\n").unwrap();
        repo.stage(&["Cargo.lock"]).unwrap();
        repo.commit("update").unwrap();
        git(&root, &["switch", "-q", &base]).unwrap();
        git(&root, &["merge", "-q", "--no-ff", "-m", "merge", "update"]).unwrap();
        let landed = git(&root, &["rev-parse", "HEAD"]).unwrap();
        std::fs::write(root.join("a.txt"), "weiter").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        repo.commit("weiter").unwrap();

        let branch = format!("{REVERT_PREFIX}1");
        let scratch = dir.path().join("wt");
        prepare_revert(&root, &base, &branch, &scratch, &landed, "revert: x").unwrap();
        assert!(!scratch.exists());
        let show = |file: &str| git(&root, &["show", &format!("{branch}:{file}")]).unwrap();
        assert_eq!(show("Cargo.lock"), "version = 4");
        assert_eq!(show("a.txt"), "weiter");
        assert_eq!(head_branch(&root), base);
        discard_branch(&root, &branch).unwrap();

        // Zweimal zurücknehmen geht nicht, und es bleibt kein Branch liegen.
        git(&root, &["revert", "--no-edit", "-m", "1", &landed]).unwrap();
        assert!(prepare_revert(&root, &base, &branch, &scratch, &landed, "revert: x").is_err());
        assert!(!scratch.exists());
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
            &inspector(),
            &Scope::default(),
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
        assert!(discard_branch(&root, &base).is_err());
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
            sha: None,
        };
        assert!(open_proposal(&[pr("feature/x")]).is_none());
        assert!(
            open_proposal(&[pr("feature/x"), pr("pflege/abhaengigkeiten-2026-12-19")]).is_some()
        );
        assert!(open_proposal(&[pr("dalu:pflege/abhaengigkeiten-1")]).is_some());
    }
}
