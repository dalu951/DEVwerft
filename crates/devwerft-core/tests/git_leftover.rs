//! Konfliktzeichen, die beim Lösen stehen blieben, kommen nicht unbemerkt in den
//! Branch des Projekts. Beispiele in Doku und Tests lösen möglichst keinen Alarm
//! aus (ADR-0102).

use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::copies::Copies;
use devwerft_core::git::{
    CommitProblem, Leftover, MergeOutcome, Operation, Repo, SyncOutcome, Worktree,
};
use tempfile::TempDir;

const CONFLICT: &str = "<<<<<<< HEAD\nHallo Agent\n=======\nHallo Projekt\n>>>>>>> main\n";

/// `git` ohne Einstellungen dieses Rechners. Ob es klappt, prüft der Aufrufer.
fn try_git(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_EDITOR", "true")
        .output()
        .unwrap()
        .status
        .success()
}

fn git(dir: &Path, args: &[&str]) {
    assert!(try_git(dir, args), "git {args:?}");
}

fn write(dir: &Path, name: &str, text: &str) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn commit(dir: &Path, name: &str, text: &str) {
    write(dir, name, text);
    git(dir, &["add", "--", name]);
    git(dir, &["commit", "-q", "-m", name]);
}

struct Place {
    _dir: TempDir,
    root: PathBuf,
    repo: Repo,
    copies: Copies,
}

fn place() -> Place {
    let dir = TempDir::new().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    let root = base.join("home/app");
    fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let repo = Repo::open(&root).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    git(&root, &["config", "core.autocrlf", "false"]);
    commit(&root, "README.md", "Hallo\n");
    let copies = Copies::new(
        base.join("config/arbeitskopien.json"),
        base.join("home"),
        base.join("data/arbeitskopien"),
    );
    Place {
        _dir: dir,
        root,
        repo,
        copies,
    }
}

impl Place {
    fn copy(&self, task: &str) -> Worktree {
        let made = self.copies.create(&self.repo, task, "claude", None);
        made.unwrap().copy.worktree
    }

    /// Eine Arbeitskopie, in der `file` mit `main` im Konflikt steht.
    fn torn(&self, file: &str) -> Worktree {
        let copy = self.copy("Text ändern");
        commit(&copy.path, file, "Hallo Agent\n");
        commit(&self.root, file, "Hallo Projekt\n");
        assert!(!try_git(&copy.path, &["merge", "main"]));
        copy
    }

    fn merge(&self, copy: &Worktree, accepted: &[Leftover]) -> MergeOutcome {
        self.copies
            .merge_accepting(&self.repo, &copy.name, "feat: x", accepted)
            .unwrap()
    }

    fn head(&self) -> String {
        self.repo.log(1).unwrap()[0].id.clone()
    }
}

fn markers(outcome: MergeOutcome) -> Vec<Leftover> {
    match outcome {
        MergeOutcome::Markers { found } => found,
        other => panic!("{other:?}"),
    }
}

fn is_merged(outcome: &MergeOutcome) -> bool {
    matches!(outcome, MergeOutcome::Merged { .. })
}

#[test]
fn mit_git_add_eingetragene_konfliktzeichen_kommen_nicht_ins_projekt() {
    for committed in [false, true] {
        let p = place();
        let copy = p.torn("README.md");
        git(&copy.path, &["add", "README.md"]);
        if committed {
            git(&copy.path, &["commit", "-q", "--no-edit"]);
        }
        let head = p.head();

        let found = markers(p.merge(&copy, &[]));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].path.as_str(), found[0].line), ("README.md", 1));
        assert_eq!(found[0].text, "<<<<<<< HEAD");
        assert_eq!(p.head(), head);
        assert!(p.repo.status().unwrap().is_empty());
        assert!(copy.path.exists());

        commit(&copy.path, "README.md", "Hallo zusammen\n");
        assert!(is_merged(&p.merge(&copy, &[])));
        let text = fs::read_to_string(p.root.join("README.md")).unwrap();
        assert_eq!(text, "Hallo zusammen\n");
    }
}

#[test]
fn bestaetigte_absicht_gilt_nur_fuer_das_gesehene() {
    let p = place();
    let copy = p.copy("Testdaten");
    commit(&copy.path, "tests/konflikt.txt", CONFLICT);
    let seen = markers(p.merge(&copy, &[]));

    commit(&copy.path, "app.txt", CONFLICT);
    let again = markers(p.merge(&copy, &seen));
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].path, "app.txt");

    let all = markers(p.merge(&copy, &[]));
    assert!(is_merged(&p.merge(&copy, &all)));

    // Was einmal im Projekt steht, fragt niemand mehr ab, auch verschoben nicht.
    let next = p.copy("Weiter");
    git(&next.path, &["mv", "app.txt", "anders.txt"]);
    git(&next.path, &["commit", "-q", "-m", "verschoben"]);
    commit(
        &next.path,
        "tests/konflikt.txt",
        &format!("Anfang\n{CONFLICT}Ende\n"),
    );
    assert!(is_merged(&p.merge(&next, &[])));
}

