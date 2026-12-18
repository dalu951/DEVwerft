//! Roadmap: Prüfung, Speichern und Laden im Repository.

use chrono::NaiveDate;
use devwerft_core::roadmap::{
    Evidence, EvidenceKind, Gate, GateKind, Goal, Lane, Pause, Phase, Placement, Requirement,
    RequirementGroup, Roadmap, RoadmapError, Stage, Task, TaskStatus, next_tasks, store,
    task_finished, task_started,
};

fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2027, m, d).unwrap()
}

fn roadmap() -> Roadmap {
    let mut r = Roadmap::new("Demo", day(1, 4));
    r.deadline = Some(day(3, 31));
    r.goals = vec![Goal {
        label: "Erste Version".into(),
        date: Some(day(3, 31)),
        detail: "Installierbar auf Linux".into(),
        primary: true,
    }];
    r.lanes = vec![Lane {
        id: "basis".into(),
        label: "Grundlage".into(),
    }];
    r.stages = vec![Stage {
        id: 1,
        short: "Stufe 1".into(),
        label: "Stufe 1 · Go-Live".into(),
        date: Some(day(3, 31)),
        detail: String::new(),
    }];
    let mut m1 = Phase::new("M1", "Fundament", "App startet");
    m1.lane = Some("basis".into());
    m1.stage = Some(1);
    r.phases = vec![m1];
    r.milestones = vec![Gate {
        date: day(1, 29),
        label: "Fundament steht".into(),
        kind: GateKind::Gate,
        phase: Some("M1".into()),
    }];
    r.pauses = vec![Pause {
        label: "Urlaub".into(),
        from: day(2, 1),
        to: day(2, 5),
    }];
    r.requirements = vec![RequirementGroup {
        title: "Basis".into(),
        items: vec![Requirement {
            text: "Läuft offline".into(),
            placement: Placement::Stage(1),
        }],
    }];
    let t1 = Task::new("T1", "M1", "Gerüst", 4.0);
    let mut t2 = Task::new("T2", "M1", "CI", 2.0);
    t2.depends_on = vec!["T1".into()];
    r.tasks = vec![t1, t2];
    r
}

fn invalid(r: &Roadmap) -> String {
    match r.validate() {
        Err(RoadmapError::Invalid(msg)) => msg,
        other => panic!("erwartet ungültig, war {other:?}"),
    }
}

#[test]
fn gueltige_roadmap_besteht_die_pruefung() {
    roadmap().validate().unwrap();
    assert_eq!(roadmap().topological_order().unwrap(), ["T1", "T2"]);
}

#[test]
fn erkennt_kreise_und_unbekannte_verweise() {
    let mut r = roadmap();
    r.tasks[0].depends_on = vec!["T2".into()];
    assert!(invalid(&r).contains("Kreisförmige Abhängigkeit"));

    let mut r = roadmap();
    r.tasks[1].depends_on = vec!["T9".into()];
    assert!(invalid(&r).contains("unbekannter Aufgabe T9"));

    let mut r = roadmap();
    r.tasks[1].depends_on = vec!["T2".into()];
    assert!(invalid(&r).contains("unbekannter Aufgabe T2"));

    let mut r = roadmap();
    r.tasks[0].phase = "M7".into();
    assert!(invalid(&r).contains("unbekannte Phase M7"));

    let mut r = roadmap();
    r.phases.push(Phase::new("M2", "Weiter", "x"));
    r.phases[0].depends_on = vec!["M2".into()];
    r.phases[1].depends_on = vec!["M1".into()];
    assert!(invalid(&r).contains("Kreisförmige Abhängigkeit zwischen Phasen"));

    let mut r = roadmap();
    r.phases[0].depends_on = vec!["M9".into()];
    assert!(invalid(&r).contains("unbekannter Phase M9"));

    let mut r = roadmap();
    r.phases[0].lane = Some("x".into());
    assert!(invalid(&r).contains("unbekannter Bahn x"));

    let mut r = roadmap();
    r.phases[0].stage = Some(4);
    assert!(invalid(&r).contains("unbekannter Stufe 4"));

    let mut r = roadmap();
    r.milestones[0].phase = Some("M5".into());
    assert!(invalid(&r).contains("unbekannte Phase M5"));

    let mut r = roadmap();
    r.requirements[0].items[0].placement = Placement::Stage(2);
    assert!(invalid(&r).contains("unbekannter Stufe 2"));
}

#[test]
fn erkennt_unstimmige_zeitraeume() {
    let mut r = roadmap();
    r.pauses[0].to = day(1, 1);
    assert!(invalid(&r).contains("Pause"));

    let mut r = roadmap();
    r.phases[0].from = Some(day(2, 1));
    r.phases[0].to = Some(day(1, 1));
    assert!(invalid(&r).contains("endet vor ihrem Beginn"));

    let mut r = roadmap();
    r.phases[0].fixed = true;
    assert!(invalid(&r).contains("feste Termine"));
}

