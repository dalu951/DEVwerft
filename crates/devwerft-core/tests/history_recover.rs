//! Was nach einem Neustart unterbrochen ist (ADR-0099).

use std::path::PathBuf;

use devwerft_core::flow::FlowRequest;
use devwerft_core::harness::{Autonomy, HarnessKind, SessionEvent};
use devwerft_core::history::{
    CutOff, Entry, FlowRecord, FlowStore, HistoryStore, LEFT_OPEN, SessionRecord, SessionStatus,
};

fn session(id: &str, at: i64) -> SessionRecord {
    let mut record = SessionRecord::new(id, "/p".into(), HarnessKind::Claude, at);
    record.begin_turn("Räum \"running\" auf", at);
    record
}

fn approval(id: &str) -> SessionEvent {
    SessionEvent::Approval {
        request_id: id.into(),
        tool: "Bash".into(),
        detail: "cargo test".into(),
        reason: None,
    }
}

fn finished() -> SessionEvent {
    SessionEvent::Finished {
        success: true,
        summary: "Fertig".into(),
        session_id: None,
        cost_usd: None,
        tokens: None,
    }
}

fn flow(id: &str) -> FlowRecord {
    let request = FlowRequest {
        harness: HarnessKind::Claude,
        workdir: PathBuf::from("/p"),
        goal: "Suche".into(),
        autonomy: Autonomy::Careful,
        publish: false,
        task: None,
        research: None,
        issue: None,
        attachments: None,
        prove: false,
    };
    FlowRecord::new(id, &request, "Suche", 5)
}

#[test]
fn unterbrochene_sitzungen_kommen_genau_einmal() {
    let dir = tempfile::tempdir().unwrap();
    let store = HistoryStore::new(dir.path());
    store.save(&session("lief", 10)).unwrap();
    let mut done = session("fertig", 10);
    done.apply(&finished(), 11);
    store.save(&done).unwrap();
    std::fs::write(dir.path().join("kaputt.json"), "{\"running\"").unwrap();

    let mut found = Vec::new();
    store.recover(|cut| found.push(cut)).unwrap();
    assert_eq!(
        found,
        [CutOff {
            id: "lief".into(),
            project: "/p".into(),
            title: "Räum \"running\" auf".into(),
            asked: None,
            at: 10,
        }]
    );
    assert_eq!(
        store.load("lief").unwrap().status,
        SessionStatus::Interrupted
    );
    assert_eq!(store.load("fertig").unwrap(), done);
    store.recover(|_| panic!("schon gemeldet")).unwrap();
}

#[test]
fn eine_offene_freigabe_geht_nicht_verloren() {
    let mut record = session("s", 10);
    record.apply(&approval("alt"), 11);
    let answered = SessionEvent::Answered {
        request_id: "alt".into(),
        summary: "Erlaubt".into(),
    };
    record.apply(&answered, 12);
    record.apply(&approval("offen"), 13);

    let cut = record.cut_off().unwrap();
    assert_eq!(cut.asked, Some(approval("offen")));
    assert_eq!(cut.at, 13);
    let answers: Vec<_> = record
        .entries
        .iter()
        .filter_map(|e| match e {
            Entry::Request { answered, .. } => answered.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(answers, ["Erlaubt", LEFT_OPEN]);
    assert!(record.cut_off().is_none());
}

#[test]
fn ablaeufe_von_mein_produkt_gehen_selbst_weiter() {
    let dir = tempfile::tempdir().unwrap();
    let store = FlowStore::new(dir.path());
    let product = flow("weg-17-3");
    assert!(product.of_product());
    store.save(&product).unwrap();
    store.save(&flow("f1")).unwrap();

    let mut found = Vec::new();
    store.recover(|cut| found.push(cut.id)).unwrap();
    assert_eq!(found, ["f1"]);
    assert_eq!(store.load("f1").unwrap().status, SessionStatus::Interrupted);
    assert_eq!(store.load("weg-17-3").unwrap(), product);
}

#[test]
fn ohne_verlauf_gibt_es_nichts_zu_melden() {
    let dir = tempfile::tempdir().unwrap();
    let none = dir.path().join("fehlt");
    HistoryStore::new(&none)
        .recover(|_| unreachable!())
        .unwrap();
    FlowStore::new(&none).recover(|_| unreachable!()).unwrap();
}
