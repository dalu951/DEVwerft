//! Verlauf mit Zweigen, Herkunft je Zeile und Verlauf je Datei (ADR-0080).

use std::fs;
use std::path::Path;

use devwerft_core::git::{ChangeKind, GraphScope, Graphs, RefKind, Repo};
use tempfile::TempDir;

struct Place {
    dir: TempDir,
    repo: Repo,
}

impl Place {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let repo = Repo::init(dir.path()).unwrap();
        repo.set_identity("Test Person", "test@example.com")
            .unwrap();
        Self { dir, repo }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.root().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn commit(&self, path: &str, text: &str, message: &str) -> String {
        self.write(path, text);
        self.repo.stage(&[path]).unwrap();
        self.repo.commit(message).unwrap()
    }
}

const POEM: &str = "eins\nzwei\ndrei\nvier\nfünf\nsechs\n";

#[test]
fn verlauf_zeigt_zweige_und_ihre_namen() {
    let p = Place::new();
    p.commit("a.txt", "a\n", "feat: Anfang");
    let main = p.repo.info().unwrap().head_branch.unwrap();
    p.repo.create_branch("thema", true).unwrap();
    let topic = p.commit("b.txt", "b\n", "feat: Thema");
    p.repo.switch_branch(&main).unwrap();
    let tip = p.commit("c.txt", "c\n", "feat: Haupt");
    p.repo.create_tag("v1.0.0", "Version 1").unwrap();

    let graphs = Graphs::default();
    let page = graphs.page(&p.repo, GraphScope::All, 0, 50).unwrap();
    assert_eq!((page.total, page.lanes, page.rows.len()), (3, 2, 3));
    let row = |id: &str| page.rows.iter().find(|r| r.id == id).unwrap();
    let names = |id: &str| -> Vec<(RefKind, String)> {
        let refs = &row(id).refs;
        refs.iter().map(|r| (r.kind, r.name.clone())).collect()
    };
    assert_eq!(
        names(&tip),
        [(RefKind::Head, main), (RefKind::Tag, "v1.0.0".into())]
    );
    assert_eq!(names(&topic), [(RefKind::Branch, "thema".into())]);
    assert_ne!(row(&tip).lane, row(&topic).lane);
    assert_eq!(page.rows[2].summary, "feat: Anfang");
    assert!(page.rows[2].edges.is_empty());

    let own = graphs.page(&p.repo, GraphScope::Head, 0, 50).unwrap();
    assert_eq!((own.total, own.lanes), (2, 1));
}

#[test]
fn verlauf_kommt_stueckweise_und_merkt_neue_commits() {
    let p = Place::new();
    for n in 0..7 {
        p.commit("a.txt", &format!("{n}\n"), &format!("feat: {n}"));
    }
    let graphs = Graphs::default();
    let page = |offset| graphs.page(&p.repo, GraphScope::All, offset, 3).unwrap();
    let texts =
        |offset| -> Vec<String> { page(offset).rows.into_iter().map(|r| r.summary).collect() };
    assert_eq!(texts(0), ["feat: 6", "feat: 5", "feat: 4"]);
    assert_eq!(texts(6), ["feat: 0"]);
    assert!(texts(99).is_empty());

    let before = page(0).version;
    assert_eq!(page(3).version, before);
    p.commit("a.txt", "neu\n", "feat: neu");
    let after = page(0);
    assert_ne!(after.version, before);
    assert_eq!(
        (after.total, after.rows[0].summary.as_str()),
        (8, "feat: neu")
    );
}

#[test]
fn leeres_repo_hat_leeren_verlauf() {
    let p = Place::new();
    let page = Graphs::default()
        .page(&p.repo, GraphScope::All, 0, 50)
        .unwrap();
    assert_eq!((page.total, page.rows.len()), (0, 0));
    assert!(p.repo.file_history("a.txt", 10).unwrap().commits.is_empty());
}

