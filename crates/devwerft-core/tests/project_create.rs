//! Verhaltenstests für die Projekt-Anlage: leere App, Spiel aus einer lokalen
//! Vorlage mit echtem `git clone` und Aufräumen nach Fehlern.

use std::fs;
use std::path::Path;
use std::process::Command;

use devwerft_core::care::{DirRunner, SystemDirRunner};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::git::Repo;
use devwerft_core::project::{
    CreateError, NewProject, ProjectKind, StarterTemplate, Template, create_project, project_kind,
    validate_name,
};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Vorlage")
        .env("GIT_AUTHOR_EMAIL", "vorlage@example.org")
        .env("GIT_COMMITTER_NAME", "Vorlage")
        .env("GIT_COMMITTER_EMAIL", "vorlage@example.org")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?}");
}

/// Baut eine kleine Game-Studios-ähnliche Vorlage mit Tag als lokales Repo.
fn template_repo(root: &Path) -> Template {
    let src = root.join("vorlage");
    fs::create_dir_all(src.join(".claude/skills/design-system")).unwrap();
    fs::write(
        src.join("CLAUDE.md"),
        "# Studio\n\nCollaboration protocol.\n",
    )
    .unwrap();
    fs::write(src.join("LICENSE"), "MIT License\n").unwrap();
    fs::write(src.join("project.yaml"), "schema_version: 1\n").unwrap();
    fs::write(src.join(".gitignore"), "project.local.yaml\n").unwrap();
    fs::write(src.join("project.local.yaml"), "geheim: ja\n").unwrap();
    fs::write(
        src.join(".claude/skills/design-system/SKILL.md"),
        "---\nname: design-system\n---\n",
    )
    .unwrap();
    git(&src, &["init", "-q", "-b", "main"]);
    git(&src, &["add", "."]);
    git(&src, &["commit", "-q", "-m", "v1"]);
    git(&src, &["tag", "v1.3.0"]);
    fs::write(src.join("NACH-DEM-TAG.md"), "neu\n").unwrap();
    git(&src, &["add", "."]);
    git(&src, &["commit", "-q", "-m", "v2"]);
    Template {
        name: "Claude Code Game Studios".into(),
        version: "v1.3.0".into(),
        source: src.display().to_string(),
    }
}

fn request(kind: ProjectKind, parent: &Path, name: &str) -> NewProject {
    NewProject {
        kind,
        parent: parent.to_path_buf(),
        name: name.into(),
        starter: StarterTemplate::Blank,
        design: None,
    }
}

/// Darf nie aufgerufen werden.
struct NoRunner;
impl DirRunner for NoRunner {
    fn run_in(&self, _: &Path, program: &str, _: &[&str]) -> Result<CommandOutput, RunError> {
        panic!("{program} sollte nicht laufen");
    }
}

/// Simuliert einen Abbruch mitten im Klonen.
struct BrokenClone;
impl DirRunner for BrokenClone {
    fn run_in(&self, _: &Path, _: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let target = Path::new(args.last().unwrap());
        fs::create_dir_all(target.join(".git")).unwrap();
        Ok(CommandOutput {
            success: false,
            stdout: String::new(),
            stderr: "Cloning…\nfatal: Remote branch v1.3.0 not found in upstream origin".into(),
        })
    }
}

#[test]
fn namen_werden_geprueft() {
    assert_eq!(validate_name("  Mein Spiel  ").unwrap(), "Mein Spiel");
    assert_eq!(validate_name("   "), Err(CreateError::EmptyName));
    for bad in ["a/b", "a\\b", "x:y", "frage?", "..", "punkt.", "tab\tname"] {
        assert_eq!(validate_name(bad), Err(CreateError::InvalidName), "{bad}");
    }
    assert_eq!(
        validate_name(&"x".repeat(101)),
        Err(CreateError::NameTooLong)
    );
}

#[test]
fn app_bekommt_repo_agents_und_kennzeichnung() {
    let dir = TempDir::new().unwrap();
    let created = create_project(
        &request(ProjectKind::App, dir.path(), "Shop"),
        &NoRunner,
        None,
        &Template::game_studios(),
    )
    .unwrap();
    let path = dir.path().join("Shop");
    assert_eq!(created.path, path);
    assert_eq!(created.template, None);
    assert_eq!(
        fs::read_to_string(path.join("README.md")).unwrap(),
        "# Shop\n"
    );
    assert!(
        fs::read_to_string(path.join("AGENTS.md"))
            .unwrap()
            .contains("ECC")
    );
    assert!(
        fs::read_to_string(path.join(".gitignore"))
            .unwrap()
            .contains(".env")
    );
    assert_eq!(project_kind(&path), Some(ProjectKind::App));

    let repo = Repo::open(&path).unwrap();
    assert_eq!(repo.info().unwrap().head_branch.as_deref(), Some("main"));
    assert!(repo.status().unwrap().is_empty(), "alles committet");
    let log = repo.log(5).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].summary, "chore: Projekt angelegt");
}

