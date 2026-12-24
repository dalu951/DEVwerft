//! Verhaltenstests für das lokale Git. Jeder Test arbeitet in einem eigenen
//! temporären Repository.

use std::fs;
use std::path::Path;

use devwerft_core::git::{ChangeKind, GitError, Repo};
use tempfile::TempDir;

fn neues_repo() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    (dir, repo)
}

fn schreibe(dir: &Path, name: &str, inhalt: &str) {
    fs::write(dir.join(name), inhalt).unwrap();
}

fn repo_mit_erstem_commit() -> (TempDir, Repo) {
    let (dir, repo) = neues_repo();
    schreibe(dir.path(), "README.md", "Hallo\n");
    repo.stage(&["README.md"]).unwrap();
    repo.commit("docs: erster Commit").unwrap();
    (dir, repo)
}

#[test]
fn oeffnen_findet_repo_auch_aus_unterordner() {
    let (dir, _) = repo_mit_erstem_commit();
    fs::create_dir(dir.path().join("sub")).unwrap();

    let repo = Repo::open(&dir.path().join("sub")).unwrap();
    let info = repo.info().unwrap();

    assert_eq!(
        fs::canonicalize(&info.root).unwrap(),
        fs::canonicalize(dir.path()).unwrap()
    );
    assert!(info.head_branch.is_some());
    assert!(!info.detached);
}

#[test]
fn oeffnen_ausserhalb_eines_repos_ist_ein_klarer_fehler() {
    let dir = TempDir::new().unwrap();
    let err = Repo::open(dir.path()).unwrap_err();
    assert!(matches!(err, GitError::NotARepository(_)));
}

#[test]
fn status_unterscheidet_neu_geaendert_und_bereitgestellt() {
    let (dir, repo) = repo_mit_erstem_commit();
    schreibe(dir.path(), "README.md", "Hallo Welt\n");
    schreibe(dir.path(), "neu.txt", "neu\n");
    schreibe(dir.path(), "bereit.txt", "bereit\n");
    repo.stage(&["bereit.txt"]).unwrap();

    let mut status = repo.status().unwrap();
    status.sort_by(|a, b| a.path.cmp(&b.path));
    let kurz: Vec<_> = status
        .iter()
        .map(|c| (c.path.as_str(), c.staged, c.unstaged))
        .collect();

    assert_eq!(
        kurz,
        [
            ("README.md", None, Some(ChangeKind::Modified)),
            ("bereit.txt", Some(ChangeKind::Added), None),
            ("neu.txt", None, Some(ChangeKind::Untracked)),
        ]
    );
}

#[test]
fn diff_zeigt_aenderung_im_arbeitsverzeichnis_und_im_index() {
    let (dir, repo) = repo_mit_erstem_commit();
    schreibe(dir.path(), "README.md", "Hallo Welt\n");

    let unstaged = repo.diff("README.md", false).unwrap();
    assert!(unstaged.contains("-Hallo\n"), "{unstaged}");
    assert!(unstaged.contains("+Hallo Welt\n"), "{unstaged}");
    assert_eq!(repo.diff("README.md", true).unwrap(), "");

    repo.stage(&["README.md"]).unwrap();
    assert!(
        repo.diff("README.md", true)
            .unwrap()
            .contains("+Hallo Welt")
    );
    assert_eq!(repo.diff("README.md", false).unwrap(), "");
}

#[test]
fn unstage_nimmt_datei_aus_dem_index() {
    let (dir, repo) = repo_mit_erstem_commit();
    schreibe(dir.path(), "README.md", "anders\n");
    repo.stage(&["README.md"]).unwrap();
    repo.unstage(&["README.md"]).unwrap();

    let status = repo.status().unwrap();
    assert_eq!(status[0].staged, None);
    assert_eq!(status[0].unstaged, Some(ChangeKind::Modified));
}

#[test]
fn unstage_vor_dem_ersten_commit_und_ohne_pfade() {
    let (dir, repo) = neues_repo();
    schreibe(dir.path(), "a.txt", "a\n");
    schreibe(dir.path(), "b.txt", "b\n");
    repo.stage(&["a.txt", "b.txt"]).unwrap();
    repo.unstage(&[]).unwrap();
    assert_eq!(repo.tracked_files().unwrap(), ["a.txt", "b.txt"]);
    // Namen mit Sternchen meinen nur sich selbst.
    repo.unstage(&["*.txt"]).unwrap();
    assert_eq!(repo.tracked_files().unwrap(), ["a.txt", "b.txt"]);
    repo.unstage(&["a.txt"]).unwrap();
    assert_eq!(repo.tracked_files().unwrap(), ["b.txt"]);
}

#[test]
fn geloeschte_datei_kann_bereitgestellt_werden() {
    let (dir, repo) = repo_mit_erstem_commit();
    fs::remove_file(dir.path().join("README.md")).unwrap();
    repo.stage(&["README.md"]).unwrap();

    let status = repo.status().unwrap();
    assert_eq!(status[0].staged, Some(ChangeKind::Deleted));
}

#[test]
fn commit_schreibt_historie_und_leert_den_status() {
    let (dir, repo) = repo_mit_erstem_commit();
    schreibe(dir.path(), "a.txt", "a\n");
    repo.stage(&["a.txt"]).unwrap();
    let id = repo.commit("feat: a hinzugefügt").unwrap();
    schreibe(dir.path(), "b.txt", "b\n");
    repo.stage(&["b.txt"]).unwrap();
    repo.commit("feat: b hinzugefügt").unwrap();

    assert_eq!(id.len(), 40);
    assert!(repo.status().unwrap().is_empty());
    // Alle Commits entstehen in derselben Sekunde: die Reihenfolge muss trotzdem stimmen.
    let log = repo.log(10).unwrap();
    let titel: Vec<_> = log.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(
        titel,
        [
            "feat: b hinzugefügt",
            "feat: a hinzugefügt",
            "docs: erster Commit"
        ]
    );
    assert_eq!(log[0].author, "Test Person");
}

