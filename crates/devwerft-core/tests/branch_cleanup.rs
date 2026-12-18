//! Verhaltenstests für das Aufräumen von Branches.

use std::fs;
use std::path::Path;

use devwerft_core::git::{CleanupReason, GitError, Repo};
use tempfile::TempDir;

const TAG: i64 = 86_400;

fn schreibe(dir: &Path, name: &str, inhalt: &str) {
    fs::write(dir.join(name), inhalt).unwrap();
}

/// Repository mit `main` und einem ersten Commit.
fn repo() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let raw = git2::Repository::init(dir.path()).unwrap();
    raw.set_head("refs/heads/main").unwrap();
    let repo = Repo::open(dir.path()).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    schreibe(dir.path(), "README.md", "Hallo\n");
    repo.stage(&["README.md"]).unwrap();
    repo.commit("docs: erster Commit").unwrap();
    (dir, repo)
}

fn commit_auf(repo: &Repo, dir: &Path, branch: &str, datei: &str) {
    repo.switch_branch(branch).unwrap();
    schreibe(dir, datei, datei);
    repo.stage(&[datei]).unwrap();
    repo.commit(&format!("feat: {datei}")).unwrap();
}

fn jetzt() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

#[test]
fn basis_ist_main_wenn_kein_server_bekannt_ist() {
    let (_dir, repo) = repo();
    assert_eq!(repo.default_branch().as_deref(), Some("main"));
}

#[test]
fn zusammengefuehrte_branches_werden_vorgeschlagen() {
    let (dir, repo) = repo();
    repo.create_branch("feat/fertig", false).unwrap();
    repo.create_branch("feat/offen", false).unwrap();
    commit_auf(&repo, dir.path(), "feat/offen", "offen.txt");
    repo.switch_branch("main").unwrap();

    let vorschlaege = repo.cleanup_candidates("main", 90, jetzt()).unwrap();

    assert_eq!(vorschlaege.len(), 1);
    assert_eq!(vorschlaege[0].name, "feat/fertig");
    assert_eq!(vorschlaege[0].reason, CleanupReason::Merged);
    assert_eq!(vorschlaege[0].unique_commits, 0);
}

#[test]
fn aktueller_branch_und_basis_werden_nie_vorgeschlagen() {
    let (_dir, repo) = repo();
    repo.create_branch("feat/aktiv", true).unwrap();

    let vorschlaege = repo.cleanup_candidates("main", 90, jetzt()).unwrap();
    assert!(vorschlaege.is_empty());
}

