//! Wochenüberblick im Posteingang (ADR-0147).

use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset, NaiveDate};
use devwerft_core::automation::{
    AutomationStore, Claim, Draft, Limits, Moment, Outcome, RunStatus, Times, Trigger,
};
use devwerft_core::care::autopilot::{AutopilotState, ProjectAutopilot, Proposal, RunReport};
use devwerft_core::harness::{Autonomy, HarnessKind, Tokens};
use devwerft_core::history::{
    Archive, FlowRecord, FlowStore, HistoryStore, Item, PRODUCT_RUN, SessionRecord, SessionStatus,
    UsageEntry, UsageLedger,
};
use devwerft_core::inbox::week::{Source, Sources, Span, Week, What};
use devwerft_core::inbox::{InboxStore, State};
use devwerft_core::journey::{Journey, LogKind, NewJourney};
use devwerft_core::lead::Board;
use devwerft_core::publish::{Publication, PublishStore, Target};

fn at(text: &str) -> i64 {
    DateTime::parse_from_rfc3339(text).unwrap().timestamp()
}

fn time(text: &str) -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339(text).unwrap()
}

/// 21. bis 27. Dezember 2026, der Montag danach ist der 28.
fn span() -> Span {
    Span::before(&time("2026-12-31T15:00:00+01:00"))
}

const NOW: &str = "2026-12-28T08:00:00+01:00";
const TUESDAY: &str = "2026-12-22T10:00:00+01:00";
const TODAY: &str = "2026-12-28T07:00:00+01:00";
const LONG_AGO: &str = "2026-12-20T23:59:59+01:00";

fn projects() -> Vec<(PathBuf, String)> {
    vec![
        ("/p/rezepte".into(), "Rezepte".into()),
        ("/p/verein".into(), "Verein".into()),
        ("/p/ruhig".into(), "Ruhig".into()),
    ]
}

/// Alles lesbar, aber leer.
fn nothing() -> Sources {
    Sources {
        usage: Some(Default::default()),
        known: true,
        history: Some(Vec::new()),
        products: Some(Vec::new()),
        releases: Some(Vec::new()),
        lead: Some(Vec::new()),
        automations: Some(Vec::new()),
        care: Some(AutopilotState::default()),
    }
}

fn week(sources: &Sources) -> Week {
    Week::new(span(), sources, &projects(), at(NOW))
}

/// Was in einem Projekt steht, als (was, wie viele, gescheitert, mindestens).
fn figures(week: &Week, project: &str) -> Vec<(What, u32, u32, bool)> {
    let row = week.projects.iter().find(|p| p.name == project);
    row.unwrap()
        .figures
        .iter()
        .map(|f| (f.what, f.count, f.failed, f.at_least))
        .collect()
}

fn entry(project: &str, when: &str, cost: Option<f64>) -> UsageEntry {
    UsageEntry {
        at: at(when),
        project: project.into(),
        harness: HarnessKind::Claude,
        model: None,
        cost_usd: cost,
        tokens: Some(Tokens {
            input: 100,
            output: 10,
        }),
        kind: None,
        phases: Default::default(),
    }
}

#[test]
fn the_week_runs_from_monday_to_monday_on_the_wall_clock() {
    let span = span();
    assert_eq!(span.monday, NaiveDate::from_ymd_opt(2026, 12, 21).unwrap());
    assert_eq!(span.from, at("2026-12-21T00:00:00+01:00"));
    assert_eq!(span.until, at("2026-12-28T00:00:00+01:00"));
    // Am Montag selbst ist die Woche gerade vorbei, am Sonntag noch nicht.
    let monday = |text| Span::before(&time(text)).monday.to_string();
    assert_eq!(monday("2026-12-28T00:00:00+01:00"), "2026-12-21");
    assert_eq!(monday("2026-12-27T23:59:59+01:00"), "2026-12-14");
}