#[test]
fn beispiele_in_doku_und_testcode_halten_nicht_auf() {
    let p = place();
    let copy = p.copy("Doku");
    let example = format!("# Konflikte\n\n```text\n{CONFLICT}```\n\nTitel\n=======\n");
    commit(&copy.path, "docs/git.md", &example);
    commit(
        &copy.path,
        "tests/git.rs",
        "const TEXT: &str = \"<<<<<<< HEAD\\nx\\n=======\\ny\\n>>>>>>> main\\n\";\n",
    );
    // Wie bei Git: Hier haben echte Konflikte eine andere Länge.
    commit(
        &copy.path,
        ".gitattributes",
        "tests/daten/* conflict-marker-size=30\n",
    );
    commit(&copy.path, "tests/daten/a.txt", CONFLICT);
    assert!(is_merged(&p.merge(&copy, &[])));
}

/// Nach einem echten Merge schützt auch der Codeblock nicht.
#[test]
fn ein_stehen_gebliebener_konflikt_im_codeblock_faellt_auf() {
    let p = place();
    commit(&p.root, "docs/a.md", "```sh\nnpm start\n```\n");
    let copy = p.copy("Befehl");
    commit(&copy.path, "docs/a.md", "```sh\nnpm run dev\n```\n");
    commit(&p.root, "docs/a.md", "```sh\nnpm run app\n```\n");
    assert!(!try_git(&copy.path, &["merge", "main"]));
    git(&copy.path, &["add", "-A"]);
    let found = markers(p.merge(&copy, &[]));
    assert_eq!((found[0].path.as_str(), found[0].line), ("docs/a.md", 2));
}

#[test]
fn auch_beim_rebase_stehen_gebliebenes_faellt_auf() {
    let p = place();
    let copy = p.copy("Text ändern");
    commit(&copy.path, "README.md", "Hallo Agent\n");
    commit(&p.root, "README.md", "Hallo Projekt\n");
    assert!(!try_git(&copy.path, &["rebase", "main"]));
    git(&copy.path, &["add", "README.md"]);
    git(&copy.path, &["rebase", "--continue"]);
    assert_eq!(markers(p.merge(&copy, &[]))[0].path, "README.md");
}

#[test]
fn abschliessen_merge_und_cherry_pick_unter_git_fragen_nach() {
    let p = place();
    git(&p.root, &["switch", "-q", "-c", "thema"]);
    commit(&p.root, "README.md", "Hallo Thema\n");
    git(&p.root, &["switch", "-q", "main"]);
    commit(&p.root, "README.md", "Hallo Projekt\n");
    let outcome = p.repo.merge_accepting("thema", &[]).unwrap();
    assert!(matches!(outcome, SyncOutcome::Conflicts { .. }));

    git(&p.root, &["add", "README.md"]);
    let SyncOutcome::Markers { found } = p.repo.continue_accepting(&[]).unwrap() else {
        panic!("Die Zeichen stehen noch da");
    };
    assert_eq!(found[0].path, "README.md");
    let state = p.repo.sync_state().unwrap();
    assert_eq!(state.operation, Operation::Merge);
    let done = p.repo.continue_accepting(&found).unwrap();
    assert!(matches!(done, SyncOutcome::Done { .. }), "{done:?}");

    // Ein Branch, in dem schon jemand solche Zeichen gesichert hat.
    git(&p.root, &["switch", "-q", "-c", "kaputt"]);
    commit(&p.root, "app.txt", CONFLICT);
    let broken = p.head();
    git(&p.root, &["switch", "-q", "main"]);
    let before = p.head();
    for outcome in [
        p.repo.merge_accepting("kaputt", &[]).unwrap(),
        p.repo.cherry_pick_accepting(&broken, &[]).unwrap(),
    ] {
        let SyncOutcome::Markers { found } = outcome else {
            panic!("{outcome:?}");
        };
        assert_eq!(found[0].path, "app.txt");
    }
    assert_eq!(p.head(), before);
    let found = p.repo.leftovers_since(&before).unwrap();
    assert!(found.is_empty(), "{found:?}");
}

/// Bringt der andere Branch gewollte Beispiele mit, ist beim Lösen einer anderen
/// Datei nichts übrig geblieben.
#[test]
fn was_schon_auf_einer_seite_stand_ist_beim_abschliessen_kein_rest() {
    let p = place();
    git(&p.root, &["switch", "-q", "-c", "thema"]);
    commit(&p.root, "tests/daten.txt", CONFLICT);
    commit(&p.root, "README.md", "Hallo Thema\n");
    git(&p.root, &["switch", "-q", "main"]);
    commit(&p.root, "README.md", "Hallo Projekt\n");
    p.repo.merge("thema").unwrap();
    p.repo
        .resolve_conflict("README.md", Some("Hallo zusammen\n"))
        .unwrap();
    let done = p.repo.continue_accepting(&[]).unwrap();
    assert!(matches!(done, SyncOutcome::Done { .. }), "{done:?}");
}

#[test]
fn vor_dem_commit_gibt_es_einen_hinweis_und_sichern_hoert_auf() {
    let p = place();
    write(&p.root, "app.txt", CONFLICT);
    p.repo.stage(&["app.txt"]).unwrap();
    assert_eq!(
        p.repo.commit_rules().unwrap().problems,
        [CommitProblem::ConflictMarkers {
            path: "app.txt".into(),
            line: 1
        }]
    );
    let head = p.head();
    let err = p.repo.secure(&["app.txt".into()], "chore: x").unwrap_err();
    assert!(err.to_string().contains("app.txt"), "{err}");
    assert_eq!(p.head(), head);
    // Wer es so will, committet selbst.
    p.repo.commit("test: Beispiel").unwrap();
}