#[test]
fn alte_branches_mit_eigenen_commits_gelten_als_liegen_geblieben() {
    let (dir, repo) = repo();
    repo.create_branch("feat/alt", false).unwrap();
    commit_auf(&repo, dir.path(), "feat/alt", "alt.txt");
    repo.switch_branch("main").unwrap();

    // 200 Tage in der Zukunft ist der Commit 200 Tage alt.
    let spaeter = jetzt() + 200 * TAG;
    let vorschlaege = repo.cleanup_candidates("main", 90, spaeter).unwrap();

    assert_eq!(vorschlaege.len(), 1);
    assert_eq!(vorschlaege[0].reason, CleanupReason::Stale);
    assert_eq!(vorschlaege[0].unique_commits, 1);
    assert!(
        repo.cleanup_candidates("main", 90, jetzt())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn branch_mit_geloeschtem_upstream_gilt_als_entfernt() {
    let (dir, repo) = repo();
    repo.create_branch("feat/squash", false).unwrap();
    commit_auf(&repo, dir.path(), "feat/squash", "squash.txt");
    repo.switch_branch("main").unwrap();

    let raw = git2::Repository::open(dir.path()).unwrap();
    raw.remote("origin", "https://example.org/repo.git")
        .unwrap();
    let mut config = raw.config().unwrap();
    config
        .set_str("branch.feat/squash.remote", "origin")
        .unwrap();
    config
        .set_str("branch.feat/squash.merge", "refs/heads/feat/squash")
        .unwrap();

    let vorschlaege = repo.cleanup_candidates("main", 90, jetzt()).unwrap();
    assert_eq!(vorschlaege.len(), 1);
    assert_eq!(vorschlaege[0].reason, CleanupReason::Gone);

    // Rückgängig stellt auch den Upstream wieder her.
    let geloescht = repo
        .delete_branches(&["feat/squash"], "main", true)
        .unwrap();
    repo.restore_branches(&geloescht).unwrap();
    let vorschlaege = repo.cleanup_candidates("main", 90, jetzt()).unwrap();
    assert_eq!(vorschlaege[0].reason, CleanupReason::Gone);
}

#[test]
fn branch_mit_vorhandenem_upstream_bleibt() {
    let (dir, repo) = repo();
    repo.create_branch("feat/aktiv", false).unwrap();
    commit_auf(&repo, dir.path(), "feat/aktiv", "aktiv.txt");
    repo.switch_branch("main").unwrap();

    let raw = git2::Repository::open(dir.path()).unwrap();
    raw.remote("origin", "https://example.org/repo.git")
        .unwrap();
    let tip = raw.revparse_single("feat/aktiv").unwrap().id();
    raw.reference("refs/remotes/origin/feat/aktiv", tip, false, "test")
        .unwrap();
    let mut config = raw.config().unwrap();
    config
        .set_str("branch.feat/aktiv.remote", "origin")
        .unwrap();
    config
        .set_str("branch.feat/aktiv.merge", "refs/heads/feat/aktiv")
        .unwrap();

    assert!(
        repo.cleanup_candidates("main", 90, jetzt())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn basis_kommt_vom_server_head() {
    let (dir, repo) = repo();
    repo.create_branch("develop", false).unwrap();
    let raw = git2::Repository::open(dir.path()).unwrap();
    let tip = raw.revparse_single("develop").unwrap().id();
    raw.reference("refs/remotes/origin/develop", tip, false, "test")
        .unwrap();
    raw.reference_symbolic(
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/develop",
        false,
        "test",
    )
    .unwrap();

    assert_eq!(repo.default_branch().as_deref(), Some("develop"));
}

#[test]
fn loeschen_und_wiederherstellen() {
    let (_dir, repo) = repo();
    repo.create_branch("feat/fertig", false).unwrap();

    let geloescht = repo
        .delete_branches(&["feat/fertig"], "main", false)
        .unwrap();
    assert_eq!(geloescht.len(), 1);
    assert!(
        !repo
            .branches()
            .unwrap()
            .iter()
            .any(|b| b.name == "feat/fertig")
    );

    repo.restore_branches(&geloescht).unwrap();
    assert!(
        repo.branches()
            .unwrap()
            .iter()
            .any(|b| b.name == "feat/fertig")
    );
}

#[test]
fn nicht_zusammengefuehrte_branches_brauchen_ausdrueckliche_freigabe() {
    let (dir, repo) = repo();
    repo.create_branch("feat/fertig", false).unwrap();
    repo.create_branch("feat/offen", false).unwrap();
    commit_auf(&repo, dir.path(), "feat/offen", "offen.txt");
    repo.switch_branch("main").unwrap();

    let err = repo
        .delete_branches(&["feat/fertig", "feat/offen"], "main", false)
        .unwrap_err();
    assert!(matches!(err, GitError::Unmerged(name) if name == "feat/offen"));
    // Alles oder nichts: auch der fertige Branch ist noch da.
    assert!(
        repo.branches()
            .unwrap()
            .iter()
            .any(|b| b.name == "feat/fertig")
    );

    let geloescht = repo.delete_branches(&["feat/offen"], "main", true).unwrap();
    assert_eq!(geloescht[0].name, "feat/offen");
}

#[test]
fn aktueller_branch_und_basis_sind_geschuetzt() {
    let (_dir, repo) = repo();
    repo.create_branch("feat/aktiv", true).unwrap();

    assert!(matches!(
        repo.delete_branches(&["main"], "main", true),
        Err(GitError::Protected(_))
    ));
    assert!(matches!(
        repo.delete_branches(&["feat/aktiv"], "main", true),
        Err(GitError::Protected(_))
    ));
}

#[test]
fn unbekannte_basis_ist_ein_klarer_fehler() {
    let (_dir, repo) = repo();
    assert!(matches!(
        repo.cleanup_candidates("gibt-es-nicht", 90, jetzt()),
        Err(GitError::BranchNotFound(_))
    ));
}
