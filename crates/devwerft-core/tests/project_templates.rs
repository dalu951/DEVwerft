//! Tests für Offline-Projektvorlagen (ADR-0037).

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use devwerft_core::care::{DirRunner, find_secrets};
use devwerft_core::design::{self, DesignChoice};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::flow::detect_checks;
use devwerft_core::git::Repo;
use devwerft_core::journey::PatientRunner;
use devwerft_core::project::{
    Block, NewProject, ProjectKind, StarterTemplate, Template, add_block, create_project,
    package_slug, starter_infos,
};
use tempfile::TempDir;

struct NoRunner;
impl DirRunner for NoRunner {
    fn run_in(&self, _: &Path, program: &str, _: &[&str]) -> Result<CommandOutput, RunError> {
        panic!("{program} sollte für Offline-Vorlagen nicht laufen");
    }
}

#[test]
fn slug_ist_sicher_fuer_pakete() {
    assert_eq!(package_slug("Mein Projekt"), "mein-projekt");
    assert_eq!(package_slug("Bäcker & Söhne"), "baecker-soehne");
    assert_eq!(package_slug("Straße 42"), "strasse-42");
    assert_eq!(package_slug("2026 App!"), "p-2026-app");
    assert_eq!(package_slug("!!!"), "app");
}

#[test]
fn alle_vorlagen_sind_beschrieben() {
    let infos = starter_infos();
    assert_eq!(infos.len(), 8);
    assert_eq!(infos[0].id, StarterTemplate::Blank);
    assert!(
        infos
            .iter()
            .all(|i| !i.label.is_empty() && !i.files.is_empty())
    );
}

#[test]
fn jede_vorlage_erzeugt_dateien_und_sauberen_commit() {
    let dir = TempDir::new().unwrap();
    let cases = [
        (
            StarterTemplate::Blank,
            vec!["README.md", "AGENTS.md", ".gitignore"],
        ),
        (
            StarterTemplate::RustCli,
            vec!["Cargo.toml", "src/main.rs", "README.md"],
        ),
        (
            StarterTemplate::NodeTs,
            vec![
                "package.json",
                "tsconfig.json",
                "src/index.ts",
                "test/index.test.ts",
            ],
        ),
        (
            StarterTemplate::PythonPkg,
            vec![
                "pyproject.toml",
                "src/p_123_demo/__init__.py",
                "tests/test_basic.py",
            ],
        ),
        (
            StarterTemplate::GoApp,
            vec!["go.mod", "main.go", "main_test.go"],
        ),
        (
            StarterTemplate::WebStatic,
            vec!["index.html", "styles.css", "app.js"],
        ),
        (
            StarterTemplate::WebData,
            vec!["server/main.js", "migrations/0001_entries.sql"],
        ),
        (
            StarterTemplate::WebLogin,
            vec![
                "server/accounts.js",
                "server/mail.js",
                "E-MAILS.md",
                ".dockerignore",
                "compose.yaml",
                "design/tokens.css",
            ],
        ),
    ];

    for (i, (starter, expected)) in cases.iter().enumerate() {
        let parent = dir.path().join(format!("p{i}"));
        fs::create_dir(&parent).unwrap();
        let req = NewProject {
            kind: ProjectKind::App,
            parent: parent.clone(),
            name: "123 Demo".into(),
            starter: *starter,
            design: None,
        };
        let created = create_project(&req, &NoRunner, None, &Template::game_studios()).unwrap();
        for rel in expected {
            assert!(created.path.join(rel).is_file(), "{starter:?}: fehlt {rel}");
        }
        // Jeder Agent findet dieselbe Anleitung (ADR-0040).
        let read = |rel: &str| fs::read_to_string(created.path.join(rel)).unwrap();
        assert!(read("AGENTS.md").contains("## Commands"), "{starter:?}");
        assert_eq!(read("CLAUDE.md"), "@AGENTS.md\n");
        assert_eq!(read("GEMINI.md"), "@./AGENTS.md\n");
        let marker = fs::read_to_string(created.path.join(".devwerft/project.json")).unwrap();
        if *starter == StarterTemplate::Blank {
            assert!(!marker.contains("\"starter\""));
        } else {
            assert!(marker.contains("\"starter\""));
        }
        let repo = Repo::open(&created.path).unwrap();
        assert_eq!(repo.info().unwrap().head_branch.as_deref(), Some("main"));
        assert!(repo.status().unwrap().is_empty());
    }
}

#[test]
fn web_static_escaped_html_im_namen() {
    let dir = TempDir::new().unwrap();
    let req = NewProject {
        kind: ProjectKind::App,
        parent: dir.path().to_path_buf(),
        name: "A & B".into(),
        starter: StarterTemplate::WebStatic,
        design: None,
    };
    let created = create_project(&req, &NoRunner, None, &Template::game_studios()).unwrap();
    let html = fs::read_to_string(created.path.join("index.html")).unwrap();
    assert!(html.contains("A &amp; B"));
}

