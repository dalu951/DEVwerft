//! Mitlaufen: Abgleich mit Git und PRs, Selbstkontrolle.

use chrono::NaiveDate;
use devwerft_core::roadmap::{
    Activity, Capacity, Decision, Evidence, EvidenceKind, OpenPr, Phase, Roadmap, Severity, Stage,
    Task, TaskCommit, TaskStatus, check, collect, schedule, sync, task_for_branch, task_ids,
};
use git2::{Repository, Signature, Time};

fn d(m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, day).unwrap()
}

fn roadmap() -> Roadmap {
    let mut r = Roadmap::new("Plan", d(1, 4));
    r.capacity = Capacity {
        hours_per_week: 40.0,
        days_per_week: 5,
        buffer: 0.0,
    };
    r.stages = vec![Stage {
        id: 1,
        short: "Stufe 1".into(),
        label: String::new(),
        date: Some(d(1, 8)),
        detail: String::new(),
    }];
    let mut p = Phase::new("P1", "Grundlage", "steht");
    p.stage = Some(1);
    r.phases = vec![p];
    r.tasks = vec![
        Task::new("T1", "P1", "Gerüst", 8.0),
        Task::new("T1-A", "P1", "Logo", 4.0),
        Task::new("T2", "P1", "CI", 8.0),
        Task::new("T3", "P1", "Doku", 8.0),
    ];
    r
}

fn commit(sha: &str, date: NaiveDate, tasks: &[&str], on_default: bool) -> TaskCommit {
    TaskCommit {
        sha: sha.into(),
        date,
        tasks: tasks.iter().map(|t| t.to_string()).collect(),
        on_default,
    }
}

#[test]
fn liest_aufgaben_zeilen_aus_commits() {
    let msg = "feat: Gerüst\n\nText\n\nRoadmap-Task: T1, T2\nroadmap-task: T3\nCo-Authored-By: x";
    assert_eq!(task_ids(msg), ["T1", "T2", "T3"]);
    assert!(task_ids("feat: nichts\n\nRoadmap: T1").is_empty());
    assert!(task_ids("Roadmap-Task:").is_empty());
}

#[test]
fn ordnet_branches_der_laengsten_passenden_id_zu() {
    let r = roadmap();
    assert_eq!(task_for_branch(&r, "roadmap/t1-geruest"), Some("T1"));
    assert_eq!(task_for_branch(&r, "roadmap/t1-a-logo"), Some("T1-A"));
    assert_eq!(task_for_branch(&r, "roadmap/t2"), Some("T2"));
    assert_eq!(task_for_branch(&r, "roadmap/t22-x"), None);
    assert_eq!(task_for_branch(&r, "feat/t1"), None);
}

#[test]
fn abgleich_setzt_status_und_belege() {
    let mut r = roadmap();
    let activity = Activity {
        commits: vec![
            commit("aaa", d(1, 4), &["T1"], false),
            commit("bbb", d(1, 5), &["T1"], true),
            commit("ccc", d(1, 6), &["T2"], true),
        ],
        branches: vec!["roadmap/t3-doku".into(), "roadmap/unbekannt".into()],
        open_prs: vec![OpenPr {
            number: 7,
            title: "[T2] CI nachschärfen".into(),
            url: "https://example.org/pr/7".into(),
            head: "feat/ci".into(),
        }],
    };
    let changes = sync(&mut r, &activity, d(1, 7));
    assert_eq!(changes.len(), 3, "{changes:?}");

    let t1 = r.task("T1").unwrap();
    assert_eq!(t1.status, TaskStatus::Done);
    assert_eq!((t1.started, t1.finished), (Some(d(1, 4)), Some(d(1, 5))));
    assert_eq!(t1.evidence.len(), 2);

    // T2 hat einen Commit im Hauptbranch, aber noch einen offenen PR.
    let t2 = r.task("T2").unwrap();
    assert_eq!(t2.status, TaskStatus::InProgress);
    assert_eq!(t2.branch.as_deref(), Some("feat/ci"));
    assert!(
        t2.evidence
            .iter()
            .any(|e| e.kind == EvidenceKind::PullRequest && e.note == "#7 [T2] CI nachschärfen")
    );

    let t3 = r.task("T3").unwrap();
    assert_eq!(t3.status, TaskStatus::InProgress);
    assert_eq!(t3.started, Some(d(1, 7)));
    assert_eq!(t3.branch.as_deref(), Some("roadmap/t3-doku"));
    assert_eq!(r.task("T1-A").unwrap().status, TaskStatus::Open);
    assert!(
        r.history
            .last()
            .unwrap()
            .text
            .starts_with("Abgleich mit Git")
    );

    // Zweiter Lauf ändert nichts und dupliziert keine Belege.
    assert!(sync(&mut r, &activity, d(1, 8)).is_empty());
    assert_eq!(r.task("T1").unwrap().evidence.len(), 2);
}

