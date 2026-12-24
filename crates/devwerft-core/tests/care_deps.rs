//! Verhaltenstests für Abhängigkeiten: Erkennung, Prüfung und Aktualisierung
//! mit einem nachgebauten Paketwerkzeug.

#[path = "common/registry.rs"]
mod registry;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::care::{
    Cooldown, DepsError, DirRunner, Ecosystem, Inspector, Project, UpdateKind, check_outdated,
    detect_projects, update_all,
};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::git::Repo;
use registry::{Registry, now};
use tempfile::TempDir;

#[path = "common/lines.rs"]
mod lines;
use lines::text;

/// Führt nichts aus, sondern ruft für jeden Aufruf eine Aktion auf.
struct FakeTool<F: Fn(&Path, &str, &[&str]) -> Result<CommandOutput, RunError>> {
    action: F,
    calls: RefCell<Vec<(PathBuf, String)>>,
}

impl<F: Fn(&Path, &str, &[&str]) -> Result<CommandOutput, RunError>> DirRunner for FakeTool<F> {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        self.calls
            .borrow_mut()
            .push((dir.to_path_buf(), format!("{program} {}", args.join(" "))));
        (self.action)(dir, program, args)
    }
}

const OLD: i64 = 10_000;

fn registry() -> Registry {
    Registry::default()
        .package("crates.io", "serde", &[("1.0.1", OLD), ("1.0.2", OLD)])
        .package("npm", "vite", &[("8.0.1", OLD), ("8.0.2", OLD)])
}

fn inspector(registry: &Registry) -> Inspector<'_> {
    Inspector::new(registry, Cooldown::default(), now())
}

fn ok(stdout: &str, stderr: &str) -> Result<CommandOutput, RunError> {
    Ok(CommandOutput {
        success: true,
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

fn repo_mit_cargo() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    git2::Repository::init(dir.path())
        .unwrap()
        .set_head("refs/heads/main")
        .unwrap();
    let repo = Repo::open(dir.path()).unwrap();
    repo.set_identity("Test", "t@example.org").unwrap();
    fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    fs::write(dir.path().join("Cargo.lock"), "version = 4\n").unwrap();
    repo.stage(&["Cargo.toml", "Cargo.lock"]).unwrap();
    repo.commit("chore: Start").unwrap();
    (dir, repo)
}

#[test]
fn erkennt_oekosysteme_und_ueberspringt_workspace_mitglieder() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    for (path, inhalt) in [
        ("Cargo.toml", ""),
        ("Cargo.lock", ""),
        ("package.json", "{}"),
        ("package-lock.json", "{}"),
        ("src-tauri/Cargo.toml", ""),
        ("web/package.json", "{}"),
        ("web/pnpm-lock.yaml", ""),
        ("tools/go.mod", "module x"),
        ("node_modules/foo/package.json", "{}"),
        ("docs/pyproject.toml", ""),
        ("py/pyproject.toml", ""),
        ("py/uv.lock", ""),
        ("py/teil/pyproject.toml", ""),
        ("py/fremd/pyproject.toml", ""),
        ("py/fremd/poetry.lock", ""),
    ] {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, inhalt).unwrap();
    }

    let projects = detect_projects(root);
    let found: Vec<(Ecosystem, &str)> = projects
        .iter()
        .map(|p| (p.ecosystem, p.dir.as_str()))
        .collect();
    assert_eq!(
        found,
        vec![
            (Ecosystem::Cargo, ""),
            (Ecosystem::Npm, ""),
            (Ecosystem::Python, "docs"),
            (Ecosystem::Python, "py"),
            (Ecosystem::Python, "py/fremd"),
            (Ecosystem::Go, "tools"),
            (Ecosystem::Pnpm, "web"),
        ]
    );
}

#[test]
fn pruefung_nutzt_das_werkzeug_im_projektordner() {
    let dir = TempDir::new().unwrap();
    let tool = FakeTool {
        action: |_: &Path, _: &str, _: &[&str]| {
            ok(
                "",
                "    Updating serde v1.0.1 -> v1.0.2\n   Unchanged rand v0.8.5 (available: v0.9.0)\n",
            )
        },
        calls: RefCell::default(),
    };
    let project = Project {
        ecosystem: Ecosystem::Cargo,
        dir: "app".into(),
    };
    let list = check_outdated(dir.path(), &project, &tool, &inspector(&registry())).unwrap();

    assert_eq!(list.len(), 2);
    assert_eq!(list[0].kind, UpdateKind::Compatible);
    let (ordner, befehl) = tool.calls.borrow()[0].clone();
    assert_eq!(ordner, dir.path().join("app"));
    assert_eq!(befehl, "cargo update --dry-run --verbose");
}

