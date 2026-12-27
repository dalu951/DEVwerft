//! Verhaltenstests für parallele Arbeitskopien (Git-Worktrees).

use std::fs;
use std::path::Path;

use devwerft_core::git::{MergeOutcome, Repo};
use tempfile::TempDir;

#[path = "common/lines.rs"]
mod lines;
use lines::text;

fn schreibe(dir: &Path, name: &str, inhalt: &str) {
    fs::write(dir.join(name), inhalt).unwrap();
}

/// Projekt mit `main` und einem ersten Commit, dazu ein Ordner für Arbeitskopien.
fn projekt() -> (TempDir, TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let raw = git2::Repository::init(dir.path()).unwrap();
    raw.set_head("refs/heads/main").unwrap();
    let repo = Repo::open(dir.path()).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    schreibe(dir.path(), "README.md", "Hallo\n");
    schreibe(dir.path(), "app.txt", "eins\nzwei\ndrei\n");
    repo.stage(&["README.md", "app.txt"]).unwrap();
    repo.commit("docs: erster Commit").unwrap();
    (dir, TempDir::new().unwrap(), repo)
}

fn commit_in(path: &Path, datei: &str, inhalt: &str) {
    schreibe(path, datei, inhalt);
    let repo = Repo::open(path).unwrap();
    repo.stage(&[datei]).unwrap();
    repo.commit(&format!("feat: {datei}")).unwrap();
}

#[test]
fn legt_arbeitskopie_mit_eigenem_branch_an() {
    let (dir, base, repo) = projekt();
    let wt = repo
        .add_worktree(base.path(), "Füge eine Suche hinzu", "claude")
        .unwrap();

    assert_eq!(wt.name, "fuege-eine-suche-hinzu");
    assert_eq!(wt.branch, "devwerft/fuege-eine-suche-hinzu");
    assert_eq!(wt.task, "Füge eine Suche hinzu");
    assert_eq!(wt.agent.as_deref(), Some("claude"));
    assert_eq!(wt.base.as_deref(), Some("main"));
    assert!(wt.path.join("README.md").exists());
    assert!(wt.changes.is_empty());
    assert_eq!((wt.ahead, wt.behind), (0, 0));
    // Der Hauptordner bleibt auf seinem Branch.
    assert_eq!(repo.info().unwrap().head_branch.as_deref(), Some("main"));
    // Aus der Arbeitskopie heraus findet Devwerft das Projekt.
    let inner = Repo::open(&wt.path).unwrap();
    assert_eq!(
        inner.main_root().unwrap().canonicalize().unwrap(),
        dir.path().canonicalize().unwrap()
    );
}

#[test]
fn gleiche_aufgabe_bekommt_eindeutigen_namen() {
    let (_dir, base, repo) = projekt();
    let a = repo.add_worktree(base.path(), "Login", "claude").unwrap();
    let b = repo.add_worktree(base.path(), "Login", "codex").unwrap();
    assert_eq!(a.name, "login");
    assert_eq!(b.name, "login-2");
    let names: Vec<_> = repo
        .worktrees()
        .unwrap()
        .into_iter()
        .map(|w| w.name)
        .collect();
    assert_eq!(names, ["login", "login-2"]);
}

#[test]
fn zeigt_offene_aenderungen_und_commits() {
    let (_dir, base, repo) = projekt();
    let wt = repo.add_worktree(base.path(), "Neu", "claude").unwrap();
    commit_in(&wt.path, "neu.txt", "neu\n");
    schreibe(&wt.path, "offen.txt", "noch offen\n");

    let wt = repo.worktree("neu").unwrap();
    assert_eq!(wt.ahead, 1);
    assert_eq!(wt.changes, ["offen.txt"]);
}

#[test]
fn sichert_offene_aenderungen_als_commit() {
    let (_dir, base, repo) = projekt();
    let wt = repo.add_worktree(base.path(), "Neu", "claude").unwrap();
    assert_eq!(repo.commit_worktree("neu", "feat: neu").unwrap(), None);
    schreibe(&wt.path, "neu.txt", "neu\n");
    assert!(repo.commit_worktree("neu", "feat: neu").unwrap().is_some());
    let wt = repo.worktree("neu").unwrap();
    assert!(wt.changes.is_empty());
    assert_eq!(wt.ahead, 1);
}