#[test]
fn commit_ohne_bereitgestellte_aenderungen_wird_abgelehnt() {
    let (_dir, repo) = repo_mit_erstem_commit();
    assert!(matches!(
        repo.commit("leer"),
        Err(GitError::NothingToCommit)
    ));
}

#[test]
fn commit_mit_leerer_nachricht_wird_abgelehnt() {
    let (dir, repo) = repo_mit_erstem_commit();
    schreibe(dir.path(), "a.txt", "a\n");
    repo.stage(&["a.txt"]).unwrap();
    assert!(matches!(repo.commit("   "), Err(GitError::EmptyMessage)));
}

#[test]
fn branches_anlegen_wechseln_und_auflisten() {
    let (dir, repo) = repo_mit_erstem_commit();
    let start = repo.info().unwrap().head_branch.unwrap();

    repo.create_branch("feat/x", true).unwrap();
    assert_eq!(repo.info().unwrap().head_branch.as_deref(), Some("feat/x"));

    schreibe(dir.path(), "x.txt", "x\n");
    repo.stage(&["x.txt"]).unwrap();
    repo.commit("feat: x").unwrap();

    repo.switch_branch(&start).unwrap();
    assert!(!dir.path().join("x.txt").exists());

    let branches = repo.branches().unwrap();
    let namen: Vec<_> = branches
        .iter()
        .map(|b| (b.name.as_str(), b.is_head))
        .collect();
    assert!(namen.contains(&("feat/x", false)));
    assert!(namen.contains(&(start.as_str(), true)));
}

#[test]
fn wechsel_mit_konflikt_im_arbeitsverzeichnis_wird_abgelehnt() {
    let (dir, repo) = repo_mit_erstem_commit();
    let start = repo.info().unwrap().head_branch.unwrap();
    repo.create_branch("feat/y", true).unwrap();
    schreibe(dir.path(), "README.md", "auf y\n");
    repo.stage(&["README.md"]).unwrap();
    repo.commit("feat: y").unwrap();
    repo.switch_branch(&start).unwrap();

    schreibe(dir.path(), "README.md", "ungesichert\n");
    let err = repo.switch_branch("feat/y").unwrap_err();

    assert!(matches!(err, GitError::Conflict(_)), "{err:?}");
    assert_eq!(
        fs::read_to_string(dir.path().join("README.md")).unwrap(),
        "ungesichert\n"
    );
}

#[test]
fn ungueltiger_branchname_wird_abgelehnt() {
    let (_dir, repo) = repo_mit_erstem_commit();
    assert!(matches!(
        repo.create_branch("kaputt..name", false),
        Err(GitError::InvalidName(_))
    ));
}

#[test]
fn pfade_ausserhalb_des_repos_werden_abgelehnt() {
    let (_dir, repo) = repo_mit_erstem_commit();
    assert!(matches!(
        repo.stage(&["../ausserhalb.txt"]),
        Err(GitError::InvalidPath(_))
    ));
    assert!(matches!(
        repo.diff("/etc/passwd", false),
        Err(GitError::InvalidPath(_))
    ));
}

#[test]
fn neues_repo_ohne_commit_hat_noch_keine_historie() {
    let (_dir, repo) = neues_repo();
    assert!(repo.log(10).unwrap().is_empty());
    assert!(repo.status().unwrap().is_empty());
}

/// Eine Datei, deren Inhalt zum Index passt, deren Zeitstempel aber nicht mehr.
fn nur_neu_gestempelt(dir: &Path) {
    let datei = fs::File::options()
        .write(true)
        .open(dir.join("README.md"))
        .unwrap();
    let frueher = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    datei.set_modified(frueher).unwrap();
}

#[test]
fn nachsehen_schreibt_nicht_in_den_index() {
    let (dir, repo) = repo_mit_erstem_commit();
    nur_neu_gestempelt(dir.path());
    let index = dir.path().join(".git/index");
    let vorher = fs::read(&index).unwrap();

    assert!(repo.status().unwrap().is_empty());
    assert_eq!(vorher, fs::read(&index).unwrap(), "status");
    assert_eq!(repo.diff("README.md", false).unwrap(), "");
    assert_eq!(vorher, fs::read(&index).unwrap(), "diff");
}

#[test]
fn branch_mit_unlesbarem_namen_stoert_die_anderen_nicht() {
    let (dir, repo) = repo_mit_erstem_commit();
    let id = repo.log(1).unwrap()[0].id.clone();
    repo.add_remote("origin", "https://example.com/a.git")
        .unwrap();
    // Gepackt, weil nicht jedes Dateisystem solche Dateinamen zulässt.
    let mut refs = format!("{id} refs/heads/kaputt-").into_bytes();
    refs.extend(b"\xff\n");
    refs.extend(format!("{id} refs/heads/lesbar\n").into_bytes());
    refs.extend(format!("{id} refs/remotes/origin/fern\n").into_bytes());
    fs::write(dir.path().join(".git/packed-refs"), refs).unwrap();

    let namen: Vec<_> = repo
        .branches()
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert!(namen.contains(&"lesbar".to_string()), "{namen:?}");
    let start = repo.start_points().unwrap();
    assert!(start.contains(&"lesbar".to_string()), "{start:?}");
    assert!(start.contains(&"origin/fern".to_string()), "{start:?}");
    let haupt = repo.info().unwrap().head_branch.unwrap();
    let alt = repo.cleanup_candidates(&haupt, 0, 0);
    assert!(alt.is_ok(), "{alt:?}");
}
