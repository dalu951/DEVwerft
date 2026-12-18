//! Interaktive Änderungen, verschachtelte Aufgaben und integrierendes Nachplanen.

use chrono::NaiveDate;
use devwerft_core::roadmap::{
    Capacity, Change, Goal, Origin, Phase, Placement, Requirement, Roadmap, RoadmapError, Stage,
    Task, TaskStatus, affected_phases, apply_agent_changes, apply_changes, changes_path, edit,
    next_task_id, next_tasks, ripple_brief, schedule, store,
};

fn d(m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, day).unwrap()
}

/// Drei Phasen nacheinander, 8 h pro Tag ohne Puffer.
fn roadmap() -> Roadmap {
    let mut r = Roadmap::new("Plan", d(1, 4));
    r.capacity = Capacity {
        hours_per_week: 40.0,
        days_per_week: 5,
        buffer: 0.0,
    };
    r.goals = vec![Goal {
        label: "Go-Live".into(),
        date: Some(d(2, 1)),
        detail: String::new(),
        primary: true,
    }];
    r.stages = vec![Stage {
        id: 1,
        short: "Stufe 1".into(),
        label: String::new(),
        date: Some(d(2, 1)),
        detail: String::new(),
    }];
    for (i, id) in ["a", "b", "c"].iter().enumerate() {
        let mut p = Phase::new(id, &format!("Phase {id}"), "x");
        p.stage = Some(1);
        if i > 0 {
            p.depends_on = vec![["a", "b"][i - 1].into()];
        }
        r.phases.push(p);
    }
    r.tasks = vec![
        Task::new("T-001", "a", "A1", 8.0),
        Task::new("T-002", "b", "B1", 8.0),
        Task::new("T-003", "c", "C1", 8.0),
    ];
    r
}

fn add(id: &str, phase: &str, parent: Option<&str>, hours: f32) -> Change {
    let mut t = Task::new(id, phase, &format!("Neu {id}"), hours);
    t.parent = parent.map(str::to_string);
    Change::AddTask { task: t }
}

#[test]
fn unteraufgaben_sind_beliebig_tief_und_rollen_hoch() {
    let mut r = roadmap();
    apply_changes(
        &mut r,
        &[
            add("T-010", "b", Some("T-002"), 4.0),
            add("T-011", "b", Some("T-010"), 2.0),
            add("T-012", "b", Some("T-010"), 2.0),
        ],
        Origin::User,
        d(1, 4),
    )
    .unwrap();
    assert!(r.is_container("T-002") && r.is_container("T-010"));
    assert_eq!(r.ancestors("T-011").collect::<Vec<_>>(), ["T-010", "T-002"]);
    assert_eq!(
        r.leaves().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["T-001", "T-011", "T-012", "T-003"]
    );
    // Sammelpunkte zählen nicht als Aufwand: B dauert jetzt 4 statt 8 h.
    let plan = schedule(&r, d(1, 4)).unwrap();
    assert!(plan.task("T-002").is_none());
    assert_eq!(plan.facts.tasks_total, 4);
    assert_eq!(plan.phase("b").unwrap().to, d(1, 5));

    r.task_mut("T-011").unwrap().status = TaskStatus::Done;
    assert_eq!(r.rolled_status("T-002"), TaskStatus::InProgress);
    r.task_mut("T-012").unwrap().status = TaskStatus::Done;
    assert_eq!(r.rolled_status("T-002"), TaskStatus::Done);
    assert_eq!(r.rolled_status("T-001"), TaskStatus::Open);
}