#[test]
fn erkennt_doppelte_ids_und_unsinnige_werte() {
    let mut r = roadmap();
    r.tasks[1].id = "T1".into();
    r.tasks[1].depends_on.clear();
    assert!(invalid(&r).contains("Aufgaben-ID doppelt"));

    let mut r = roadmap();
    r.phases.push(r.phases[0].clone());
    assert!(invalid(&r).contains("Phasen-ID doppelt"));

    let mut r = roadmap();
    r.lanes.push(r.lanes[0].clone());
    assert!(invalid(&r).contains("Bahn-ID doppelt"));

    let mut r = roadmap();
    r.stages.push(r.stages[0].clone());
    assert!(invalid(&r).contains("Stufe 1 ist doppelt"));

    let mut r = roadmap();
    r.tasks[0].estimate_hours = 0.0;
    assert!(invalid(&r).contains("Schätzung"));

    let mut r = roadmap();
    r.capacity.hours_per_week = 0.0;
    assert!(invalid(&r).contains("Arbeitszeit"));

    let mut r = roadmap();
    r.capacity.buffer = f32::NAN;
    assert!(invalid(&r).contains("Arbeitszeit"));

    let mut r = roadmap();
    r.deadline = Some(day(1, 1));
    assert!(invalid(&r).contains("Enddatum"));

    let mut r = roadmap();
    r.schema = 99;
    assert_eq!(r.validate(), Err(RoadmapError::UnsupportedSchema(99)));
}

#[test]
fn speichert_und_laedt_im_repository() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(store::load(dir.path()), Ok(None));

    store::save(dir.path(), &roadmap()).unwrap();
    assert!(dir.path().join(".devwerft/roadmap.json").is_file());
    assert!(!dir.path().join(".devwerft/roadmap.json.tmp").exists());
    assert_eq!(store::load(dir.path()).unwrap(), Some(roadmap()));
}

#[test]
fn ungueltige_roadmap_wird_nicht_gespeichert() {
    let dir = tempfile::tempdir().unwrap();
    let mut r = roadmap();
    r.tasks[0].depends_on = vec!["T2".into()];
    assert!(store::save(dir.path(), &r).is_err());
    assert!(!store::path(dir.path()).exists());
}

#[test]
fn beschaedigte_datei_meldet_formatfehler() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".devwerft")).unwrap();
    std::fs::write(store::path(dir.path()), "{ kaputt").unwrap();
    assert!(matches!(
        store::load(dir.path()),
        Err(RoadmapError::Format(_))
    ));
}

#[test]
fn update_aendert_nur_bei_erfolg() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        store::update(dir.path(), |_| Ok(())),
        Err(RoadmapError::Missing)
    );
    store::save(dir.path(), &roadmap()).unwrap();

    let err = store::update(dir.path(), |r| task_started(r, "T2", None, day(1, 5)));
    assert!(matches!(err, Err(RoadmapError::NotReady { .. })));
    assert_eq!(store::load(dir.path()).unwrap(), Some(roadmap()));

    store::update(dir.path(), |r| {
        task_finished(
            r,
            "T1",
            Evidence {
                kind: EvidenceKind::PullRequest,
                reference: "https://example.org/pr/1".into(),
                note: String::new(),
            },
            day(1, 6),
        )
    })
    .unwrap();
    let saved = store::load(dir.path()).unwrap().unwrap();
    assert_eq!(saved.task("T1").unwrap().status, TaskStatus::Done);
    assert_eq!(next_tasks(&saved, 5)[0].id, "T2");
}

#[test]
fn liest_minimale_datei_mit_standardwerten() {
    let json = r#"{
      "schema": 1, "meta": {"title": "Mini"}, "start": "2027-01-04",
      "phases": [{"id": "P1", "name": "A", "goal": "B"}],
      "tasks": [{"id": "T1", "phase": "P1", "title": "X", "estimate_hours": 3}]
    }"#;
    let r: Roadmap = serde_json::from_str(json).unwrap();
    r.validate().unwrap();
    assert_eq!(r.tasks[0].status, TaskStatus::Open);
    assert!(r.history.is_empty());
    assert_eq!(r.capacity.hours_per_week, 20.0);
}

#[test]
fn platzierung_wird_lesbar_gespeichert() {
    let json = serde_json::to_string(&Placement::Stage(2)).unwrap();
    assert_eq!(json, r#"{"kind":"stage","stage":2}"#);
    let later: Placement = serde_json::from_str(r#"{"kind":"later"}"#).unwrap();
    assert_eq!(later, Placement::Later);
}
