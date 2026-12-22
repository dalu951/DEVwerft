//! Tests für Offline-Projektvorlagen (ADR-0037).

use std::fs;
use std::path::Path;

use devwerft_core::care::DirRunner;
use devwerft_core::design::{self, DesignChoice};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::git::Repo;
use devwerft_core::project::{
    NewProject, ProjectKind, StarterTemplate, Template, create_project, package_slug, starter_infos,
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
fn alle_sechs_vorlagen_sind_beschrieben() {
    let infos = starter_infos();
    assert_eq!(infos.len(), 6);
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
