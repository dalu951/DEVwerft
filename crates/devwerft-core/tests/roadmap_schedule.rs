//! Terminrechnung der Roadmap.

use chrono::NaiveDate;
use devwerft_core::roadmap::{
    Calendar, Capacity, Decision, Gate, GateKind, Health, Pause, Phase, PhaseKind, Placement,
    Requirement, RequirementGroup, Roadmap, Stage, Task, TaskStatus, apply, schedule,
};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

/// Mo 04.01.2027, 8 h pro Tag, kein Puffer.
fn base() -> Roadmap {
    let mut r = Roadmap::new("Plan", d(2027, 1, 4));
    r.capacity = Capacity {
        hours_per_week: 40.0,
        days_per_week: 5,
        buffer: 0.0,
    };
    r.stages = vec![Stage {
        id: 1,
        short: "Stufe 1".into(),
        label: String::new(),
        date: Some(d(2027, 1, 22)),
        detail: String::new(),
    }];
    let mut p1 = Phase::new("P1", "Grundlage", "steht");
    p1.stage = Some(1);
    let mut p2 = Phase::new("P2", "Funktion", "läuft");
    p2.stage = Some(1);
    p2.depends_on = vec!["P1".into()];
    r.phases = vec![p1, p2];
    let a = Task::new("A", "P1", "a", 8.0);
    let mut b = Task::new("B", "P1", "b", 12.0);
    b.depends_on = vec!["A".into()];
    let c = Task::new("C", "P2", "c", 16.0);
    r.tasks = vec![a, b, c];
    r
}

#[test]
fn kalender_kennt_wochenenden_und_pausen() {
    let mut r = base();
    r.pauses = vec![Pause {
        label: "Pause".into(),
        from: d(2027, 1, 6),
        to: d(2027, 1, 7),
    }];
    let cal = Calendar::new(&r);
    assert!(!cal.is_workday(d(2027, 1, 9)));
    assert!(!cal.is_workday(d(2027, 1, 6)));
    assert_eq!(cal.next_workday(d(2027, 1, 6)), d(2027, 1, 8));
    assert_eq!(cal.workdays(d(2027, 1, 4), d(2027, 1, 15)), 8);
    assert_eq!(cal.workdays(d(2027, 1, 15), d(2027, 1, 4)), -8);
}

#[test]
fn plant_der_reihe_nach_mit_tagesstunden() {
    let plan = schedule(&base(), d(2027, 1, 1)).unwrap();
    let a = plan.task("A").unwrap();
    assert_eq!((a.start, a.end), (d(2027, 1, 4), d(2027, 1, 4)));
    let b = plan.task("B").unwrap();
    assert_eq!((b.start, b.end), (d(2027, 1, 5), d(2027, 1, 6)));
    // C beginnt erst nach dem Ende von Phase P1, also am 07.01.
    let c = plan.task("C").unwrap();
    assert_eq!((c.start, c.end), (d(2027, 1, 7), d(2027, 1, 8)));
    let p1 = plan.phase("P1").unwrap();
    assert_eq!((p1.from, p1.to), (d(2027, 1, 4), d(2027, 1, 6)));
    assert_eq!(plan.facts.finish, Some(d(2027, 1, 8)));
}

#[test]
fn puffer_und_pausen_verschieben_termine() {
    let mut r = base();
    r.capacity.buffer = 0.5;
    r.pauses = vec![Pause {
        label: "Pause".into(),
        from: d(2027, 1, 11),
        to: d(2027, 1, 15),
    }];
    let plan = schedule(&r, d(2027, 1, 4)).unwrap();
    // 36 h * 1,5 = 54 h = 6,75 Tage: Mo–Fr, dann Pause, dann Mo–Di.
    assert_eq!(plan.facts.finish, Some(d(2027, 1, 19)));
    assert!((plan.task("A").unwrap().hours - 12.0).abs() < 1e-4);
}

