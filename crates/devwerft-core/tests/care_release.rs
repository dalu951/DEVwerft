//! Verhaltenstests für Releases in einem echten temporären Repository.

use std::fs;
use std::path::Path;

use devwerft_core::care::{Bump, ReleaseError, create_release, plan_release};
use devwerft_core::git::Repo;
use tempfile::TempDir;

const DATUM: &str = "2026-12-18";

fn schreibe(dir: &Path, name: &str, inhalt: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, inhalt).unwrap();
}

fn commit(repo: &Repo, dir: &Path, datei: &str, nachricht: &str) {
    schreibe(dir, datei, nachricht);
    repo.stage(&[datei]).unwrap();
    repo.commit(nachricht).unwrap();
}

/// Rust- und npm-Projekt mit Version 1.2.0 und Tag v1.2.0.
fn projekt() -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test", "t@example.org").unwrap();
    let d = dir.path();
    schreibe(
        d,
        "Cargo.toml",
        "[package]\nname = \"shop\"\nversion = \"1.2.0\"\n\n[dependencies]\nserde = \"1.2.0\"\n",
    );
    schreibe(
        d,
        "Cargo.lock",
        "version = 4\n\n[[package]]\nname = \"shop\"\nversion = \"1.2.0\"\ndependencies = []\n",
    );
    schreibe(
        d,
        "package.json",
        "{\n  \"name\": \"shop\",\n  \"version\": \"1.2.0\"\n}\n",
    );
    schreibe(
        d,
        "package-lock.json",
        "{\n  \"name\": \"shop\",\n  \"version\": \"1.2.0\",\n  \"packages\": {\n    \"\": {\n      \"version\": \"1.2.0\"\n    }\n  }\n}\n",
    );
    schreibe(d, "app/tauri.conf.json", "{\n  \"version\": \"1.2.0\"\n}\n");
    schreibe(d, "alt/package.json", "{\n  \"version\": \"0.9.0\"\n}\n");
    repo.stage(&[
        "Cargo.toml",
        "Cargo.lock",
        "package.json",
        "package-lock.json",
        "app/tauri.conf.json",
        "alt/package.json",
    ])
    .unwrap();
    repo.commit("chore: Start").unwrap();
    repo.create_tag("v1.2.0", "v1.2.0").unwrap();
    (dir, repo)
}

#[test]
fn neue_funktion_hebt_die_zweite_stelle() {
    let (dir, repo) = projekt();
    commit(&repo, dir.path(), "a.txt", "feat(suche): Volltextsuche");
    commit(&repo, dir.path(), "b.txt", "fix: Absturz beim Start");
    commit(&repo, dir.path(), "c.txt", "chore: Aufräumen");

    let plan = plan_release(&repo, DATUM).unwrap();

    assert_eq!(plan.previous.as_deref(), Some("v1.2.0"));
    assert_eq!(plan.tag, "v1.3.0");
    assert_eq!(plan.bump, Some(Bump::Minor));
    assert_eq!(plan.entries.len(), 2);
    assert!(plan.notes.starts_with("## [1.3.0] – 2026-12-18\n"));
    assert!(plan.notes.contains("- **suche:** Volltextsuche ("));
    assert!(!plan.notes.contains("Aufräumen"));
    assert_eq!(
        plan.files,
        vec![
            "CHANGELOG.md",
            "Cargo.lock",
            "Cargo.toml",
            "app/tauri.conf.json",
            "package-lock.json",
            "package.json"
        ]
    );
}

#[test]
fn release_schreibt_changelog_versionen_commit_und_tag() {
    let (dir, repo) = projekt();
    commit(&repo, dir.path(), "a.txt", "fix: Absturz beim Start");
    let d = dir.path();

    let out = create_release(&repo, "v1.2.1", DATUM).unwrap();

    assert_eq!(out.tag, "v1.2.1");
    let read = |p: &str| fs::read_to_string(d.join(p)).unwrap();
    assert!(read("CHANGELOG.md").starts_with("# Changelog\n"));
    assert!(
        read("CHANGELOG.md")
            .contains("## [1.2.1] – 2026-12-18\n\n### Fehlerbehebungen\n\n- Absturz beim Start")
    );
    assert!(read("Cargo.toml").contains("version = \"1.2.1\""));
    assert!(read("Cargo.toml").contains("serde = \"1.2.0\""));
    assert!(read("Cargo.lock").contains("version = \"1.2.1\""));
    assert_eq!(read("package-lock.json").matches("1.2.1").count(), 2);
    assert!(read("app/tauri.conf.json").contains("1.2.1"));
    assert!(read("alt/package.json").contains("0.9.0"));
    assert!(repo.status().unwrap().is_empty());
    assert_eq!(repo.log(1).unwrap()[0].summary, "chore(release): v1.2.1");
    assert!(repo.tags().unwrap().iter().any(|t| t.name == "v1.2.1"));

    // Danach gibt es nichts mehr zu veröffentlichen.
    assert!(matches!(
        plan_release(&repo, DATUM),
        Err(ReleaseError::NothingToRelease(_))
    ));
}

#[test]
fn zweites_release_ergaenzt_das_changelog_oben() {
    let (dir, repo) = projekt();
    commit(&repo, dir.path(), "a.txt", "fix: erstes");
    create_release(&repo, "v1.2.1", DATUM).unwrap();
    commit(&repo, dir.path(), "b.txt", "feat!: neue API");

    let plan = plan_release(&repo, DATUM).unwrap();
    assert_eq!(plan.tag, "v2.0.0");
    create_release(&repo, "v2.0.0", DATUM).unwrap();

    let log = fs::read_to_string(dir.path().join("CHANGELOG.md")).unwrap();
    let neu = log.find("## [2.0.0]").unwrap();
    let alt = log.find("## [1.2.1]").unwrap();
    assert!(neu < alt);
    assert!(log.contains("### Achtung: nicht abwärtskompatibel"));
}

#[test]
fn erstes_release_uebernimmt_die_manifest_version() {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test", "t@example.org").unwrap();
    schreibe(dir.path(), "package.json", "{\"version\": \"0.3.0\"}");
    repo.stage(&["package.json"]).unwrap();
    repo.commit("feat: Anfang").unwrap();

    let plan = plan_release(&repo, DATUM).unwrap();
    assert_eq!(plan.tag, "v0.3.0");
    assert_eq!(plan.previous, None);
    assert_eq!(plan.files, vec!["CHANGELOG.md"]);
}

#[test]
fn veralteter_plan_und_ungesicherte_aenderungen_werden_abgelehnt() {
    let (dir, repo) = projekt();
    commit(&repo, dir.path(), "a.txt", "fix: eins");
    assert!(matches!(
        create_release(&repo, "v9.9.9", DATUM),
        Err(ReleaseError::Outdated { .. })
    ));
    schreibe(dir.path(), "Cargo.toml", "kaputt");
    assert!(matches!(
        create_release(&repo, "v1.2.1", DATUM),
        Err(ReleaseError::DirtyWorktree)
    ));
}
