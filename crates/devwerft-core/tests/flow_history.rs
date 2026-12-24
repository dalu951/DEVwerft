//! Verlauf des geführten Feature-Ablaufs (ADR-0024).

use std::path::{Path, PathBuf};

use devwerft_core::flow::{CheckOutcome, FlowEvent, FlowRequest, Phase, PhaseState};
use devwerft_core::harness::{Autonomy, HarnessKind, Tokens};
use devwerft_core::history::{FlowRecord, FlowStore, HistoryError, SessionStatus};

fn request(project: &str) -> FlowRequest {
    FlowRequest {
        harness: HarnessKind::Claude,
        workdir: PathBuf::from(project),
        goal: "Füge eine Suche hinzu\nmit Filter".into(),
        autonomy: Autonomy::Careful,
        publish: true,
        task: None,
        research: None,
        issue: None,
        attachments: None,
        prove: false,
    }
}

fn phase(phase: Phase, state: PhaseState) -> FlowEvent {
    FlowEvent::Phase {
        phase,
        state,
        detail: String::new(),
    }
}

fn finished(success: bool) -> FlowEvent {
    FlowEvent::Finished {
        success,
        summary: "Suche eingebaut.".into(),
        branch: Some("feat/suche".into()),
        commit: Some("abc1234".into()),
        pr_url: success.then(|| "https://example.test/pr/1".to_string()),
    }
}

#[test]
fn neuer_ablauf_uebernimmt_auftrag_und_titel() {
    let r = FlowRecord::new(
        "f1",
        &request("/p"),
        "Füge eine Suche hinzu\nmit Filter",
        100,
    );
    assert_eq!(r.title, "Füge eine Suche hinzu");
    assert_eq!(r.goal, "Füge eine Suche hinzu\nmit Filter");
    assert_eq!(r.project, Path::new("/p"));
    assert_eq!(r.status, SessionStatus::Running);
    assert!(r.publish);
    assert!(r.events.is_empty());
}

#[test]
fn ergebnis_und_status_kommen_aus_der_letzten_meldung() {
    let mut r = FlowRecord::new("f1", &request("/p"), "Suche", 100);
    r.apply(&phase(Phase::Prepare, PhaseState::Running), 101);
    r.apply(
        &FlowEvent::Plan {
            text: "1. Index".into(),
        },
        102,
    );
    r.apply(
        &FlowEvent::Check {
            phase: Phase::Verify,
            name: "Tests".into(),
            outcome: CheckOutcome::Passed,
        },
        103,
    );
    r.apply(&finished(true), 104);
    assert_eq!(r.status, SessionStatus::Done);
    assert_eq!(r.updated_at, 104);
    assert_eq!(r.events.len(), 4);
    let result = r.result.clone().unwrap();
    assert!(result.success);
    assert_eq!(result.branch.as_deref(), Some("feat/suche"));
    assert_eq!(result.pr_url.as_deref(), Some("https://example.test/pr/1"));

    let mut bad = FlowRecord::new("f2", &request("/p"), "Suche", 100);
    bad.apply(&finished(false), 101);
    assert_eq!(bad.status, SessionStatus::Failed);
}