#[test]
fn spiel_klont_vorlage_in_fester_version_mit_frischer_historie() {
    let dir = TempDir::new().unwrap();
    let template = template_repo(dir.path());
    let parent = dir.path().join("projekte");
    fs::create_dir(&parent).unwrap();

    let created = create_project(
        &request(ProjectKind::Game, &parent, "Sternenjäger"),
        &SystemDirRunner,
        Some("git"),
        &template,
    )
    .unwrap();
    let path = parent.join("Sternenjäger");
    assert_eq!(created.template.as_ref(), Some(&template));

    // Stand des Tags, nicht des neuesten Commits.
    assert!(path.join("project.yaml").is_file());
    assert!(path.join("LICENSE").is_file(), "MIT-Hinweis bleibt");
    assert!(!path.join("NACH-DEM-TAG.md").exists());

    let agents = fs::read_to_string(path.join("AGENTS.md")).unwrap();
    assert!(agents.contains("## The studio leads"));
    assert!(agents.contains(".claude/skills/design-system/SKILL.md"));
    assert!(agents.contains("`code-review` means ECC's review"));
    let claude = fs::read_to_string(path.join("CLAUDE.md")).unwrap();
    assert!(claude.starts_with("# Studio"), "Vorlage bleibt erhalten");
    assert!(claude.trim_end().ends_with("@AGENTS.md"));
    assert_eq!(
        fs::read_to_string(path.join("GEMINI.md")).unwrap(),
        "@./AGENTS.md\n"
    );

    let marker = fs::read_to_string(path.join(".devwerft/project.json")).unwrap();
    assert!(marker.contains("\"kind\": \"game\""));
    assert!(marker.contains("\"version\": \"v1.3.0\""));
    assert_eq!(project_kind(&path), Some(ProjectKind::Game));

    let repo = Repo::open(&path).unwrap();
    let log = repo.log(5).unwrap();
    assert_eq!(log.len(), 1, "Historie der Vorlage ist weg");
    assert_eq!(
        log[0].summary,
        "chore: Spielprojekt aus Claude Code Game Studios v1.3.0 angelegt"
    );
    assert_eq!(created.commit, log[0].id);
    // Ignorierte Dateien der Vorlage landen nicht im ersten Commit.
    assert!(
        repo.status()
            .unwrap()
            .iter()
            .all(|c| c.path != "project.local.yaml")
    );
}

#[test]
fn fehlgeschlagenes_klonen_raeumt_auf() {
    let dir = TempDir::new().unwrap();
    let err = create_project(
        &request(ProjectKind::Game, dir.path(), "Kaputt"),
        &BrokenClone,
        Some("git"),
        &Template::game_studios(),
    )
    .unwrap_err();
    assert_eq!(
        err,
        CreateError::Template("fatal: Remote branch v1.3.0 not found in upstream origin".into())
    );
    assert!(!dir.path().join("Kaputt").exists());
}

#[test]
fn spiel_ohne_git_wird_abgelehnt() {
    let dir = TempDir::new().unwrap();
    let err = create_project(
        &request(ProjectKind::Game, dir.path(), "Ohne"),
        &NoRunner,
        None,
        &Template::game_studios(),
    )
    .unwrap_err();
    assert_eq!(err, CreateError::GitMissing);
}

#[test]
fn vorhandener_ordner_bleibt_unangetastet() {
    let dir = TempDir::new().unwrap();
    let existing = dir.path().join("Da");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("wichtig.txt"), "bleibt").unwrap();
    let err = create_project(
        &request(ProjectKind::App, dir.path(), "Da"),
        &NoRunner,
        None,
        &Template::game_studios(),
    )
    .unwrap_err();
    assert!(matches!(err, CreateError::AlreadyExists(_)));
    assert_eq!(
        fs::read_to_string(existing.join("wichtig.txt")).unwrap(),
        "bleibt"
    );
}

#[test]
fn fehlender_speicherort() {
    let dir = TempDir::new().unwrap();
    let err = create_project(
        &request(ProjectKind::App, &dir.path().join("gibtsnicht"), "X"),
        &NoRunner,
        None,
        &Template::game_studios(),
    )
    .unwrap_err();
    assert!(matches!(err, CreateError::MissingParent(_)));
}

#[test]
fn fehlendes_git_programm_meldet_git_fehlt() {
    let dir = TempDir::new().unwrap();
    let err = create_project(
        &request(ProjectKind::Game, dir.path(), "Spiel"),
        &SystemDirRunner,
        Some("git-gibt-es-nicht"),
        &Template::game_studios(),
    )
    .unwrap_err();
    assert_eq!(err, CreateError::GitMissing);
    assert!(!dir.path().join("Spiel").exists());
}