#[test]
fn abhaengigkeit_auf_sammelpunkt_wartet_auf_alle_blaetter() {
    let mut r = roadmap();
    apply_changes(
        &mut r,
        &[
            add("T-010", "a", Some("T-001"), 2.0),
            add("T-011", "a", Some("T-001"), 2.0),
            add("T-020", "a", None, 1.0),
            Change::UpdateTask {
                id: "T-020".into(),
                title: None,
                description: None,
                acceptance: None,
                estimate_hours: None,
                depends_on: Some(vec!["T-001".into()]),
                priority: None,
                phase: None,
                parent: None,
            },
        ],
        Origin::User,
        d(1, 4),
    )
    .unwrap();
    assert_eq!(r.effective_deps("T-020"), ["T-010", "T-011"]);
    let ids: Vec<String> = next_tasks(&r, 10).into_iter().map(|t| t.id).collect();
    assert_eq!(ids, ["T-010", "T-011"]);
    r.task_mut("T-010").unwrap().status = TaskStatus::Done;
    r.task_mut("T-011").unwrap().status = TaskStatus::Done;
    assert_eq!(next_tasks(&r, 1)[0].id, "T-020");
    assert!(devwerft_core::roadmap::task_started(&mut r, "T-001", None, d(1, 4)).is_err());
}

#[test]
fn einschub_in_der_mitte_verschiebt_alles_danach() {
    let mut r = roadmap();
    let before = schedule(&r, d(1, 4)).unwrap();
    assert_eq!(before.phase("c").unwrap().to, d(1, 6));
    let applied = apply_changes(
        &mut r,
        &[add("T-004", "b", None, 16.0)],
        Origin::User,
        d(1, 4),
    )
    .unwrap();
    assert!(applied.needs_ripple);
    assert_eq!(applied.phases, ["b"]);
    let after = schedule(&r, d(1, 4)).unwrap();
    assert_eq!(after.phase("a").unwrap().to, d(1, 4));
    assert_eq!(after.phase("b").unwrap().to, d(1, 7));
    assert_eq!(after.phase("c").unwrap().to, d(1, 8));
    assert!(
        r.history
            .last()
            .unwrap()
            .text
            .starts_with("Geändert: Aufgabe T-004")
    );
}

#[test]
fn fehlerhafte_liste_aendert_nichts() {
    let mut r = roadmap();
    let original = r.clone();
    let err = apply_changes(
        &mut r,
        &[add("T-009", "a", None, 2.0), add("T-010", "zzz", None, 2.0)],
        Origin::User,
        d(1, 4),
    );
    assert!(err.is_err());
    assert_eq!(r, original);
    assert!(
        apply_changes(
            &mut r,
            &[add("T-001", "a", None, 1.0)],
            Origin::User,
            d(1, 4)
        )
        .is_err()
    );
    let cycle = add("T-005", "a", Some("T-005"), 1.0);
    assert!(apply_changes(&mut r, &[cycle], Origin::User, d(1, 4)).is_err());
    let wrong_phase = add("T-006", "c", Some("T-001"), 1.0);
    assert!(apply_changes(&mut r, &[wrong_phase], Origin::User, d(1, 4)).is_err());
}

#[test]
fn entfernen_haengt_abhaengigkeiten_und_unteraufgaben_um() {
    let mut r = roadmap();
    r.tasks[1].depends_on = vec!["T-001".into()];
    r.tasks.push({
        let mut t = Task::new("T-004", "b", "B2", 2.0);
        t.depends_on = vec!["T-002".into()];
        t
    });
    r.tasks.push({
        let mut t = Task::new("T-005", "b", "B1a", 2.0);
        t.parent = Some("T-002".into());
        t
    });
    // T-002 ist Sammelpunkt: entfernen hebt T-005 eine Ebene hoch.
    apply_changes(
        &mut r,
        &[Change::RemoveTask { id: "T-002".into() }],
        Origin::User,
        d(1, 4),
    )
    .unwrap();
    assert!(r.task("T-002").is_none());
    assert_eq!(r.task("T-004").unwrap().depends_on, ["T-001"]);
    assert_eq!(r.task("T-005").unwrap().parent, None);

    r.task_mut("T-001").unwrap().status = TaskStatus::Done;
    let err = apply_changes(
        &mut r,
        &[Change::RemoveTask { id: "T-001".into() }],
        Origin::User,
        d(1, 4),
    );
    assert!(matches!(err, Err(RoadmapError::AlreadyDone(_))));
}