#[test]
fn verbrauch_wird_festgehalten() {
    let mut r = FlowRecord::new("f1", &request("/p"), "Suche", 100);
    r.spent(None, None, None);
    assert_eq!(r.model, None);
    r.spent(
        Some("claude-opus-5-5".into()),
        Some(0.42),
        Some(Tokens {
            input: 10,
            output: 5,
        }),
    );
    let s = r.summary();
    assert_eq!(s.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(s.cost_usd, Some(0.42));
    assert_eq!(s.tokens.unwrap().output, 5);
}

#[test]
fn lange_ablaeufe_opfern_zuerst_arbeitsschritte() {
    let mut r = FlowRecord::new("f1", &request("/p"), "Suche", 100);
    r.apply(&phase(Phase::Plan, PhaseState::Running), 100);
    for i in 0..900 {
        r.apply(
            &FlowEvent::Activity {
                phase: Phase::Implement,
                tool: "Edit".into(),
                detail: format!("datei-{i}.rs"),
            },
            101,
        );
    }
    r.apply(&finished(true), 102);
    assert!(r.events.len() <= 800);
    assert_eq!(r.events[0], phase(Phase::Plan, PhaseState::Running));
    assert_eq!(r.events.last(), Some(&finished(true)));
    // Die jüngsten Arbeitsschritte bleiben.
    assert!(r.events.iter().any(|e| matches!(
        e,
        FlowEvent::Activity { detail, .. } if detail == "datei-899.rs"
    )));
}

#[test]
fn nur_wichtige_meldungen_werden_sofort_gespeichert() {
    assert!(FlowRecord::worth_saving(&phase(
        Phase::Plan,
        PhaseState::Done
    )));
    assert!(FlowRecord::worth_saving(&finished(true)));
    assert!(!FlowRecord::worth_saving(&FlowEvent::Activity {
        phase: Phase::Plan,
        tool: "Read".into(),
        detail: String::new(),
    }));
}

#[test]
fn ablage_speichert_listet_und_loescht() {
    let dir = tempfile::tempdir().unwrap();
    let store = FlowStore::new(&dir.path().join("flows"));
    let mut a = FlowRecord::new("a", &request("/p"), "Erster", 100);
    a.apply(&finished(true), 110);
    let b = FlowRecord::new("b", &request("/p"), "Zweiter läuft", 200);
    let c = FlowRecord::new("c", &request("/anderes"), "Fremd", 300);
    for r in [&a, &b, &c] {
        store.save(r).unwrap();
    }

    assert_eq!(store.load("a").unwrap(), a);

    // b läuft noch.
    let list = store.list(Path::new("/p"), &["b".to_string()]);
    let ids: Vec<_> = list.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["b", "a"]);
    assert_eq!(list[0].status, SessionStatus::Running);

    // Nach einem Neustart gilt b als unterbrochen.
    let list = store.list(Path::new("/p"), &[]);
    assert_eq!(list[0].status, SessionStatus::Interrupted);
    assert_eq!(list[1].status, SessionStatus::Done);

    store.delete("a").unwrap();
    store.delete("a").unwrap();
    assert!(matches!(store.load("a"), Err(HistoryError::NotFound)));
    assert_eq!(store.list(Path::new("/p"), &[]).len(), 1);
}

#[test]
fn ablage_ohne_ordner_ist_leer_und_ids_werden_geprueft() {
    let dir = tempfile::tempdir().unwrap();
    let store = FlowStore::new(&dir.path().join("fehlt"));
    assert!(store.list(Path::new("/p"), &[]).is_empty());
    assert!(matches!(store.load("../x"), Err(HistoryError::InvalidId)));
    assert!(matches!(store.delete("a/b"), Err(HistoryError::InvalidId)));
    let mut bad = FlowRecord::new("ok", &request("/p"), "x", 1);
    bad.id = "../böse".into();
    assert!(matches!(store.save(&bad), Err(HistoryError::InvalidId)));
}

#[test]
fn meldungen_ueberstehen_speichern_und_laden() {
    let dir = tempfile::tempdir().unwrap();
    let store = FlowStore::new(dir.path());
    let mut r = FlowRecord::new("rt", &request("/p"), "Suche", 1);
    r.task = Some("T-3".into());
    for event in [
        phase(Phase::Tests, PhaseState::Failed),
        FlowEvent::Retry {
            phase: Phase::Implement,
            round: 2,
            reason: "Tests rot".into(),
        },
        FlowEvent::Check {
            phase: Phase::Verify,
            name: "Lint".into(),
            outcome: CheckOutcome::Unavailable,
        },
        finished(false),
    ] {
        r.apply(&event, 2);
    }
    store.save(&r).unwrap();
    assert_eq!(store.load("rt").unwrap(), r);
}