#[test]
fn stufe_meldet_reserve_knapp_und_verzug() {
    let plan = schedule(&base(), d(2027, 1, 4)).unwrap();
    let s = plan.stage(1).unwrap();
    assert_eq!(s.forecast, Some(d(2027, 1, 8)));
    assert_eq!(s.slack_days, Some(9));
    assert_eq!(s.health, Health::OnTrack);

    let mut r = base();
    r.stages[0].date = Some(d(2027, 1, 12));
    let s = schedule(&r, d(2027, 1, 4)).unwrap().stages[0].clone();
    assert_eq!(s.slack_days, Some(1));
    assert_eq!(s.health, Health::Tight);

    let mut r = base();
    r.stages[0].date = Some(d(2027, 1, 6));
    let s = schedule(&r, d(2027, 1, 4)).unwrap().stages[0].clone();
    assert_eq!(s.slack_days, Some(-3));
    assert_eq!(s.health, Health::Late);

    let mut r = base();
    r.stages[0].date = None;
    assert_eq!(
        schedule(&r, d(2027, 1, 4)).unwrap().stages[0].health,
        Health::Open
    );
}

#[test]
fn begleitphasen_zaehlen_nicht_zur_prognose() {
    let mut r = base();
    let mut support = Phase::new("S", "Begleitung", "läuft");
    support.stage = Some(1);
    support.kind = PhaseKind::Support;
    support.depends_on = vec!["P2".into()];
    r.phases.push(support);
    r.tasks.push(Task::new("D", "S", "d", 40.0));
    let plan = schedule(&r, d(2027, 1, 4)).unwrap();
    assert_eq!(plan.stage(1).unwrap().forecast, Some(d(2027, 1, 8)));
    assert_eq!(plan.facts.finish, Some(d(2027, 1, 15)));
}

#[test]
fn erledigtes_behaelt_echte_daten_rest_ab_heute() {
    let mut r = base();
    r.tasks[0].status = TaskStatus::Done;
    r.tasks[0].started = Some(d(2027, 1, 4));
    r.tasks[0].finished = Some(d(2027, 1, 5));
    r.tasks[1].status = TaskStatus::InProgress;
    r.tasks[1].started = Some(d(2027, 1, 6));
    let plan = schedule(&r, d(2027, 1, 11)).unwrap();
    assert_eq!(plan.task("A").unwrap().end, d(2027, 1, 5));
    let b = plan.task("B").unwrap();
    assert_eq!((b.start, b.end), (d(2027, 1, 6), d(2027, 1, 12)));
    assert_eq!(plan.task("C").unwrap().start, d(2027, 1, 13));
    assert!((plan.facts.progress - 8.0 / 36.0).abs() < 1e-4);
    assert_eq!(plan.facts.tasks_done, 1);
    assert_eq!(plan.facts.hours_left, 28.0);
    assert!(!plan.phase("P1").unwrap().done);
}

#[test]
fn feste_phasen_und_phasen_ohne_aufgaben_behalten_termine() {
    let mut r = base();
    let mut ws = Phase::new("W", "Workshop", "abgestimmt");
    ws.fixed = true;
    ws.from = Some(d(2027, 1, 4));
    ws.to = Some(d(2027, 1, 4));
    r.phases.insert(0, ws);
    r.tasks.push(Task::new("W1", "W", "vorbereiten", 2.0));
    let mut leer = Phase::new("L", "Leer", "x");
    leer.from = Some(d(2026, 12, 1));
    leer.to = Some(d(2026, 12, 2));
    r.phases.push(leer);
    r.phases.push(Phase::new("N", "Ohne Termine", "x"));
    let plan = schedule(&r, d(2027, 1, 4)).unwrap();
    let w = plan.phase("W").unwrap();
    assert_eq!((w.from, w.to), (d(2027, 1, 4), d(2027, 1, 4)));
    let l = plan.phase("L").unwrap();
    assert!(l.done);
    assert_eq!(l.progress, 1.0);
    assert!(plan.phase("N").is_none());
}

