//! Hooks laufen abgeschottet, der Commit selbst nicht. Eigene Testdatei, weil
//! der Schutz für den ganzen Prozess gilt.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use devwerft_core::git::{GitError, Repo};
use devwerft_core::sandbox::{self, Level, ProjectSandbox, Sandbox};

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git").current_dir(dir).args(args).output();
    let out = out.unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn hook(file: &Path, body: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn hooks_sehen_nur_das_projekt() {
    let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let dir = tempfile::tempdir_in(target).unwrap();
    let base = dir.path().canonicalize().unwrap();
    let home = base.join("home");
    let project = home.join("proj");
    fs::create_dir_all(&project).unwrap();
    fs::write(home.join("fremd.txt"), "GEHEIM").unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgSign", "false"),
        ("core.hooksPath", ".husky"),
    ] {
        git(&project, &["config", key, value]);
    }
    let place = Sandbox {
        home: home.clone(),
        settings: base.join("sandbox.json"),
        cache: base.join("cache"),
    };
    sandbox::configure(place.clone());
    if sandbox::detect() == Level::Limited {
        return;
    }
    let repo = Repo::open(&project).unwrap();
    let commit = |text: &str| {
        fs::write(project.join("a.txt"), text).unwrap();
        repo.stage(&["a.txt"]).unwrap();
        repo.commit("feat: a")
    };

    // Im Projekt darf ein Hook arbeiten, draußen sieht und ändert er nichts.
    hook(
        &project.join(".husky/pre-commit"),
        "echo gut > b.txt && git add b.txt\n\
         cat ../fremd.txt > c.txt 2>/dev/null\n\
         echo boese > ../fremd.txt\n\
         exit 0",
    );
    commit("1").unwrap();
    assert_eq!(
        fs::read_to_string(home.join("fremd.txt")).unwrap(),
        "GEHEIM"
    );
    assert_eq!(fs::read_to_string(project.join("c.txt")).unwrap(), "");
    git(&project, &["cat-file", "-e", "HEAD:b.txt"]);

    // Auch in einer Arbeitskopie außerhalb des Benutzerordners (Autopilot).
    let scratch = tempfile::tempdir().unwrap();
    let wt = repo.add_worktree(scratch.path(), "Neu", "claude").unwrap();
    fs::write(wt.path.join("d.txt"), "d").unwrap();
    hook(
        &wt.path.join(".husky/pre-commit"),
        "git diff --cached --name-only > gesehen.txt; git add gesehen.txt",
    );
    repo.commit_worktree(&wt.name, "feat: d").unwrap().unwrap();
    git(&wt.path, &["cat-file", "-e", "HEAD:gesehen.txt"]);
    assert!(
        fs::read_to_string(wt.path.join("gesehen.txt"))
            .unwrap()
            .contains("d.txt")
    );

    // Eigene Hooks des Nutzers außerhalb des Projekts gelten weiter.
    let own = home.join("meine-hooks");
    hook(&own.join("pre-commit"), "echo hausregel; exit 1");
    git(
        &project,
        &["config", "core.hooksPath", own.to_str().unwrap()],
    );
    let err = commit("2").unwrap_err();
    assert!(
        matches!(&err, GitError::Hook { reason, .. } if reason.contains("hausregel")),
        "{err}"
    );

    // Ist der Schutz für das Projekt aus, sieht der Hook wieder alles.
    hook(&own.join("pre-commit"), "cat ../fremd.txt; exit 1");
    assert!(!commit("3").unwrap_err().to_string().contains("GEHEIM"));
    let off = ProjectSandbox {
        enabled: false,
        net: Default::default(),
        folders: vec![],
    };
    place.store().save(&project, &off).unwrap();
    assert!(commit("4").unwrap_err().to_string().contains("GEHEIM"));
}