#[test]
fn usage_counts_only_the_week_and_names_unreadable_files() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = UsageLedger::new(&dir.path().join("usage.jsonl"));
    for (when, cost) in [
        (LONG_AGO, 7.0),
        ("2026-12-21T00:00:00+01:00", 1.0),
        ("2026-12-27T23:59:59+01:00", 2.0),
        ("2026-12-28T00:00:00+01:00", 9.0),
    ] {
        ledger
            .record(&entry("/p/rezepte", when, Some(cost)))
            .unwrap();
    }
    let found = ledger
        .between(Some(span().from), span().until, None)
        .unwrap();
    assert_eq!((found.total.runs, found.total.cost_usd), (2, 3.0));
    assert_eq!(found.by_project.len(), 1);
    let csv = ledger.export_csv(Some(span().from), Some(span().until), None);
    assert_eq!(csv.lines().count(), 3);

    // Ein Ordner an der Stelle der Datei ist nicht lesbar und nicht „nichts“.
    let broken = UsageLedger::new(dir.path());
    assert!(broken.between(None, span().until, None).is_err());
}

#[test]
fn costs_belong_to_the_project_and_the_total_keeps_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = UsageLedger::new(&dir.path().join("usage.jsonl"));
    for (project, cost) in [
        ("/p/rezepte", Some(1.0)),
        ("/p/verein", Some(0.5)),
        ("/p/verein/unterordner", None),
        ("/woanders", Some(4.0)),
    ] {
        ledger.record(&entry(project, TUESDAY, cost)).unwrap();
    }
    let usage = ledger.between(Some(span().from), span().until, None);
    let week = week(&Sources {
        usage: usage.ok(),
        ..nothing()
    });
    assert_eq!((week.usage.runs, week.usage.cost_usd), (4, 5.5));
    let rows: Vec<_> = week
        .projects
        .iter()
        .map(|p| (p.name.as_str(), p.usage.runs, p.usage.priced_runs))
        .collect();
    // Das regste Projekt zuerst, stille fehlen.
    assert_eq!(rows, [("Verein", 2, 1), ("Rezepte", 1, 1)]);
}

fn history(data: &Path) -> Vec<Item> {
    let sessions = HistoryStore::new(&data.join("history"));
    for (id, when, status) in [
        ("alt", LONG_AGO, SessionStatus::Done),
        ("gut", TUESDAY, SessionStatus::Done),
        ("schlecht", TUESDAY, SessionStatus::Failed),
        ("neu", TODAY, SessionStatus::Done),
    ] {
        let mut record = SessionRecord::new(id, "/p/rezepte".into(), HarnessKind::Claude, at(when));
        record.status = status;
        // Auch später Fortgesetztes begann in seiner Woche.
        record.updated_at = at(TODAY);
        sessions.save(&record).unwrap();
    }
    let flows = FlowStore::new(&data.join("flows"));
    for id in ["ablauf".to_string(), format!("{PRODUCT_RUN}1-t1")] {
        let mut record: FlowRecord = serde_json::from_value(serde_json::json!({
            "id": id, "project": "/p/rezepte", "harness": "claude", "model": null,
            "title": "Suche", "goal": "Suche", "task": null, "autonomy": "careful",
            "publish": false, "started_at": at(TUESDAY), "updated_at": at(TUESDAY),
            "status": "done", "result": null, "cost_usd": null, "tokens": null, "events": []
        }))
        .unwrap();
        record.status = SessionStatus::Done;
        flows.save(&record).unwrap();
    }
    Archive::new(
        data,
        &data.join("verlauf.sqlite"),
        &data.join("verlauf.json"),
    )
    .list(None, None, &[])
    .unwrap()
}

#[test]
fn sessions_and_flows_count_in_the_week_they_began() {
    let dir = tempfile::tempdir().unwrap();
    let week = week(&Sources {
        history: Some(history(dir.path())),
        ..nothing()
    });
    // Der Lauf für „Mein Produkt“ zählt dort als Schritt, nicht als Ablauf.
    assert_eq!(
        figures(&week, "Rezepte"),
        [(What::Session, 2, 1, false), (What::Flow, 1, 0, false)]
    );
}

fn journey(project: &str) -> Journey {
    let new = NewJourney {
        project: project.into(),
        name: "Rezepte".into(),
        idea: "Rezepte sammeln".into(),
        harness: HarnessKind::Claude,
        language: "de".into(),
        trust: false,
        hooks: false,
        helper: None,
    };
    let mut journey = Journey::new(new, "main", at(LONG_AGO));
    journey.log.clear();
    journey
}