#[test]
fn projekte_mit_oberflaeche_starten_mit_dem_gewuenschten_design() {
    let dir = TempDir::new().unwrap();
    let create = |name: &str, starter, design| {
        let request = NewProject {
            kind: ProjectKind::App,
            parent: dir.path().to_path_buf(),
            name: name.into(),
            starter,
            design,
        };
        create_project(&request, &NoRunner, None, &Template::game_studios())
            .unwrap()
            .path
    };
    let wanted = DesignChoice {
        primary: "#15803d".into(),
        ..DesignChoice::default()
    };
    let web = create("Web", StarterTemplate::WebStatic, Some(wanted.clone()));
    assert_eq!(design::load(&web).unwrap(), Some(wanted));
    let html = fs::read_to_string(web.join("index.html")).unwrap();
    assert!(
        html.find("design/tokens.css").unwrap() < html.find("styles.css").unwrap(),
        "{html}"
    );
    // Die Vorlage geht mit gutem Beispiel voran.
    let usage = design::usage(&web);
    assert!(usage.linked);
    assert_eq!(usage.hardcoded, 0, "{usage:?}");
    assert!(Repo::open(&web).unwrap().status().unwrap().is_empty());

    let blank = create("Leer", StarterTemplate::Blank, None);
    assert_eq!(design::load(&blank).unwrap(), Some(DesignChoice::default()));
    let agents = fs::read_to_string(blank.join("AGENTS.md")).unwrap();
    assert!(agents.contains("Search first") && agents.contains("## Design"));

    let cli = create("Cli", StarterTemplate::RustCli, None);
    assert!(!cli.join("design").exists());
}

#[test]
fn bausteine_bestehen_ihre_tests_ohne_netz_und_ohne_pakete() {
    let dir = TempDir::new().unwrap();
    for starter in [StarterTemplate::WebData, StarterTemplate::WebLogin] {
        let request = NewProject {
            kind: ProjectKind::App,
            parent: dir.path().to_path_buf(),
            name: format!("Büro & \"{starter:?}\"").replace('"', "'"),
            starter,
            design: None,
        };
        let root = create_project(&request, &NoRunner, None, &Template::game_studios())
            .unwrap()
            .path;
        let html = fs::read_to_string(root.join("public/index.html")).unwrap();
        assert!(html.contains("Büro &amp; ") && !html.contains("{{"));
        let usage = design::usage(&root);
        assert!(usage.linked);
        assert_eq!(usage.hardcoded, 0, "{usage:?}");
        // Die Pflege soll an der eigenen Vorlage nichts zu melden haben.
        let repo = Repo::open(&root).unwrap();
        assert!(find_secrets(&repo).unwrap().is_empty());

        let runner = PatientRunner::new(Arc::default(), Duration::from_secs(120));
        let checks = detect_checks(&root);
        assert_eq!(checks.len(), 1, "{checks:?}");
        let out = runner.run_in(&root, "npm", &["run", "test"]).unwrap();
        assert!(out.success, "{}\n{}", out.stdout, out.stderr);
        assert!(repo.status().unwrap().is_empty());
    }
}

#[test]
fn baustein_kommt_nur_in_ein_leeres_projekt() {
    let dir = TempDir::new().unwrap();
    let request = NewProject {
        kind: ProjectKind::App,
        parent: dir.path().to_path_buf(),
        name: "Leer".into(),
        starter: StarterTemplate::Blank,
        design: None,
    };
    let root = create_project(&request, &NoRunner, None, &Template::game_studios())
        .unwrap()
        .path;
    let guide = root.join("AGENTS.md");
    let own = fs::read_to_string(&guide).unwrap() + "\nEigene Regel.\n";
    fs::write(&guide, own).unwrap();
    assert_eq!(Block::of(&root), None);

    assert!(add_block(&root, "Leer", Block::Login).unwrap());
    assert_eq!(Block::of(&root), Some(Block::Login));
    let text = fs::read_to_string(&guide).unwrap();
    assert!(!text.contains("not chosen yet"));
    for kept in ["npm start", "## Design", "## Rules", "Eigene Regel."] {
        assert!(text.contains(kept), "{kept}");
    }
    let ignored = fs::read_to_string(root.join(".gitignore")).unwrap();
    assert!(ignored.contains("node_modules/") && ignored.contains("\ndata/\n"));
    assert!(!add_block(&root, "Leer", Block::Data).unwrap());
    assert_eq!(Block::of(&root), Some(Block::Login));
}
