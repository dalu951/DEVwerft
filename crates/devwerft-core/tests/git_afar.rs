//! Änderungen ansehen am Handy (ADR-0078).

use std::fs;

use devwerft_core::git::{ChangeKind, ChangedFile, Repo};
use tempfile::TempDir;

fn repo() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    fs::write(dir.path().join("app.txt"), "eins\nzwei\ndrei\n").unwrap();
    repo.stage(&["app.txt"]).unwrap();
    repo.commit("feat: start").unwrap();
    (dir, repo)
}

fn file(repo: &Repo, path: &str) -> ChangedFile {
    let list = repo.changes_from_afar().unwrap();
    list.files.into_iter().find(|f| f.path == path).unwrap()
}

fn shown(repo: &Repo, path: &str, max: usize) -> (Vec<String>, bool) {
    let detail = repo.change_from_afar(&file(repo, path).key, max).unwrap();
    let detail = detail.unwrap();
    let lines = detail.hunks.into_iter().flat_map(|h| h.lines);
    (lines.map(|l| l.text).collect(), detail.cut)
}

#[test]
fn erst_die_liste_dann_eine_datei() {
    let (dir, repo) = repo();
    assert_eq!(repo.changes_from_afar().unwrap().total, 0);
    fs::write(dir.path().join("neu.txt"), "hallo\n").unwrap();
    repo.stage(&["neu.txt"]).unwrap();
    fs::write(dir.path().join("app.txt"), "eins\nZWEI\ndrei\n").unwrap();

    let list = repo.changes_from_afar().unwrap();
    assert_eq!(list.total, 2);
    let app = file(&repo, "app.txt");
    assert_eq!((app.added, app.removed, app.accepted), (1, 1, false));
    assert_eq!(app.change, ChangeKind::Modified);
    assert!(file(&repo, "neu.txt").accepted);

    let (lines, cut) = shown(&repo, "app.txt", 100_000);
    assert!(lines.contains(&"ZWEI".to_string()) && !cut, "{lines:?}");
    assert_eq!(repo.change_from_afar("../../etc", 1_000).unwrap(), None);
}

#[test]
fn zugangsdaten_bleiben_am_rechner() {
    let (dir, repo) = repo();
    let token = format!("ghp_{}", "a".repeat(36));
    let key = format!(
        "vorher\n-----BEGIN {0} KEY-----\nMIIgeheim\n-----END {0} KEY-----\nnachher\n",
        "PRIVATE"
    );
    fs::write(
        dir.path().join("code.js"),
        format!("const t = '{token}';\n"),
    )
    .unwrap();
    fs::write(dir.path().join("notiz.txt"), key).unwrap();
    fs::write(dir.path().join(".env"), "DB_PASS=geheim\n").unwrap();
    fs::write(dir.path().join(".env.example"), "DB_PASS=\n").unwrap();

    assert_eq!(shown(&repo, "code.js", 100_000).0, ["const t = '••••••';"]);
    assert_eq!(
        shown(&repo, "notiz.txt", 100_000).0,
        ["vorher", "••••••", "••••••", "••••••", "nachher"]
    );
    assert!(file(&repo, ".env").withheld);
    assert!(shown(&repo, ".env", 100_000).0.is_empty());
    assert_eq!(shown(&repo, ".env.example", 100_000).0, ["DB_PASS="]);
}

#[test]
fn grosses_wird_gekuerzt_und_sagt_es() {
    let (dir, repo) = repo();
    let many: String = (0..5_000).map(|n| format!("Zeile {n}\n")).collect();
    fs::write(dir.path().join("lang.txt"), many).unwrap();
    fs::write(dir.path().join("breit.txt"), "ä".repeat(5_000)).unwrap();

    let key = file(&repo, "lang.txt").key;
    let detail = repo.change_from_afar(&key, 20_000).unwrap().unwrap();
    assert!(detail.cut && detail.file.added == 5_000);
    assert!(serde_json::to_string(&detail).unwrap().len() < 21_000);
    let (lines, cut) = shown(&repo, "breit.txt", 20_000);
    assert!(!cut && lines[0].chars().count() == 402);
}