#[test]
fn products_report_steps_versions_and_renewals() {
    let mut product = journey("/p/rezepte");
    product.note(at(LONG_AGO), LogKind::TaskDone, "Alt");
    for kind in [
        LogKind::TaskDone,
        LogKind::TaskRetry,
        LogKind::TaskDone,
        LogKind::Finished,
        LogKind::CareUpdated,
    ] {
        product.note(at(TUESDAY), kind, "");
    }
    product.note(at(TODAY), LogKind::TaskDone, "Neu");

    let dir = tempfile::tempdir().unwrap();
    let store = PublishStore::new(&dir.path().join("publications.json"));
    let mut site = Publication::new(
        Path::new("/p/rezepte"),
        Target::Netlify {
            site_id: None,
            name: "rezepte".into(),
        },
    );
    site.released(at(LONG_AGO), "a");
    site.released(at(TUESDAY), "b");
    store.put(&site).unwrap();

    let week = week(&Sources {
        products: Some(vec![product]),
        releases: store.list().ok(),
        ..nothing()
    });
    assert_eq!(
        figures(&week, "Rezepte"),
        [
            (What::Ready, 1, 0, false),
            (What::Step, 2, 0, false),
            (What::Release, 1, 0, false),
            (What::Renewal, 1, 0, false),
        ]
    );
}

#[test]
fn a_full_log_says_at_least() {
    let mut product = journey("/p/rezepte");
    for _ in 0..500 {
        product.note(at(TUESDAY), LogKind::TaskDone, String::new());
    }
    let kept = product.log.len();
    assert!(kept < 500);
    let week = week(&Sources {
        products: Some(vec![product]),
        ..nothing()
    });
    assert_eq!(
        figures(&week, "Rezepte"),
        [(What::Step, u32::try_from(kept).unwrap(), 0, true)]
    );
}

#[test]
fn automations_count_real_runs_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = AutomationStore::new(&dir.path().join("automationen.json"));
    let moment = |text: &str| Moment {
        unix: at(text),
        local: time(text).naive_local(),
    };
    let times: Times = serde_json::from_value(
        serde_json::json!({ "days": [0, 1, 2, 3, 4, 5, 6], "hour": 9, "minute": 0 }),
    )
    .unwrap();
    let draft = Draft {
        project: "/p/verein".into(),
        name: "Bericht".into(),
        task: "Fasse zusammen".into(),
        trigger: Trigger::Schedule(times),
        harness: HarnessKind::Claude,
        autonomy: Autonomy::ReadOnly,
        limits: Limits::default(),
    };
    let start = moment("2026-12-20T10:00:00+01:00");
    let id = store.create(draft, start).unwrap().id;
    store.set_enabled(&id, true, start).unwrap();
    let run = |when: &str, trial: bool, status| {
        let claim = if trial {
            store.claim_trial(&id, None, moment(when))
        } else {
            store.claim_slot(&id, moment(when))
        };
        let Claim::Run(_, run) = claim.unwrap() else {
            panic!("kein Lauf um {when}");
        };
        store
            .finish(&run.id, status, Outcome::default(), moment(when))
            .unwrap();
    };
    run("2026-12-22T09:01:00+01:00", false, RunStatus::Done);
    run("2026-12-22T12:00:00+01:00", true, RunStatus::Failed);
    run("2026-12-23T09:01:00+01:00", false, RunStatus::Failed);
    // An der Nutzungsgrenze vertagt und wiederholt ist ein Lauf, nicht zwei.
    run("2026-12-24T09:01:00+01:00", false, RunStatus::Postponed);
    run("2026-12-28T09:01:00+01:00", false, RunStatus::Done);
    let week = week(&Sources {
        automations: store.list().ok(),
        ..nothing()
    });
    assert_eq!(figures(&week, "Verein"), [(What::Automation, 2, 1, false)]);
}

