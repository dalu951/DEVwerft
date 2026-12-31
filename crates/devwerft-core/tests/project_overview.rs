//! Startseite eines Projekts: Git-Stand, Roadmap-Fortschritt, Pflege-Hinweise.

use std::fs;
use std::path::Path;

use chrono::NaiveDate;
use devwerft_core::care::RELEASE_AFTER_COMMITS;
use devwerft_core::project::{HintArea, overview};
use devwerft_core::roadmap::{Goal, Phase, Roadmap, Severity, Task, TaskStatus, draft_path, store};
use git2::{Repository, Signature, Time};
use tempfile::TempDir;

const DAY: i64 = 86_400;
const NOW: i64 = 1_800_000_000;

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, 1, 11).unwrap()
}

fn commit(repo: &Repository, file: &str, message: &str, time: i64) -> git2::Oid {
    let root = repo.workdir().unwrap();
    fs::write(root.join(file), message).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(file)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::new("Test", "test@example.org", &Time::new(time, 0)).unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    let parents: Vec<_> = parent.iter().collect();
    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)
        .unwrap()
}

fn init(dir: &Path) -> Repository {
    let mut opts = git2::RepositoryInitOptions::new();
    opts.initial_head("main").unwrap();
    Repository::init_opts(dir, &opts).unwrap()
}

#[test]
fn ordner_ohne_git_und_roadmap_ist_leer() {
    let dir = TempDir::new().unwrap();
    let out = overview(dir.path(), today(), NOW);
    assert!(out.git.is_none());
    assert!(out.roadmap.is_none());
    assert!(out.hints.is_empty());
}

#[test]
fn git_stand_mit_aenderungen_und_nur_lokal() {
    let dir = TempDir::new().unwrap();
    let repo = init(dir.path());
    commit(&repo, "a.txt", "feat: start", NOW - DAY);
    fs::write(dir.path().join("neu.txt"), "x").unwrap();

    let out = overview(dir.path(), today(), NOW);

    let git = out.git.unwrap();
    assert_eq!(git.branch.as_deref(), Some("main"));
    assert_eq!(git.changes, 1);
    assert!(!git.has_remote);
    assert_eq!(git.last_commit.unwrap().summary, "feat: start");
    assert!(
        out.hints
            .iter()
            .any(|h| h.area == HintArea::Git && h.text.contains("nur lokal"))
    );
}

#[test]
fn alte_branches_und_faelliges_release() {
    let dir = TempDir::new().unwrap();
    let repo = init(dir.path());
    let first = commit(&repo, "a.txt", "feat: start", NOW - 90 * DAY);
    repo.branch("alt", &repo.find_commit(first).unwrap(), false)
        .unwrap();
    repo.tag_lightweight(
        "v0.1.0",
        repo.find_commit(first).unwrap().as_object(),
        false,
    )
    .unwrap();
    for n in 0..RELEASE_AFTER_COMMITS {
        commit(&repo, "a.txt", &format!("fix: schritt {n}"), NOW - DAY);
    }

    let out = overview(dir.path(), today(), NOW);

    let areas: Vec<_> = out.hints.iter().map(|h| h.area).collect();
    assert!(areas.contains(&HintArea::Branches), "{:?}", out.hints);
    let release = out
        .hints
        .iter()
        .find(|h| h.area == HintArea::Releases)
        .expect("Release-Hinweis");
    assert!(release.text.starts_with(&RELEASE_AFTER_COMMITS.to_string()));
}

#[test]
fn wenige_commits_seit_release_kein_hinweis() {
    let dir = TempDir::new().unwrap();
    let repo = init(dir.path());
    let first = commit(&repo, "a.txt", "feat: start", NOW - DAY);
    repo.tag_lightweight(
        "v1.0.0",
        repo.find_commit(first).unwrap().as_object(),
        false,
    )
    .unwrap();
    commit(&repo, "a.txt", "fix: eins", NOW);
    let out = overview(dir.path(), today(), NOW);
    assert!(!out.hints.iter().any(|h| h.area == HintArea::Releases));
}

fn roadmap() -> Roadmap {
    let mut r = Roadmap::new("Shop", NaiveDate::from_ymd_opt(2027, 1, 4).unwrap());
    r.goals = vec![
        Goal {
            label: "Erstes Release".into(),
            date: Some(NaiveDate::from_ymd_opt(2027, 3, 1).unwrap()),
            detail: String::new(),
            primary: false,
        },
        Goal {
            label: "Vorbei".into(),
            date: Some(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
            detail: String::new(),
            primary: true,
        },
    ];
    r.phases = vec![Phase::new("P1", "Grundlage", "steht")];
    let mut done = Task::new("T1", "P1", "Gerüst", 8.0);
    done.status = TaskStatus::Done;
    let mut running = Task::new("T2", "P1", "Katalog", 8.0);
    running.status = TaskStatus::InProgress;
    let mut blocked = Task::new("T3", "P1", "Zahlung", 8.0);
    blocked.status = TaskStatus::Blocked;
    r.tasks = vec![done, running, blocked, Task::new("T4", "P1", "Doku", 8.0)];
    r
}

#[test]
fn roadmap_fortschritt_naechstes_ziel_und_aufgaben() {
    let dir = TempDir::new().unwrap();
    store::save(dir.path(), &roadmap()).unwrap();

    let out = overview(dir.path(), today(), NOW);

    let summary = out.roadmap.unwrap();
    assert_eq!(summary.title, "Shop");
    assert_eq!(
        (
            summary.tasks_done,
            summary.tasks_total,
            summary.in_progress,
            summary.blocked
        ),
        (1, 4, 1, 1)
    );
    assert!(
        summary.progress > 0.2 && summary.progress < 0.3,
        "{}",
        summary.progress
    );
    assert_eq!(summary.next_goal.unwrap().label, "Erstes Release");
    assert_eq!(
        summary.next_tasks.first().map(|t| t.id.as_str()),
        Some("T2")
    );
    assert!(!summary.draft_pending);
}

#[test]
fn entwurf_und_blockiertes_werden_gemeldet() {
    let dir = TempDir::new().unwrap();
    store::save(dir.path(), &roadmap()).unwrap();
    fs::create_dir_all(draft_path(dir.path()).parent().unwrap()).unwrap();
    fs::write(draft_path(dir.path()), "{}").unwrap();

    let out = overview(dir.path(), today(), NOW);

    assert!(out.roadmap.as_ref().unwrap().draft_pending);
    let roadmap_hints: Vec<_> = out
        .hints
        .iter()
        .filter(|h| h.area == HintArea::Roadmap)
        .collect();
    assert!(roadmap_hints.iter().any(|h| h.text.contains("entwurf")));
    assert!(roadmap_hints.iter().all(|h| h.severity != Severity::Info));
    // Wichtigstes zuerst.
    let order: Vec<_> = out.hints.iter().map(|h| h.severity).collect();
    let mut sorted = order.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(order, sorted);
}
