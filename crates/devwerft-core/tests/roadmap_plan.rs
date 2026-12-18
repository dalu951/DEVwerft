//! Planung über das Harness: Auftrag, Entwurf prüfen, übernehmen, pflegen.

use std::fs;
use std::path::Path;

use chrono::NaiveDate;
use devwerft_core::roadmap::{
    Capacity, Evidence, EvidenceKind, Finding, Goal, Pause, PlanRequest, RoadmapError, Severity,
    TaskStatus, accept_draft, discard_draft, draft_path, has_draft, load_draft, maintenance_brief,
    planning_brief, refresh, store,
};

const DRAFT: &str = include_str!("fixtures/roadmap/entwurf.json");

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn request() -> PlanRequest {
    PlanRequest {
        title: "DEVwerft".into(),
        goals: vec![Goal {
            label: "Erste Version".into(),
            date: Some(d(2027, 2, 1)),
            detail: "Desktop für Linux, macOS, Windows".into(),
            primary: true,
        }],
        start: d(2026, 12, 14),
        deadline: Some(d(2027, 3, 31)),
        capacity: Capacity {
            hours_per_week: 30.0,
            days_per_week: 5,
            buffer: 0.2,
        },
        pauses: vec![Pause {
            label: "Weihnachten".into(),
            from: d(2026, 12, 21),
            to: d(2027, 1, 1),
        }],
        context: "Ein Entwickler, Open Source.".into(),
    }
}

fn write_draft(repo: &Path, text: &str) {
    fs::create_dir_all(repo.join(".devwerft")).unwrap();
    fs::write(draft_path(repo), text).unwrap();
}

#[test]
fn auftrag_enthaelt_vorgaben_regeln_und_format() {
    let brief = planning_brief(&request());
    assert!(brief.contains("„DEVwerft“"));
    assert!(brief.contains("- Erste Version bis 01.02.2027: Desktop für Linux, macOS, Windows"));
    assert!(brief.contains("Start 14.12.2026, spätestens fertig 31.03.2027"));
    assert!(brief.contains("30 Stunden pro Woche an 5 Tagen"));
    assert!(brief.contains("Pause: Weihnachten vom 21.12.2026 bis 01.01.2027"));
    assert!(brief.contains("Ein Entwickler, Open Source."));
    assert!(brief.contains("1 bis 8 Stunden"));
    assert!(brief.contains(".devwerft/roadmap-entwurf.json"));
    assert!(brief.contains("\"done_when\""));
    assert!(!brief.contains("ECC"));
}

#[test]
fn anfrage_wird_geprueft() {
    request().validate().unwrap();
    let mut r = request();
    r.title = " ".into();
    assert!(r.validate().is_err());
    let mut r = request();
    r.goals[0].label.clear();
    assert!(r.validate().is_err());
    let mut r = request();
    r.capacity.hours_per_week = 0.0;
    assert!(r.validate().is_err());
}

#[test]
fn entwurf_wird_mit_vorgaben_gerechnet_und_uebernommen() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        load_draft(dir.path(), Some(&request()), d(2026, 12, 14)),
        Err(RoadmapError::Io(_))
    ));
    // Der Entwurf behauptet Fortschritt, der neue Plan ignoriert das.
    let text = DRAFT.replace(
        r#""title": "Harness-Steuerung mit Sitzungen", "estimate_hours": 8"#,
        r#""title": "Harness-Steuerung mit Sitzungen", "estimate_hours": 8, "status": "in_progress""#,
    );
    write_draft(dir.path(), &text);
    let draft = load_draft(dir.path(), Some(&request()), d(2026, 12, 14)).unwrap();
    let r = &draft.roadmap;
    assert_eq!(r.meta.title, "DEVwerft");
    assert_eq!(r.capacity.hours_per_week, 30.0);
    assert_eq!(r.pauses.len(), 1);
    assert_eq!(r.goals[0].label, "Erste Version");
    assert_eq!(r.task("T-002").unwrap().status, TaskStatus::Open);
    assert_eq!(draft.added_tasks.len(), r.tasks.len());
    assert!(draft.removed_tasks.is_empty());
    // Termine sind gerechnet, die Pause wird übersprungen.
    let kern = r.phase("kern").unwrap();
    assert_eq!(kern.from, Some(d(2026, 12, 14)));
    let pflege = draft.schedule.phase("pflege").unwrap();
    assert!(pflege.from >= d(2027, 1, 4));
    assert_eq!(
        r.milestones
            .iter()
            .find(|g| g.label == "Desktop-Kern steht")
            .unwrap()
            .date,
        kern.to.unwrap()
    );

    accept_draft(dir.path(), &draft, d(2026, 12, 14)).unwrap();
    assert!(!draft_path(dir.path()).exists());
    let saved = store::load(dir.path()).unwrap().unwrap();
    assert_eq!(saved.meta.updated, Some(d(2026, 12, 14)));
    assert!(
        saved
            .history
            .last()
            .unwrap()
            .text
            .contains("19 neue Aufgaben")
    );
    discard_draft(dir.path()).unwrap();
}

#[test]
fn offener_entwurf_uebersteht_neustart_mit_vorgaben() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!has_draft(dir.path()));
    write_draft(dir.path(), DRAFT);
    assert!(has_draft(dir.path()));
    let first = load_draft(dir.path(), Some(&request()), d(2026, 12, 14)).unwrap();
    // Nach dem Neustart kennt die Oberfläche die Vorgaben nicht mehr.
    let again = load_draft(dir.path(), None, d(2026, 12, 14)).unwrap();
    assert_eq!(again, first);
    discard_draft(dir.path()).unwrap();
    assert!(!has_draft(dir.path()));
    assert!(
        !dir.path()
            .join(".devwerft/roadmap-entwurf-vorgaben.json")
            .exists()
    );
}