#[test]
fn agent_darf_ziele_termine_und_erledigtes_nicht_aendern() {
    let mut r = roadmap();
    r.task_mut("T-001").unwrap().status = TaskStatus::Done;
    let goal = Change::UpdateGoal {
        index: 0,
        goal: Goal {
            label: "anders".into(),
            date: None,
            detail: String::new(),
            primary: true,
        },
    };
    assert!(apply_changes(&mut r, std::slice::from_ref(&goal), Origin::Agent, d(1, 4)).is_err());
    let stage = Change::UpdateStage {
        id: 1,
        label: None,
        detail: None,
        date: Some(d(3, 1)),
    };
    assert!(apply_changes(&mut r, std::slice::from_ref(&stage), Origin::Agent, d(1, 4)).is_err());
    let done = Change::UpdateTask {
        id: "T-001".into(),
        title: Some("x".into()),
        description: None,
        acceptance: None,
        estimate_hours: None,
        depends_on: None,
        priority: None,
        phase: None,
        parent: None,
    };
    assert!(matches!(
        apply_changes(&mut r, std::slice::from_ref(&done), Origin::Agent, d(1, 4)),
        Err(RoadmapError::AlreadyDone(_))
    ));
    // Der Nutzer darf all das.
    let applied = apply_changes(&mut r, &[goal, stage, done], Origin::User, d(1, 4)).unwrap();
    assert_eq!(applied.lines.len(), 3);
    assert_eq!(r.stages[0].date, Some(d(3, 1)));

    // Agenten-Änderungen lösen keine weitere Nachplanung aus.
    let applied = apply_changes(
        &mut r,
        &[add("T-009", "c", None, 2.0)],
        Origin::Agent,
        d(1, 4),
    )
    .unwrap();
    assert!(!applied.needs_ripple);
    assert!(
        r.history
            .last()
            .unwrap()
            .text
            .starts_with("Automatisch eingeplant")
    );
}

#[test]
fn phasen_ziele_und_katalog_aendern() {
    let mut r = roadmap();
    let mut p = Phase::new("b2", "Zwischenschritt", "y");
    p.depends_on = vec!["b".into()];
    let applied = apply_changes(
        &mut r,
        &[
            Change::AddPhase {
                phase: p,
                after: Some("b".into()),
            },
            Change::UpdatePhase {
                id: "c".into(),
                name: None,
                short: Some("C".into()),
                goal: Some("neu".into()),
                deliverables: Some(vec!["Liefer".into()]),
                done_when: None,
                depends_on: Some(vec!["b2".into()]),
                notes: None,
                lane: None,
                stage: None,
            },
            Change::AddGoal {
                goal: Goal {
                    label: "Zweites Ziel".into(),
                    date: None,
                    detail: String::new(),
                    primary: false,
                },
            },
            Change::RemoveGoal { index: 0 },
            Change::AddRequirement {
                group: "Neu".into(),
                requirement: Requirement {
                    text: "Export".into(),
                    placement: Placement::Stage(1),
                },
            },
        ],
        Origin::User,
        d(1, 4),
    )
    .unwrap();
    assert_eq!(applied.phases, ["b2", "c"]);
    assert_eq!(r.phases[2].id, "b2");
    assert_eq!(r.goals.len(), 1);
    assert_eq!(r.goals[0].label, "Zweites Ziel");
    assert_eq!(r.requirements[0].items[0].text, "Export");
    assert!(
        apply_changes(
            &mut r,
            &[Change::RemovePhase { id: "c".into() }],
            Origin::User,
            d(1, 4)
        )
        .is_err()
    );
    apply_changes(
        &mut r,
        &[Change::RemovePhase { id: "b2".into() }],
        Origin::User,
        d(1, 4),
    )
    .unwrap();
    assert!(r.phase("c").unwrap().depends_on.is_empty());
}