#[test]
fn fuehrt_per_vorspulen_zusammen() {
    let (dir, base, repo) = projekt();
    let wt = repo.add_worktree(base.path(), "Neu", "claude").unwrap();
    commit_in(&wt.path, "neu.txt", "neu\n");

    let outcome = repo.merge_worktree("neu").unwrap();
    match outcome {
        MergeOutcome::Merged {
            files,
            fast_forward,
            ..
        } => {
            assert!(fast_forward);
            assert_eq!(files, ["neu.txt"]);
        }
        other => panic!("unerwartet: {other:?}"),
    }
    assert_eq!(text(dir.path().join("neu.txt")), "neu\n");
    assert!(repo.status().unwrap().is_empty());
    assert_eq!(repo.merge_worktree("neu").unwrap(), MergeOutcome::UpToDate);
}

#[test]
fn zwei_agenten_parallel_werden_beide_zusammengefuehrt() {
    let (dir, base, repo) = projekt();
    let a = repo.add_worktree(base.path(), "Suche", "claude").unwrap();
    let b = repo.add_worktree(base.path(), "Export", "codex").unwrap();
    commit_in(&a.path, "suche.txt", "suche\n");
    commit_in(&b.path, "export.txt", "export\n");

    assert!(matches!(
        repo.merge_worktree("suche").unwrap(),
        MergeOutcome::Merged {
            fast_forward: true,
            ..
        }
    ));
    // Export ist jetzt einen Commit hinter main.
    assert_eq!(repo.worktree("export").unwrap().behind, 1);
    match repo.merge_worktree("export").unwrap() {
        MergeOutcome::Merged {
            fast_forward,
            files,
            ..
        } => {
            assert!(!fast_forward);
            assert_eq!(files, ["export.txt"]);
        }
        other => panic!("unerwartet: {other:?}"),
    }
    assert!(dir.path().join("suche.txt").exists());
    assert!(dir.path().join("export.txt").exists());
    assert!(repo.status().unwrap().is_empty());
    let log = repo.log(1).unwrap();
    assert!(log[0].summary.starts_with("Merge: Export"));
}

#[test]
fn konflikt_laesst_alles_unveraendert() {
    let (dir, base, repo) = projekt();
    let a = repo.add_worktree(base.path(), "A", "claude").unwrap();
    let b = repo.add_worktree(base.path(), "B", "claude").unwrap();
    commit_in(&a.path, "app.txt", "eins\nA\ndrei\n");
    commit_in(&b.path, "app.txt", "eins\nB\ndrei\n");
    repo.merge_worktree("a").unwrap();
    let head = repo.log(1).unwrap()[0].id.clone();

    assert_eq!(
        repo.merge_worktree("b").unwrap(),
        MergeOutcome::Conflicts {
            files: vec!["app.txt".into()]
        }
    );
    assert_eq!(repo.log(1).unwrap()[0].id, head);
    assert_eq!(text(dir.path().join("app.txt")), "eins\nA\ndrei\n");
    assert!(repo.status().unwrap().is_empty());
}

#[test]
fn verweigert_zusammenfuehren_mit_offenen_aenderungen() {
    let (dir, base, repo) = projekt();
    let wt = repo.add_worktree(base.path(), "Neu", "claude").unwrap();
    commit_in(&wt.path, "neu.txt", "neu\n");
    schreibe(&wt.path, "offen.txt", "x");
    assert!(repo.merge_worktree("neu").is_err());

    repo.commit_worktree("neu", "feat: offen").unwrap();
    schreibe(dir.path(), "README.md", "lokal geändert\n");
    assert_eq!(
        repo.merge_worktree("neu").unwrap(),
        MergeOutcome::Unsaved {
            files: vec!["README.md".into()],
            rewound: false
        }
    );
    assert!(!dir.path().join("neu.txt").exists());

    // Gesichert ist der Weg frei, und beides steht im Projekt.
    repo.secure(&["README.md".into()], "chore: Eigenes")
        .unwrap();
    assert!(matches!(
        repo.merge_worktree("neu").unwrap(),
        MergeOutcome::Merged { .. }
    ));
    assert!(dir.path().join("neu.txt").exists());
    assert_eq!(text(dir.path().join("README.md")), "lokal geändert\n");
}