#[test]
fn neuer_entwurf_behaelt_fortschritt_und_erledigtes() {
    let dir = tempfile::tempdir().unwrap();
    write_draft(dir.path(), DRAFT);
    let first = load_draft(dir.path(), Some(&request()), d(2026, 12, 14)).unwrap();
    accept_draft(dir.path(), &first, d(2026, 12, 14)).unwrap();
    store::update(dir.path(), |r| {
        let t = r.task_mut("T-001")?;
        t.status = TaskStatus::Done;
        t.finished = Some(d(2026, 12, 15));
        t.evidence.push(Evidence {
            kind: EvidenceKind::PullRequest,
            reference: "https://example.org/pr/1".into(),
            note: String::new(),
        });
        r.stages[0].date = Some(d(2027, 2, 8));
        Ok(())
    })
    .unwrap();

    // Pflege-Entwurf ohne T-001 und mit neuer Aufgabe, eigenem Stufen-Termin.
    let text = DRAFT
        .replace(
            r#"{"id": "T-001", "phase": "kern", "title": "Tauri-Gerüst mit ECC-Manager", "estimate_hours": 8, "acceptance": ["App startet", "CI grün"]},"#,
            r#"{"id": "T-070", "phase": "kern", "title": "Neu", "estimate_hours": 2},"#,
        )
        .replace(r#""depends_on": ["T-001"]"#, "\"depends_on\": []")
        .replace(r#""date": "2027-02-01", "detail""#, r#""date": "2027-06-01", "detail""#);
    write_draft(dir.path(), &text);
    let draft = load_draft(dir.path(), None, d(2026, 12, 16)).unwrap();
    let t1 = draft.roadmap.task("T-001").unwrap();
    assert_eq!(t1.status, TaskStatus::Done);
    assert_eq!(t1.evidence.len(), 1);
    assert_eq!(draft.added_tasks, ["T-070"]);
    // Erledigtes kann nicht entfallen, es wird wieder aufgenommen.
    assert!(draft.removed_tasks.is_empty());
    assert_eq!(draft.roadmap.stages[0].date, Some(d(2027, 2, 8)));
    assert_eq!(draft.roadmap.capacity.hours_per_week, 30.0);
    assert!(draft.roadmap.history[0].text.starts_with("Plan übernommen"));
}

#[test]
fn pflegeauftrag_nennt_befunde_und_grenzen() {
    let dir = tempfile::tempdir().unwrap();
    write_draft(dir.path(), DRAFT);
    let draft = load_draft(dir.path(), Some(&request()), d(2026, 12, 14)).unwrap();
    let brief = maintenance_brief(
        &draft.roadmap,
        &[Finding {
            severity: Severity::Warning,
            text: "CI läuft seit 9 Tagen".into(),
            subject: None,
        }],
    );
    assert!(brief.contains("- Befund: CI läuft seit 9 Tagen"));
    assert!(brief.contains("Erledigte Aufgaben, Ziele, Stufen-Termine"));
    assert!(brief.contains(".devwerft/roadmap-aenderungen.json"));
    assert!(brief.contains("ohne ihn neu aufzustellen"));
    assert!(brief.contains("ab T-061"));
}

#[test]
fn kaputter_entwurf_meldet_formatfehler() {
    let dir = tempfile::tempdir().unwrap();
    write_draft(dir.path(), "{");
    assert!(matches!(
        load_draft(dir.path(), Some(&request()), d(2026, 12, 14)),
        Err(RoadmapError::Format(_))
    ));
    write_draft(
        dir.path(),
        &DRAFT.replace(r#""phase": "abo""#, r#""phase": "fehlt""#),
    );
    assert!(matches!(
        load_draft(dir.path(), Some(&request()), d(2026, 12, 14)),
        Err(RoadmapError::Invalid(_))
    ));
}

#[test]
fn pflegelauf_gleicht_mit_git_ab_und_speichert() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        refresh(dir.path(), vec![], d(2026, 12, 14)).unwrap_err(),
        RoadmapError::Missing
    );
    write_draft(dir.path(), DRAFT);
    let draft = load_draft(dir.path(), Some(&request()), d(2026, 12, 14)).unwrap();
    accept_draft(dir.path(), &draft, d(2026, 12, 14)).unwrap();

    let repo = git2::Repository::init(dir.path()).unwrap();
    let sig = git2::Signature::now("Test", "t@example.org").unwrap();
    let tree = repo
        .find_tree(repo.index().unwrap().write_tree().unwrap())
        .unwrap();
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "feat: Gerüst\n\nRoadmap-Task: T-001",
        &tree,
        &[],
    )
    .unwrap();

    let out = refresh(dir.path(), vec![], d(2027, 1, 4)).unwrap();
    assert!(out.changes.iter().any(|c| c.starts_with("T-001 erledigt")));
    assert_eq!(out.roadmap.task("T-001").unwrap().status, TaskStatus::Done);
    let saved = store::load(dir.path()).unwrap().unwrap();
    assert_eq!(saved.task("T-001").unwrap().status, TaskStatus::Done);
    assert!(out.schedule.facts.tasks_done == 1);

    // Zweiter Lauf am selben Tag ändert nichts mehr.
    let again = refresh(dir.path(), vec![], d(2027, 1, 4)).unwrap();
    assert!(again.changes.is_empty(), "{:?}", again.changes);
}
