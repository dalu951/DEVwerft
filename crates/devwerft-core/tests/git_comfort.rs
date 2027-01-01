//! Tests für Git-Komfort: Commit-Details, Verwerfen, Amend, Stash und Konflikt-Auftrag (ADR-0033).

use std::fs;
use std::path::Path;
use std::process::Command;

use devwerft_core::git::{
    ChangeKind, GitError, Operation, Repo, conflict_agent_brief, stash_apply, stash_drop,
    stash_list, stash_pop, stash_save,
};

#[path = "common/lines.rs"]
mod lines;
use lines::text;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Tester")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Tester")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn init_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Tester", "test@example.com").unwrap();
    fs::write(dir.path().join("a.txt"), "zeile 1\nzeile 2\n").unwrap();
    repo.stage(&["a.txt"]).unwrap();
    repo.commit("feat: initial").unwrap();
    dir
}

#[test]
fn commit_detail_liefert_root_und_folge_commit() {
    let dir = init_repo();
    let repo = Repo::open(dir.path()).unwrap();
    let root_sha = repo.log(1).unwrap()[0].id.clone();

    let root = repo.commit_detail(&root_sha).unwrap();
    assert_eq!(root.summary, "feat: initial");
    assert_eq!(root.author, "Tester");
    assert_eq!(root.files.len(), 1);
    assert_eq!(root.files[0].path, "a.txt");
    assert_eq!(root.files[0].kind, ChangeKind::Added);
    assert_eq!(root.files[0].additions, 2);
    assert!(root.diff.contains("+zeile 1"));
    assert!(!root.truncated);

    fs::write(dir.path().join("a.txt"), "zeile 1\nzeile neu\n").unwrap();
    fs::write(dir.path().join("b.txt"), "hallo\n").unwrap();
    repo.stage(&["a.txt", "b.txt"]).unwrap();
    let next_sha = repo.commit("feat: second\n\nDetails im Text").unwrap();

    let next = repo.commit_detail(&next_sha).unwrap();
    assert_eq!(next.body, "Details im Text");
    assert_eq!(next.files.len(), 2);
    assert!(next.diff.contains("-zeile 2"));
    assert!(next.diff.contains("+zeile neu"));
    assert!(repo.commit_detail("nicht-hex").is_err());
}

#[test]
fn discard_file_stellt_wieder_her_loescht_ungetrackte_und_blockt_traversal() {
    let dir = init_repo();
    let repo = Repo::open(dir.path()).unwrap();

    fs::write(dir.path().join("a.txt"), "kaputt\n").unwrap();
    fs::write(dir.path().join("temp.txt"), "weg\n").unwrap();

    repo.discard_file("a.txt").unwrap();
    assert_eq!(text(dir.path().join("a.txt")), "zeile 1\nzeile 2\n");

    repo.discard_file("temp.txt").unwrap();
    assert!(!dir.path().join("temp.txt").exists());

    assert!(matches!(
        repo.discard_file("../secret"),
        Err(GitError::InvalidPath(_))
    ));
    assert!(matches!(
        repo.discard_file(".git/config"),
        Err(GitError::InvalidPath(_))
    ));
    assert!(matches!(
        repo.discard_file(".GIT/config"),
        Err(GitError::InvalidPath(_))
    ));
    assert!(matches!(
        repo.discard_file("sub/.Git/HEAD"),
        Err(GitError::InvalidPath(_))
    ));
    #[cfg(unix)]
    {
        let outside = tempfile::TempDir::new().unwrap();
        let victim = outside.path().join("behalten.txt");
        fs::write(&victim, "sicher").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("ausbruch")).unwrap();
        assert!(matches!(
            repo.discard_file("ausbruch/behalten.txt"),
            Err(GitError::InvalidPath(_))
        ));
        assert_eq!(text(&victim), "sicher");
    }
}

#[test]
fn commit_amend_aktualisiert_letzten_commit() {
    let dir = init_repo();
    let repo = Repo::open(dir.path()).unwrap();
    let before = repo.log(5).unwrap();
    assert_eq!(before.len(), 1);

    fs::write(dir.path().join("a.txt"), "zeile 1\nzeile 2\nzeile 3\n").unwrap();
    repo.stage(&["a.txt"]).unwrap();
    let amended_id = repo.commit_amend("feat: initial verbessert").unwrap();

    let after = repo.log(5).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, amended_id);
    assert_ne!(after[0].id, before[0].id);
    assert_eq!(after[0].summary, "feat: initial verbessert");

    assert!(matches!(
        repo.commit_amend("   "),
        Err(GitError::EmptyMessage)
    ));
}

#[test]
fn stash_save_list_apply_pop_und_drop() {
    let dir = init_repo();
    fs::write(dir.path().join("a.txt"), "geaendert\n").unwrap();
    fs::write(dir.path().join("neu.txt"), "ungetrackt\n").unwrap();

    stash_save(dir.path(), Some("WIP suche"), true).unwrap();
    assert_eq!(text(dir.path().join("a.txt")), "zeile 1\nzeile 2\n");
    assert!(!dir.path().join("neu.txt").exists());

    let list = stash_list(dir.path()).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].index, 0);
    assert!(list[0].message.contains("WIP suche"));

    stash_apply(dir.path(), 0).unwrap();
    assert_eq!(text(dir.path().join("a.txt")), "geaendert\n");
    assert!(dir.path().join("neu.txt").exists());
    assert_eq!(stash_list(dir.path()).unwrap().len(), 1);

    stash_drop(dir.path(), 0).unwrap();
    assert!(stash_list(dir.path()).unwrap().is_empty());

    // Pop stellt wieder her und entfernt den Eintrag.
    stash_save(dir.path(), Some("--kein-flag"), true).unwrap();
    stash_pop(dir.path(), 0).unwrap();
    assert!(stash_list(dir.path()).unwrap().is_empty());
    assert!(dir.path().join("neu.txt").exists());
    git(dir.path(), &["status", "--short"]);
}

#[test]
fn conflict_agent_brief_nennt_vorgang_und_dateien() {
    let brief = conflict_agent_brief(&["src/a.rs".into(), "src/b.rs".into()], Operation::Rebase);
    assert!(brief.contains("Rebase"));
    assert!(brief.contains("- src/a.rs"));
    assert!(brief.contains("- src/b.rs"));
    assert!(brief.contains("git push"));
}
