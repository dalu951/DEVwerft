//! Nachsteuern, während der Agent arbeitet (ADR-0070): Warteschlange im
//! Verlauf und Zwischenrufe über stdin.

use std::path::PathBuf;

use devwerft_core::attachments::Selection;
use devwerft_core::harness::{
    Autonomy, HarnessKind, SessionEvent, SessionRequest, StreamFormat, StreamParser, build_command,
};
use devwerft_core::history::{
    Entry, HistoryStore, MAX_QUEUED, QueueError, SessionRecord, SessionStatus, message_id,
};

fn record() -> SessionRecord {
    let mut record = SessionRecord::new("s", PathBuf::from("/p"), HarnessKind::Claude, 1);
    record.begin_turn("Auftrag", 1);
    record
}

fn finished(success: bool) -> SessionEvent {
    SessionEvent::Finished {
        success,
        summary: String::new(),
        session_id: Some("agent".into()),
        cost_usd: None,
        tokens: None,
    }
}

fn waiting(record: &SessionRecord) -> Vec<&str> {
    record.queue.iter().map(|q| q.text.as_str()).collect()
}

fn tasks(record: &SessionRecord) -> Vec<&str> {
    let texts = record.entries.iter().filter_map(|e| match e {
        Entry::Task { text, .. } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn drei_nachrichten_kommen_in_gewaehlter_reihenfolge_genau_einmal_an() {
    let mut r = record();
    for (id, text) in [("a", "eins"), ("b", "zwei"), ("c", "drei")] {
        r.enqueue(id, text, None).unwrap();
    }
    r.reorder("c", 0).unwrap();
    r.reorder("a", 99).unwrap();
    assert_eq!(waiting(&r), ["drei", "zwei", "eins"]);
    r.apply(&finished(true), 2);
    while r.begin_queued(3).is_some() {
        assert_eq!(r.status, SessionStatus::Running);
        r.apply(&finished(true), 4);
    }
    assert_eq!(tasks(&r), ["Auftrag", "drei", "zwei", "eins"]);
    assert!(r.queue.is_empty());
    assert!(r.begin_queued(5).is_none());
}

#[test]
fn nach_einem_absturz_warten_sie_noch() {
    let dir = tempfile::tempdir().unwrap();
    let store = HistoryStore::new(dir.path());
    let mut r = record();
    for (id, text) in [("a", "eins"), ("b", "zwei"), ("c", "drei")] {
        r.enqueue(id, text, None).unwrap();
    }
    r.mark_said("b", true);
    store.save(&r).unwrap();
    // Die App stürzt ab: Gesagtes ohne Bestätigung wartet wieder.
    let loaded = store.load("s").unwrap();
    assert_eq!(waiting(&loaded), ["eins", "zwei", "drei"]);
    assert!(loaded.queue.iter().all(|q| !q.said));
    // Der Agent stürzt ab: ebenso.
    r.apply(&finished(false), 2);
    assert_eq!(waiting(&r), ["eins", "zwei", "drei"]);
    assert!(r.queue.iter().all(|q| !q.said));
    assert_eq!(tasks(&r), ["Auftrag"]);
}

#[test]
fn verlaeufe_ohne_warteschlange_bleiben_lesbar() {
    let json = serde_json::to_value(record()).unwrap();
    assert!(json.get("queue").is_none());
    assert!(
        serde_json::from_value::<SessionRecord>(json)
            .unwrap()
            .queue
            .is_empty()
    );
}

#[test]
fn gesagtes_wird_erst_mit_der_bestaetigung_zum_auftrag() {
    let mut r = record();
    r.enqueue("a", " eins ", None).unwrap();
    r.enqueue("b", "zwei", None).unwrap();
    assert_eq!(r.sayable("b"), Ok("zwei"));
    r.mark_said("b", true);
    // Unterwegs lässt sich nichts mehr ändern und nichts doppelt sagen.
    assert_eq!(r.withdraw("b"), Err(QueueError::Said));
    assert_eq!(r.reorder("b", 0), Err(QueueError::Said));
    assert_eq!(r.sayable("b"), Err(QueueError::Said));
    let heard = SessionEvent::Heard { id: "b".into() };
    r.apply(&heard, 2);
    r.apply(&heard, 2);
    assert_eq!(tasks(&r), ["Auftrag", "zwei"]);
    assert_eq!(waiting(&r), ["eins"]);
}

#[test]
fn zurueckziehen_und_grenzen() {
    let mut r = record();
    assert_eq!(r.enqueue("a", "  ", None), Err(QueueError::Empty));
    let long = "x".repeat(200_001);
    assert_eq!(r.enqueue("a", &long, None), Err(QueueError::TooLong));
    r.enqueue("a", "eins", None).unwrap();
    assert_eq!(r.withdraw("a").unwrap().text, "eins");
    assert_eq!(r.withdraw("a"), Err(QueueError::Gone));
    for n in 0..MAX_QUEUED {
        r.enqueue(&n.to_string(), "x", None).unwrap();
    }
    assert_eq!(r.enqueue("mehr", "x", None), Err(QueueError::Full));
}

#[test]
fn ids_sind_uuids() {
    let id = message_id();
    let lengths: Vec<_> = id.split('-').map(str::len).collect();
    assert_eq!(lengths, [8, 4, 4, 4, 12]);
    assert_eq!(id.as_bytes()[14], b'4');
    assert!(matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
    assert_ne!(id, message_id());
}

#[test]
fn anhaenge_bleiben_bei_ihrer_nachricht() {
    let mut r = record();
    let chosen = Selection {
        set: "ordner".into(),
        files: vec!["bild.png".into()],
    };
    r.enqueue("a", "So", Some(&chosen)).unwrap();
    assert_eq!(r.attachments.as_deref(), Some("ordner"));
    assert_eq!(r.sayable("a"), Err(QueueError::HasFiles));
    let next = r.begin_queued(2).unwrap();
    assert_eq!(next.files, ["bild.png"]);
    let Some(Entry::Task { files, .. }) = r.entries.last() else {
        panic!("kein Auftrag");
    };
    assert_eq!(files, &["bild.png"]);
    // Startet der Agent nicht, wartet alles wie vorher.
    let before = next.clone();
    r.give_back(next);
    assert_eq!(r.queue, [before]);
    assert_eq!(tasks(&r), ["Auftrag"]);
}

fn request(harness: HarnessKind, steerable: bool) -> SessionRequest {
    SessionRequest {
        harness,
        workdir: std::env::temp_dir(),
        task: "Los".into(),
        autonomy: Autonomy::Careful,
        resume: None,
        ask: false,
        steerable,
        attachments: Default::default(),
    }
}

#[test]
fn nur_claude_code_hoert_waehrend_der_arbeit_zu() {
    let command = build_command(&request(HarnessKind::Claude, true)).unwrap();
    let args = command.args.join(" ");
    assert!(args.starts_with("-p --input-format stream-json"));
    assert!(args.contains("--replay-user-messages"));
    // Rückfragen bleiben aus, wenn niemand sie wollte.
    assert!(args.contains("--permission-prompts none"));
    assert!(command.stdin.is_some());

    let command = build_command(&request(HarnessKind::Claude, false)).unwrap();
    assert!(!command.args.iter().any(|a| a == "--replay-user-messages"));
    for kind in HarnessKind::ALL.into_iter().filter(|k| !k.steerable()) {
        let mut request = request(kind, true);
        request.autonomy = Autonomy::Autonomous;
        let command = build_command(&request).unwrap();
        // Antigravity CLI bekommt seinen Auftrag über stdin (ADR-0093).
        let by_stdin = kind == HarnessKind::Antigravity;
        assert_eq!(command.stdin.is_some(), by_stdin, "{kind:?}");
        assert!(!command.args.iter().any(|a| a.contains("replay")));
    }
}

#[test]
fn bestaetigungen_sind_keine_arbeitsschritte() {
    let mut parser = StreamParser::new(StreamFormat::Claude);
    let line =
        r#"{"type":"user","isReplay":true,"uuid":"u1","message":{"role":"user","content":"Halt"}}"#;
    assert_eq!(parser.line(line), [SessionEvent::Heard { id: "u1".into() }]);
    let line = r#"{"type":"user","uuid":"u2","message":{"role":"user","content":[{"type":"tool_result","is_error":false}]}}"#;
    assert!(parser.line(line).is_empty());
}

#[cfg(unix)]
mod process {
    use super::*;
    use devwerft_core::harness::{SayError, SessionProcess, Tokens};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    fn start(mode: &str, steerable: bool) -> (SessionProcess, Receiver<SessionEvent>) {
        let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/fake-steerable-harness.sh");
        let mut command = build_command(&request(HarnessKind::Claude, steerable)).unwrap();
        command.program = "sh";
        command.args.insert(0, script.display().to_string());
        command.stdin = Some("{}".into());
        command.env.put("STEER", mode);
        let (tx, rx) = channel();
        let process = SessionProcess::start_command(&command, move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        loop {
            let event = rx.recv_timeout(Duration::from_secs(10)).unwrap();
            // Die Bestätigung der Aufgabe selbst geht niemanden etwas an.
            assert!(!matches!(event, SessionEvent::Heard { .. }));
            if matches!(event, SessionEvent::Text { .. }) {
                return (process, rx);
            }
        }
    }

    /// Was bis zum Ende noch kam: Gelesenes und das eine Ergebnis.
    fn rest(process: SessionProcess, rx: Receiver<SessionEvent>) -> (Vec<String>, SessionEvent) {
        process.wait();
        let mut heard = Vec::new();
        let mut end = Vec::new();
        for event in rx {
            match event {
                SessionEvent::Heard { id } => {
                    assert!(end.is_empty(), "nach dem Ende gelesen");
                    heard.push(id);
                }
                SessionEvent::Finished { .. } => end.push(event),
                _ => {}
            }
        }
        assert_eq!(end.len(), 1, "{end:?}");
        (heard, end.remove(0))
    }

    fn end(event: &SessionEvent) -> (bool, &str, Option<f64>, Option<Tokens>) {
        let SessionEvent::Finished {
            success,
            summary,
            cost_usd,
            tokens,
            ..
        } = event
        else {
            unreachable!()
        };
        (*success, summary, *cost_usd, *tokens)
    }

    #[test]
    fn zwischenrufe_kommen_mitten_in_der_arbeit_an() {
        let (process, rx) = start("mitten", true);
        process.say("u1", "Halt,\n\"anders\"").unwrap();
        process.say("u2", "Und noch etwas").unwrap();
        let (heard, event) = rest(process, rx);
        assert_eq!(heard, ["u1", "u2"]);
        assert_eq!(end(&event).1, "fertig");
    }

    #[test]
    fn eine_spaete_nachricht_verlaengert_den_lauf() {
        let (process, rx) = start("spaet", true);
        process.say("u1", "Noch etwas").unwrap();
        let (heard, event) = rest(process, rx);
        assert_eq!(heard, ["u1"]);
        let tokens = Tokens {
            input: 20,
            output: 10,
        };
        // Kosten zählt Claude Code selbst fort, Tokens nicht.
        assert_eq!(end(&event), (true, "zweites", Some(0.75), Some(tokens)));
    }

    #[test]
    fn nach_einem_absturz_fehlt_die_bestaetigung() {
        let (process, rx) = start("absturz", true);
        process.say("u1", "Halt").unwrap();
        let (heard, event) = rest(process, rx);
        assert!(heard.is_empty());
        assert!(!end(&event).0);
    }

    #[test]
    fn scheitert_nur_das_nachgereichte_zaehlt_der_verbrauch_trotzdem() {
        let (process, rx) = start("absturz-danach", true);
        process.say("u1", "Noch etwas").unwrap();
        let (heard, event) = rest(process, rx);
        assert_eq!(heard, ["u1"]);
        let (success, _, cost, tokens) = end(&event);
        assert!(!success);
        assert_eq!(cost, Some(0.25));
        assert_eq!(tokens.unwrap().total(), 15);
    }

    #[test]
    fn ueberhoertes_macht_ein_gutes_ergebnis_nicht_schlecht() {
        let (process, rx) = start("ueberhoert", true);
        process.say("u1", "Noch etwas").unwrap();
        let (heard, event) = rest(process, rx);
        assert!(heard.is_empty());
        let (success, summary, cost, _) = end(&event);
        assert!(success);
        assert_eq!((summary, cost), ("erstes", Some(0.25)));
    }

    #[test]
    fn nach_dem_ende_und_ohne_zuhoerer_wird_nichts_gesagt() {
        let (process, rx) = start("nichts", false);
        assert_eq!(process.say("u1", "Hallo"), Err(SayError::Deaf));
        process.stop();
        rest(process, rx);

        let (process, rx) = start("mitten", true);
        process.say("u1", "a").unwrap();
        process.say("u2", "b").unwrap();
        while !matches!(rx.recv().unwrap(), SessionEvent::Finished { .. }) {}
        assert_eq!(process.say("u3", "zu spät"), Err(SayError::Finished));
        process.wait();
    }
}