#[test]
fn eine_neue_datei_stoert_nur_wenn_die_arbeit_dieselbe_mitbringt() {
    let (dir, base, repo) = projekt();
    let wt = repo.add_worktree(base.path(), "Neu", "claude").unwrap();
    commit_in(&wt.path, "neu.txt", "neu\n");
    schreibe(dir.path(), "zettel.txt", "egal\n");
    schreibe(dir.path(), "neu.txt", "von mir\n");
    assert_eq!(
        repo.merge_worktree("neu").unwrap(),
        MergeOutcome::Unsaved {
            files: vec!["neu.txt".into()],
            rewound: false
        }
    );
    assert_eq!(text(dir.path().join("neu.txt")), "von mir\n");
    std::fs::remove_file(dir.path().join("neu.txt")).unwrap();
    assert!(matches!(
        repo.merge_worktree("neu").unwrap(),
        MergeOutcome::Merged { .. }
    ));
}

#[test]
fn entfernt_arbeitskopie_mit_und_ohne_branch() {
    let (_dir, base, repo) = projekt();
    let a = repo
        .add_worktree(base.path(), "Behalten", "claude")
        .unwrap();
    let b = repo.add_worktree(base.path(), "Weg", "claude").unwrap();
    commit_in(&a.path, "x.txt", "x");

    repo.remove_worktree("behalten", false).unwrap();
    repo.remove_worktree("weg", true).unwrap();

    assert!(!a.path.exists());
    assert!(!b.path.exists());
    assert!(repo.worktrees().unwrap().is_empty());
    let branches: Vec<_> = repo
        .branches()
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert!(branches.contains(&"devwerft/behalten".to_string()));
    assert!(!branches.contains(&"devwerft/weg".to_string()));
}

#[test]
fn fehlender_ordner_wird_erkannt_und_aufgeraeumt() {
    let (_dir, base, repo) = projekt();
    let wt = repo.add_worktree(base.path(), "Weg", "claude").unwrap();
    fs::remove_dir_all(&wt.path).unwrap();
    assert!(repo.worktree("weg").unwrap().missing);
    repo.remove_worktree("weg", true).unwrap();
    assert!(repo.worktrees().unwrap().is_empty());
}

#[test]
fn ohne_commit_gibt_es_keine_arbeitskopie() {
    let dir = TempDir::new().unwrap();
    let base = TempDir::new().unwrap();
    git2::Repository::init(dir.path()).unwrap();
    let repo = Repo::open(dir.path()).unwrap();
    assert!(repo.add_worktree(base.path(), "X", "claude").is_err());
}

#[test]
fn fehlt_der_ausgangsbranch_geht_die_arbeit_in_den_aktuellen() {
    let (dir, kopien, repo) = projekt();
    repo.create_branch("roadmap/t-001", true).unwrap();
    let wt = repo.add_worktree(kopien.path(), "Suche", "claude").unwrap();
    assert_eq!(wt.base.as_deref(), Some("roadmap/t-001"));
    commit_in(&wt.path, "suche.txt", "fertig\n");

    repo.switch_branch("main").unwrap();
    // Solange es ihn gibt, gehört die Arbeit dorthin.
    assert!(repo.merge_worktree(&wt.name).is_err());
    git2::Repository::open(dir.path())
        .unwrap()
        .find_branch("roadmap/t-001", git2::BranchType::Local)
        .unwrap()
        .delete()
        .unwrap();

    let wt = repo.worktree(&wt.name).unwrap();
    assert_eq!((wt.base.as_deref(), wt.ahead), (Some("main"), 1));
    assert!(matches!(
        repo.merge_worktree(&wt.name).unwrap(),
        MergeOutcome::Merged { .. }
    ));
    assert!(dir.path().join("suche.txt").is_file());
}

#[test]
fn eine_liegengebliebene_sperre_verhindert_keine_neue_kopie() {
    let (dir, base, repo) = projekt();
    let branches = dir.path().join(".git/refs/heads/devwerft");
    fs::create_dir_all(&branches).unwrap();
    schreibe(&branches, "suche.lock", "");
    let copy = repo
        .add_worktree(base.path(), "Suche", "claude")
        .expect("neue Kopie");
    assert_eq!(copy.name, "suche-2");
}