#[test]
fn erledigtes_bleibt_erledigt_und_blockade_endet_mit_merge() {
    let mut r = roadmap();
    r.tasks[0].status = TaskStatus::Done;
    r.tasks[2].status = TaskStatus::Blocked;
    r.tasks[2].blocked_reason = Some("Zugang".into());
    let activity = Activity {
        commits: vec![commit("x", d(1, 6), &["T2"], true)],
        branches: vec!["roadmap/t1".into()],
        open_prs: vec![],
    };
    sync(&mut r, &activity, d(1, 7));
    assert_eq!(r.task("T1").unwrap().status, TaskStatus::Done);
    let t2 = r.task("T2").unwrap();
    assert_eq!(t2.status, TaskStatus::Done);
    assert!(t2.blocked_reason.is_none());
}

#[test]
fn sammelt_commits_und_branches_aus_dem_repository() {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    let sig = Signature::new("Test", "t@example.org", &Time::new(1_799_020_800, 0)).unwrap(); // 2027-01-04
    let tree = {
        let mut index = repo.index().unwrap();
        let id = index.write_tree().unwrap();
        repo.find_tree(id).unwrap()
    };
    let c1 = repo
        .commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    let c1 = repo.find_commit(c1).unwrap();
    let c2 = repo
        .commit(
            Some("HEAD"),
            &sig,
            &sig,
            "feat: Gerüst\n\nRoadmap-Task: T1",
            &tree,
            &[&c1],
        )
        .unwrap();
    let main = repo.head().unwrap().shorthand().unwrap().to_string();
    let c2 = repo.find_commit(c2).unwrap();
    repo.branch("roadmap/t2-ci", &c2, false).unwrap();
    let side = repo
        .commit(None, &sig, &sig, "wip\n\nRoadmap-Task: T2", &tree, &[&c2])
        .unwrap();
    repo.reference("refs/heads/roadmap/t2-ci", side, true, "test")
        .unwrap();

    let activity = collect(dir.path(), &main, 100).unwrap();
    assert_eq!(activity.branches, ["roadmap/t2-ci"]);
    assert_eq!(activity.commits.len(), 2);
    let t1 = activity.commits.iter().find(|c| c.tasks == ["T1"]).unwrap();
    assert!(t1.on_default);
    assert_eq!(t1.date, d(1, 4));
    let t2 = activity.commits.iter().find(|c| c.tasks == ["T2"]).unwrap();
    assert!(!t2.on_default);

    let mut r = roadmap();
    sync(&mut r, &activity, d(1, 5));
    assert_eq!(r.task("T1").unwrap().status, TaskStatus::Done);
    assert_eq!(r.task("T2").unwrap().status, TaskStatus::InProgress);

    assert!(collect(&dir.path().join("fehlt"), "main", 10).is_err());
}

#[test]
fn selbstkontrolle_findet_verzug_stockende_und_ueberfaellige_punkte() {
    let mut r = roadmap();
    r.deadline = Some(d(1, 8));
    r.tasks[0].status = TaskStatus::Done; // ohne Beleg
    r.tasks[1].status = TaskStatus::InProgress;
    r.tasks[1].started = Some(d(1, 4)); // 4 h geplant, läuft seit 10 Tagen
    r.tasks[2].status = TaskStatus::Blocked;
    r.tasks[2].blocked_reason = Some("Zugang fehlt".into());
    r.decisions = vec![Decision {
        question: "Wer testet?".into(),
        owner: String::new(),
        due: Some(d(1, 10)),
        impact: String::new(),
        answer: None,
        decided: None,
    }];
    r.phases.push(Phase::new("P2", "Später", "x"));
    let today = d(1, 14);
    let plan = schedule(&r, today).unwrap();
    let findings = check(&r, &plan, today);
    let texts: Vec<&str> = findings.iter().map(|f| f.text.as_str()).collect();
    assert_eq!(findings[0].severity, Severity::Critical, "{texts:?}");
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Stufe 1 wird nach heutigem Stand"))
    );
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Alle Aufgaben sind erst am"))
    );
    assert!(texts.contains(&"CI ist blockiert: Zugang fehlt"));
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Logo läuft seit 10 Tagen"))
    );
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("Offene Frage seit 10.01.2027"))
    );
    assert!(texts.contains(&"Gerüst ist erledigt, aber ohne Beleg"));
    assert!(texts.contains(&"Phase „Später“ hat noch keine Aufgaben"));
    assert_eq!(findings.last().unwrap().severity, Severity::Info);
}

#[test]
fn knappe_reserve_ist_eine_warnung() {
    let mut r = roadmap();
    r.stages[0].date = Some(d(1, 6));
    r.tasks.truncate(1);
    r.tasks[0].evidence.push(Evidence {
        kind: EvidenceKind::Manual,
        reference: "x".into(),
        note: String::new(),
    });
    let plan = schedule(&r, d(1, 4)).unwrap();
    let findings = check(&r, &plan, d(1, 4));
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].severity, Severity::Warning);
    assert_eq!(
        findings[0].text,
        "Stufe 1 hat nur noch 1 Arbeitstag Reserve"
    );
}