#[test]
fn fehlendes_werkzeug_wird_verstaendlich_gemeldet() {
    let dir = TempDir::new().unwrap();
    let tool = FakeTool {
        action: |_: &Path, p: &str, _: &[&str]| Err(RunError::NotFound(p.into())),
        calls: RefCell::default(),
    };
    let project = Project {
        ecosystem: Ecosystem::Go,
        dir: String::new(),
    };
    let err = check_outdated(dir.path(), &project, &tool, &inspector(&registry())).unwrap_err();
    assert!(matches!(err, DepsError::ToolMissing(t) if t == "go"));
}

#[test]
fn npm_outdated_mit_status_eins_ist_kein_fehler() {
    let dir = TempDir::new().unwrap();
    let tool = FakeTool {
        action: |_: &Path, _: &str, _: &[&str]| {
            Ok(CommandOutput {
                success: false,
                stdout: r#"{"vite": {"current": "8.0.1", "wanted": "8.0.2", "latest": "8.0.2"}}"#
                    .into(),
                stderr: String::new(),
            })
        },
        calls: RefCell::default(),
    };
    let project = Project {
        ecosystem: Ecosystem::Npm,
        dir: String::new(),
    };
    let list = check_outdated(dir.path(), &project, &tool, &inspector(&registry())).unwrap();
    assert_eq!(list[0].target, "8.0.2");
}

#[test]
fn aktualisierung_landet_als_commit_auf_eigenem_branch() {
    let (dir, repo) = repo_mit_cargo();
    let tool = FakeTool {
        action: |d: &Path, _: &str, _: &[&str]| {
            fs::write(d.join("Cargo.lock"), "version = 4\n# neu\n").unwrap();
            ok("", "")
        },
        calls: RefCell::default(),
    };
    let projects = detect_projects(dir.path());

    let outcome = update_all(
        &repo,
        &projects,
        "pflege/abhaengigkeiten",
        &tool,
        &inspector(&registry()),
    )
    .unwrap();

    assert_eq!(outcome.files, vec!["Cargo.lock".to_string()]);
    assert_eq!(
        repo.info().unwrap().head_branch.as_deref(),
        Some("pflege/abhaengigkeiten")
    );
    assert!(repo.status().unwrap().is_empty());
    assert!(repo.log(1).unwrap()[0].summary.starts_with("chore(deps):"));
}

#[test]
fn ohne_aenderungen_wird_alles_zurueckgenommen() {
    let (dir, repo) = repo_mit_cargo();
    let tool = FakeTool {
        action: |_: &Path, _: &str, _: &[&str]| ok("", ""),
        calls: RefCell::default(),
    };
    let err = update_all(
        &repo,
        &detect_projects(dir.path()),
        "pflege/x",
        &tool,
        &inspector(&registry()),
    )
    .unwrap_err();

    assert!(matches!(err, DepsError::NothingToUpdate));
    assert_eq!(repo.info().unwrap().head_branch.as_deref(), Some("main"));
    assert!(
        !repo
            .branches()
            .unwrap()
            .iter()
            .any(|b| b.name == "pflege/x")
    );
}

#[test]
fn fehler_des_werkzeugs_stellt_den_alten_stand_her() {
    let (dir, repo) = repo_mit_cargo();
    let tool = FakeTool {
        action: |d: &Path, _: &str, _: &[&str]| {
            fs::write(d.join("Cargo.lock"), "kaputt").unwrap();
            fs::write(d.join("neu.tmp"), "x").unwrap();
            Ok(CommandOutput {
                success: false,
                stdout: String::new(),
                stderr: "error: failed to select a version\n".into(),
            })
        },
        calls: RefCell::default(),
    };
    let err = update_all(
        &repo,
        &detect_projects(dir.path()),
        "pflege/y",
        &tool,
        &inspector(&registry()),
    )
    .unwrap_err();

    assert!(matches!(err, DepsError::Tool { message, .. } if message.contains("failed to select")));
    assert_eq!(repo.info().unwrap().head_branch.as_deref(), Some("main"));
    assert_eq!(text(dir.path().join("Cargo.lock")), "version = 4\n");
    assert!(!dir.path().join("neu.tmp").exists());
    assert!(repo.status().unwrap().is_empty());
}

#[test]
fn ungesicherte_aenderungen_verhindern_die_aktualisierung() {
    let (dir, repo) = repo_mit_cargo();
    fs::write(dir.path().join("Cargo.toml"), "geaendert").unwrap();
    let tool = FakeTool {
        action: |_: &Path, _: &str, _: &[&str]| ok("", ""),
        calls: RefCell::default(),
    };
    let err = update_all(
        &repo,
        &detect_projects(dir.path()),
        "pflege/z",
        &tool,
        &inspector(&registry()),
    )
    .unwrap_err();
    assert!(matches!(err, DepsError::DirtyWorktree));
    assert!(tool.calls.borrow().is_empty());
}