#[test]
fn betroffene_phasen_sind_nachbarn_und_abhaengige() {
    let mut r = roadmap();
    assert_eq!(affected_phases(&r, &["b".into()]), ["a", "b", "c"]);
    assert_eq!(affected_phases(&r, &["a".into()]), ["a", "b"]);
    r.task_mut("T-001").unwrap().status = TaskStatus::Done;
    assert_eq!(affected_phases(&r, &["b".into()]), ["b", "c"]);
    // Ohne Phase (Ziel geändert): alles Offene.
    assert_eq!(affected_phases(&r, &[]), ["b", "c"]);
}

#[test]
fn nachplan_auftrag_ist_integrierend() {
    let r = roadmap();
    let brief = ripple_brief(
        &r,
        &["Aufgabe T-004 „Export“ ergänzt".into()],
        &["b".into()],
    );
    assert!(brief.contains("- Aufgabe T-004 „Export“ ergänzt"));
    assert!(brief.contains("ohne ihn neu aufzustellen"));
    assert!(brief.contains("- Phase a (a): x"));
    assert!(brief.contains("- Phase c (c): x"));
    assert!(brief.contains("ab T-004"));
    assert!(brief.contains("roadmap-aenderungen.json"));
    assert!(!brief.contains("ECC"));
    assert_eq!(next_task_id(&r), "T-004");
}

#[test]
fn agenten_liste_wird_angewendet_und_ist_rueckgaengig_zu_machen() {
    let dir = tempfile::tempdir().unwrap();
    store::save(dir.path(), &roadmap()).unwrap();
    assert!(matches!(
        apply_agent_changes(dir.path(), d(1, 4)),
        Err(RoadmapError::Io(_))
    ));

    let (_, applied) = edit(dir.path(), &[add("T-004", "b", None, 4.0)], d(1, 4)).unwrap();
    assert!(applied.needs_ripple);
    assert_eq!(store::undo_steps(dir.path()), 1);

    std::fs::write(
        changes_path(dir.path()),
        r#"{"summary": "C vorbereitet", "changes": [
            {"op": "add_task", "task": {"id": "T-005", "phase": "c", "parent": "T-003", "title": "Vorbereiten", "estimate_hours": 2}},
            {"op": "add_task", "task": {"id": "T-006", "phase": "c", "parent": "T-003", "title": "Umsetzen", "estimate_hours": 3, "depends_on": ["T-005", "T-004"]}}
        ]}"#,
    )
    .unwrap();
    let applied = apply_agent_changes(dir.path(), d(1, 4)).unwrap();
    assert_eq!(applied.lines.len(), 2);
    assert!(!changes_path(dir.path()).exists());
    let saved = store::load(dir.path()).unwrap().unwrap();
    assert!(saved.is_container("T-003"));
    assert_eq!(store::undo_steps(dir.path()), 2);

    let back = store::undo(dir.path()).unwrap();
    assert!(back.task("T-005").is_none());
    assert!(back.task("T-004").is_some());
    store::undo(dir.path()).unwrap();
    assert!(
        store::load(dir.path())
            .unwrap()
            .unwrap()
            .task("T-004")
            .is_none()
    );
    assert!(store::undo(dir.path()).is_err());

    std::fs::write(changes_path(dir.path()), "kaputt").unwrap();
    assert!(matches!(
        apply_agent_changes(dir.path(), d(1, 4)),
        Err(RoadmapError::Format(_))
    ));
    assert!(!changes_path(dir.path()).exists());
}

#[test]
fn alte_versionen_werden_begrenzt() {
    let dir = tempfile::tempdir().unwrap();
    store::save(dir.path(), &roadmap()).unwrap();
    for i in 0..(store::KEEP_VERSIONS + 5) {
        edit(
            dir.path(),
            &[add(&format!("T-{:03}", 100 + i), "a", None, 1.0)],
            d(1, 4),
        )
        .unwrap();
    }
    assert_eq!(store::undo_steps(dir.path()), store::KEEP_VERSIONS);
}