#[test]
fn care_and_pins_report_what_is_new() {
    let report = |when: &str, existing: Option<bool>| RunReport {
        started: at(when),
        proposal: existing.map(|existing| Proposal {
            title: "Aktualisieren".into(),
            branch: "b".into(),
            url: "https://example.org/1".into(),
            existing,
        }),
        ..RunReport::default()
    };
    let mut care = AutopilotState::default();
    care.projects.insert(
        "/p/verein".into(),
        ProjectAutopilot {
            history: vec![
                report("2026-12-24T03:00:00+01:00", Some(true)),
                report("2026-12-23T03:00:00+01:00", Some(false)),
                report(LONG_AGO, Some(false)),
            ],
            ..ProjectAutopilot::default()
        },
    );
    let mut value = serde_json::to_value(Board::new("/p/verein")).unwrap();
    let pin = |id: u64, state: &str, ended: i64| {
        serde_json::json!({
            "id": id, "title": "Suche", "task": "Suche", "area": [],
            "state": state, "created": ended, "ended": ended
        })
    };
    value["threads"] = serde_json::json!([
        pin(1, "done", at(TUESDAY)),
        pin(2, "dropped", at(TUESDAY)),
        pin(3, "done", at(TODAY)),
    ]);
    let week = week(&Sources {
        care: Some(care),
        lead: Some(vec![serde_json::from_value(value).unwrap()]),
        ..nothing()
    });
    assert_eq!(
        figures(&week, "Verein"),
        [
            (What::Pin, 1, 0, false),
            (What::Care, 2, 0, false),
            (What::Proposal, 1, 0, false),
        ]
    );
}

#[test]
fn a_quiet_week_is_shown_but_not_to_newcomers() {
    let mut state = State::default();
    state.keep_week(week(&nothing()));
    let shown = state.week(&span(), &projects()).unwrap();
    assert!(shown.projects.is_empty() && shown.unread.is_empty());

    state.keep_week(week(&Sources {
        known: false,
        ..nothing()
    }));
    assert_eq!(state.week(&span(), &projects()), None);
}

#[test]
fn what_cannot_be_read_is_named_and_tried_again() {
    let partial = week(&Sources {
        usage: None,
        known: false,
        ..nothing()
    });
    assert_eq!(partial.unread, [Source::Usage]);
    assert!(partial.worth_showing());
    let mut state = State::default();
    state.keep_week(partial);
    assert!(!state.wants_week(&span(), at(NOW) + 60));
    assert!(state.wants_week(&span(), at(NOW) + 3600));
    // Vollständig bleibt er die Woche über, wie er ist.
    state.keep_week(week(&nothing()));
    assert!(!state.wants_week(&span(), at(NOW) + 5 * 86_400));
}

#[test]
fn it_stays_until_read_and_returns_next_monday() {
    let dir = tempfile::tempdir().unwrap();
    let store = InboxStore::new(&dir.path().join("inbox.json"));
    let next = Span::before(&time("2027-01-04T08:00:00+01:00"));
    store
        .update(|state| {
            assert!(state.wants_week(&span(), at(NOW)));
            state.keep_week(week(&nothing()));
        })
        .unwrap();
    store
        .update(|state| {
            assert!(state.week(&span(), &projects()).is_some());
            // Am nächsten Montag gilt der alte nicht mehr.
            assert_eq!(state.week(&next, &projects()), None);
            state.read_week(span().monday);
        })
        .unwrap();
    store
        .update(|state| {
            assert!(!state.wants_week(&span(), at(NOW)));
            assert_eq!(state.week(&span(), &projects()), None);
            assert!(state.wants_week(&next, at(NOW)));
        })
        .unwrap();
}

#[test]
fn switched_off_there_is_neither_work_nor_a_card() {
    let mut state = State::default();
    assert!(state.settings.week);
    state.keep_week(week(&nothing()));
    state.settings.week = false;
    assert!(!state.wants_week(&span(), at(NOW)));
    assert_eq!(state.week(&span(), &projects()), None);
}

#[test]
fn it_follows_the_project_list() {
    let mut a = journey("/p/rezepte");
    let mut b = journey("/p/verein");
    a.note(at(TUESDAY), LogKind::TaskDone, String::new());
    b.note(at(TUESDAY), LogKind::TaskDone, String::new());
    let mut state = State::default();
    state.keep_week(week(&Sources {
        products: Some(vec![a, b]),
        ..nothing()
    }));
    let now = [(PathBuf::from("/p/verein"), "Turnverein".to_string())];
    let names: Vec<_> = state
        .week(&span(), &now)
        .unwrap()
        .projects
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["Turnverein"]);
}