#[test]
fn jede_zeile_kennt_ihren_commit() {
    let p = Place::new();
    let first = p.commit("a.txt", "eins\nzwei\ndrei\n", "feat: Anfang");
    let second = p.commit("a.txt", "eins\nZWEI\ndrei\n", "fix: groß");

    // Im Editor steht schon mehr, als gespeichert ist.
    let blame = p.repo.blame("a.txt", "eins\nneu\nZWEI\ndrei\n").unwrap();
    let ids: Vec<Option<&str>> = blame
        .lines
        .iter()
        .map(|l| l.map(|i| blame.commits[i].id.as_str()))
        .collect();
    assert_eq!(ids, [Some(&*first), None, Some(&*second), Some(&*first)]);
    let commit = blame.commits.iter().find(|c| c.id == second).unwrap();
    assert_eq!(commit.summary, "fix: groß");
    assert_eq!(commit.author, "Test Person");
    assert!(commit.time > 0);
}

#[test]
fn neue_datei_hat_noch_keine_herkunft() {
    let p = Place::new();
    p.commit("a.txt", "a\n", "feat: Anfang");
    let blame = p.repo.blame("neu.txt", "x\ny\n").unwrap();
    assert_eq!(blame.lines, [None, None]);
    assert!(p.repo.blame("../fremd.txt", "x").is_err());
}

#[test]
fn herkunft_startet_kein_programm_aus_den_einstellungen() {
    let p = Place::new();
    p.commit(".gitattributes", "*.txt diff=boese\n", "chore: Attribute");
    p.commit("a.txt", "a\n", "feat: Anfang");
    // Erst mit einem Vorgänger vergleicht Git Inhalte und wandelt sie dafür um.
    p.commit("a.txt", "a\nb\n", "feat: mehr");
    let config = p.root().join(".git/config");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("[diff \"boese\"]\n\ttextconv = touch gelaufen;cat\n");
    fs::write(&config, text).unwrap();

    p.repo.blame("a.txt", "a\nc\n").unwrap();
    p.repo.file_history("a.txt", 10).unwrap();
    assert!(!p.root().join("gelaufen").exists());
}

#[test]
fn dateiverlauf_folgt_umbenennungen() {
    let p = Place::new();
    let first = p.commit("alt.txt", POEM, "feat: Gedicht");
    p.commit("anderes.txt", "x\n", "feat: anderes");
    p.write("ordner/neu.txt", &POEM.replace("drei", "DREI"));
    fs::remove_file(p.root().join("alt.txt")).unwrap();
    p.repo.stage(&["alt.txt", "ordner/neu.txt"]).unwrap();
    let moved = p.repo.commit("refactor: umbenannt").unwrap();
    let last = p.commit("ordner/neu.txt", "ganz anders\n", "feat: neu geschrieben");

    let history = p.repo.file_history("ordner/neu.txt", 10).unwrap();
    let ids: Vec<&str> = history.commits.iter().map(|c| &*c.commit.id).collect();
    assert_eq!(ids, [&*last, &*moved, &*first]);
    assert!(!history.more);
    let rename = &history.commits[1];
    assert_eq!(rename.kind, ChangeKind::Renamed);
    assert_eq!(rename.path, "ordner/neu.txt");
    assert_eq!(rename.renamed_from.as_deref(), Some("alt.txt"));
    assert_eq!(history.commits[2].path, "alt.txt");
    assert_eq!(history.commits[2].kind, ChangeKind::Added);

    let diff = p
        .repo
        .file_diff_in(&moved, "ordner/neu.txt", Some("alt.txt"))
        .unwrap();
    assert!(diff.contains("-drei\n+DREI"), "{diff}");
    assert!(!diff.contains("-eins"), "{diff}");

    let short = p.repo.file_history("ordner/neu.txt", 2).unwrap();
    assert_eq!((short.commits.len(), short.more), (2, true));
}

#[test]
fn projekt_im_unterordner_findet_seine_dateien() {
    let p = Place::new();
    p.commit("web/app/a.txt", "a\n", "feat: Anfang");
    let path = p
        .repo
        .path_from(&p.root().join("web"), "app/a.txt")
        .unwrap();
    assert_eq!(path, "web/app/a.txt");
    assert_eq!(p.repo.path_from(p.root(), "a.txt").unwrap(), "a.txt");
    assert!(p.repo.path_from(p.root(), "../a.txt").is_err());
    assert_eq!(p.repo.file_history(&path, 5).unwrap().commits.len(), 1);
}