#[test]
fn eckdaten_zaehlen_fragen_anforderungen_und_blockaden() {
    let mut r = base();
    r.decisions = vec![
        Decision {
            question: "Wer testet?".into(),
            owner: "Kunde".into(),
            due: None,
            impact: String::new(),
            answer: None,
            decided: None,
        },
        Decision {
            question: "Welche Lizenz?".into(),
            owner: String::new(),
            due: None,
            impact: String::new(),
            answer: Some("MIT".into()),
            decided: Some(d(2027, 1, 2)),
        },
    ];
    r.requirements = vec![RequirementGroup {
        title: "A".into(),
        items: vec![
            Requirement {
                text: "x".into(),
                placement: Placement::Stage(1),
            },
            Requirement {
                text: "y".into(),
                placement: Placement::Later,
            },
        ],
    }];
    r.tasks[2].status = TaskStatus::Blocked;
    let f = schedule(&r, d(2027, 1, 4)).unwrap().facts;
    assert_eq!(f.open_questions, 1);
    assert_eq!(f.requirements_total, 2);
    assert_eq!(f.requirements_by_stage, vec![(1, 1)]);
    assert_eq!(f.blocked_tasks, 1);
    assert_eq!(f.weeks_to_next_stage, Some(1.0));
}

#[test]
fn apply_schreibt_termine_und_protokolliert_verschiebungen() {
    let mut r = base();
    r.milestones = vec![
        Gate {
            date: d(2027, 3, 1),
            label: "Grundlage steht".into(),
            kind: GateKind::Gate,
            phase: Some("P1".into()),
        },
        Gate {
            date: d(2027, 1, 5),
            label: "Fix".into(),
            kind: GateKind::GoLive,
            phase: None,
        },
    ];
    let plan = schedule(&r, d(2027, 1, 4)).unwrap();
    assert!(apply(&mut r, &plan).is_empty());
    assert_eq!(r.phases[0].to, Some(d(2027, 1, 6)));
    assert_eq!(r.milestones[0].label, "Fix");
    assert_eq!(r.milestones[1].date, d(2027, 1, 6));
    assert!(r.history.is_empty());

    // Eine Woche später ist noch nichts erledigt: alles rutscht.
    let plan = schedule(&r, d(2027, 1, 11)).unwrap();
    let changes = apply(&mut r, &plan);
    assert_eq!(changes.len(), 2);
    assert!(changes[0].contains("Grundlage: Ende verschoben von 06.01.2027 auf 13.01.2027"));
    assert!(
        r.history
            .last()
            .unwrap()
            .text
            .starts_with("Termine nachgezogen")
    );
}

#[test]
fn ungueltige_roadmap_wird_nicht_gerechnet() {
    let mut r = base();
    r.tasks[0].depends_on = vec!["B".into()];
    assert!(schedule(&r, d(2027, 1, 4)).is_err());
}

#[test]
fn begrenzt_schaetzungen_und_kapazitaet_und_verhindert_ueberlauf() {
    for bad_week in [0.0, 0.4, 168.1, f32::INFINITY, f32::NAN] {
        let mut r = base();
        r.capacity.hours_per_week = bad_week;
        assert!(schedule(&r, d(2027, 1, 4)).is_err(), "{bad_week}");
    }

    for bad_hours in [0.0, 0.05, 10_000.1, f32::INFINITY, f32::NAN] {
        let mut r = base();
        r.tasks[0].estimate_hours = bad_hours;
        assert!(schedule(&r, d(2027, 1, 4)).is_err(), "{bad_hours}");
    }

    // Am Rand von NaiveDate darf kein Überlauf-Panic auftreten.
    let mut r = base();
    r.start = NaiveDate::MAX;
    assert!(schedule(&r, NaiveDate::MAX).is_err());
}
