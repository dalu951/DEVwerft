//! Dieselbe Sekunde, dieselbe Größe (ADR-0100): Git vergleicht Zeiten nur auf
//! die Sekunde genau. Was die App in den Index schreibt, darf ihm eine solche
//! Änderung nicht verbergen, sonst fehlt sie im Commit.

use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use devwerft_core::git::{Repo, ReviewSide, Withheld};
use tempfile::TempDir;

const LINES: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn set_time(file: &Path, time: SystemTime) {
    let file = File::options().write(true).open(file).unwrap();
    file.set_modified(time).unwrap();
}

fn project() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test", "test@example.org").unwrap();
    // Den Zeitpunkt der letzten Änderung am Eintrag kann ein Test nicht stellen.
    git(dir.path(), &["config", "core.trustctime", "false"]);
    git(dir.path(), &["config", "core.autocrlf", "false"]);
    fs::write(dir.path().join("lock.json"), "18.3.0").unwrap();
    fs::write(dir.path().join("other.txt"), LINES).unwrap();
    repo.stage(&["lock.json", "other.txt"]).unwrap();
    repo.commit("init").unwrap();
    (dir, repo)
}

/// Ändert `lock.json` in der Sekunde, in der Git sie zuletzt gesehen hat, bei
/// gleicher Größe. Das liegt eine Weile zurück.
fn change_in_same_second(root: &Path) {
    let second = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - 100;
    let at = |tenth: u64| UNIX_EPOCH + Duration::from_millis(second * 1000 + tenth * 100);
    let file = root.join("lock.json");
    set_time(&file, at(1));
    git(root, &["update-index", "-q", "--refresh"]);
    let index = git(root, &["rev-parse", "--git-path", "index"]);
    set_time(&root.join(index.trim()), at(2));
    fs::write(&file, "19.2.0").unwrap();
    set_time(&file, at(5));
}

/// Sichert `lock.json` und verlangt, dass der Commit sie enthält.
fn assert_committed(root: &Path, repo: &Repo) {
    repo.stage(&["lock.json"]).unwrap();
    repo.commit("deps").unwrap();
    assert_eq!(git(root, &["show", "HEAD:lock.json"]), "19.2.0");
    let open = repo.status().unwrap();
    assert!(open.iter().all(|c| c.path != "lock.json"), "{open:?}");
}

fn hunk_id(repo: &Repo, side: ReviewSide, at: usize) -> String {
    let files = repo.review(side).unwrap();
    let file = files.iter().find(|f| f.path == "other.txt").unwrap();
    file.hunks[at].id.clone()
}

#[test]
fn ohne_zutun_der_app_bemerkt_git_die_aenderung() {
    let (dir, repo) = project();
    change_in_same_second(dir.path());
    assert_committed(dir.path(), &repo);
}

#[test]
fn nach_dem_zuruecknehmen_einer_anderen_datei() {
    let (dir, repo) = project();
    edit_other(dir.path());
    repo.stage(&["other.txt"]).unwrap();
    change_in_same_second(dir.path());
    // Wie die App: je Aufruf frisch geöffnet, ohne alten Index im Speicher.
    let repo = Repo::open(dir.path()).unwrap();
    repo.unstage(&["other.txt"]).unwrap();
    assert_eq!(git(dir.path(), &["show", ":other.txt"]), LINES);
    assert_committed(dir.path(), &repo);
}

/// Zwei getrennte Abschnitte in `other.txt`.
fn edit_other(root: &Path) {
    let edited = LINES.replace("2\n3", "zwei\n3").replace("11", "elf");
    fs::write(root.join("other.txt"), edited).unwrap();
}

#[test]
fn nach_dem_annehmen_eines_abschnitts() {
    let (dir, repo) = project();
    let root = dir.path();
    edit_other(root);
    change_in_same_second(root);
    let hunk = hunk_id(&repo, ReviewSide::Open, 1);
    repo.accept_hunk("other.txt", &hunk).unwrap();
    let staged = git(root, &["show", ":other.txt"]);
    assert_eq!(staged, LINES.replace("11", "elf"));
    assert_committed(root, &repo);
}

#[test]
fn nach_dem_zuruecknehmen_eines_abschnitts() {
    let (dir, repo) = project();
    let root = dir.path();
    edit_other(root);
    repo.stage(&["other.txt"]).unwrap();
    change_in_same_second(root);
    let hunk = hunk_id(&repo, ReviewSide::Accepted, 0);
    repo.unaccept_hunk("other.txt", &hunk).unwrap();
    let staged = git(root, &["show", ":other.txt"]);
    assert_eq!(staged, LINES.replace("11", "elf"));
    assert_committed(root, &repo);
}

#[test]
fn nach_dem_ablehnen_eines_abschnitts() {
    let (dir, repo) = project();
    let root = dir.path();
    edit_other(root);
    change_in_same_second(root);
    let hunk = hunk_id(&repo, ReviewSide::Open, 0);
    repo.reject_hunk("other.txt", &hunk).unwrap();
    let left = fs::read_to_string(root.join("other.txt")).unwrap();
    assert_eq!(left, LINES.replace("11", "elf"));
    assert_eq!(git(root, &["show", ":other.txt"]), LINES);
    assert_committed(root, &repo);
}

#[test]
fn nach_einem_commit_einzelner_dateien() {
    let (dir, repo) = project();
    change_in_same_second(dir.path());
    fs::write(dir.path().join("other.txt"), "neu").unwrap();
    repo.commit_only(&["other.txt"], "docs").unwrap().unwrap();
    assert_committed(dir.path(), &repo);
}

/// So blieb die Sperrdatei bei einer Umstellung offen (ADR-0091).
#[test]
fn in_einer_arbeitskopie_mit_zurueckgehaltenen_dateien() {
    let (_dir, repo) = project();
    let copies = TempDir::new().unwrap();
    let copy = repo
        .add_worktree(copies.path(), "react 19", "claude")
        .unwrap();
    fs::write(copy.path.join("agent.md"), "Einrichtung").unwrap();
    change_in_same_second(&copy.path);
    let withheld = Withheld::default().and(&["agent.md".to_string()]);
    repo.commit_worktree_without(&copy.name, "deps", &withheld)
        .unwrap()
        .unwrap();
    assert_eq!(git(&copy.path, &["show", "HEAD:lock.json"]), "19.2.0");
    let open = repo.worktree(&copy.name).unwrap().changes;
    assert_eq!(open, ["agent.md"]);
}
