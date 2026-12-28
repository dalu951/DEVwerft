//! Rückfragen und Freigaben live (ADR-0026): Befehlsaufbau, Erkennen im
//! Stream und Antworten über stdin.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use devwerft_core::harness::{
    Answer, AnswerError, Autonomy, HarnessKind, SessionEvent, SessionRequest, StreamFormat,
    StreamParser, build_command,
};

#[path = "common/shell.rs"]
mod shell;
use shell::sh;

fn request(kind: HarnessKind, ask: bool) -> SessionRequest {
    SessionRequest {
        harness: kind,
        workdir: std::env::temp_dir(),
        task: "--Baue eine Suche".into(),
        autonomy: Autonomy::Careful,
        resume: None,
        ask,
        steerable: false,
        attachments: Default::default(),
    }
}

#[test]
fn claude_mit_rueckfragen_liest_aufgabe_von_stdin() {
    let cmd = build_command(&request(HarnessKind::Claude, true)).unwrap();
    let args = cmd.args.join(" ");
    assert!(args.starts_with("-p --input-format stream-json"));
    assert!(args.contains("--permission-prompt-tool stdio"));
    assert!(args.contains("--permission-prompts host"));
    assert!(!args.contains("--permission-prompts none"));
    assert!(!cmd.args.iter().any(|a| a.contains("Baue eine Suche")));
    let first: serde_json::Value = serde_json::from_str(cmd.stdin.as_deref().unwrap()).unwrap();
    assert_eq!(first["type"], "user");
    assert_eq!(first["message"]["content"], "--Baue eine Suche");
}

#[test]
fn ohne_rueckfragen_bleibt_alles_wie_bisher() {
    let cmd = build_command(&request(HarnessKind::Claude, false)).unwrap();
    assert_eq!(
        cmd.args[..2],
        ["-p".to_string(), "--Baue eine Suche".to_string()]
    );
    assert!(cmd.args.join(" ").contains("--permission-prompts none"));
    assert!(cmd.stdin.is_none());
}

#[test]
fn jeder_agent_kann_nachfragen_und_kennt_den_weg_ohne() {
    for kind in HarnessKind::ALL {
        assert!(kind.live_questions());
        let asking = build_command(&request(kind, true)).unwrap();
        let talks = asking.stdin.is_some() || asking.acp.is_some() || asking.codex.is_some();
        assert!(talks, "{kind:?}");
        let quiet = build_command(&request(kind, false)).unwrap();
        // Antigravity CLI bekommt jeden Auftrag über stdin (ADR-0093).
        assert_eq!(quiet.stdin.is_some(), kind == HarnessKind::Antigravity);
        assert!(quiet.codex.is_none());
        assert_eq!(quiet.fallback.is_some(), kind == HarnessKind::Gemini);
        match kind {
            // Claude Code spricht immer dasselbe Protokoll. Kimi Code erlaubt
            // ohne ACP alles, das wäre mehr als „Vorsichtig“.
            HarnessKind::Claude | HarnessKind::Kimi => assert!(asking.fallback.is_none()),
            // Gemini CLI spricht auch ohne Rückfragen ACP (ADR-0113).
            HarnessKind::Gemini => {
                let plain = asking.fallback.unwrap();
                assert!(plain.acp.is_none() && plain.args[0].starts_with("--prompt="));
            }
            _ => assert_eq!(*asking.fallback.unwrap(), quiet, "{kind:?}"),
        }
    }
}

#[test]
fn stream_erkennt_freigaben_fragen_und_rueckzug() {
    let mut parser = StreamParser::new(StreamFormat::Claude);
    let events = parser.line(r#"{"type":"control_request","request_id":"r1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm -rf build && npm   test"},"description":"Aufräumen"}}"#);
    assert_eq!(
        events,
        [SessionEvent::Approval {
            request_id: "r1".into(),
            tool: "Bash".into(),
            detail: "rm -rf build && npm test".into(),
            reason: Some("Aufräumen".into()),
        }]
    );
    let open = parser.take_requests();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].input["command"], "rm -rf build && npm   test");
    assert!(parser.take_requests().is_empty());

    let events = parser.line(r#"{"type":"control_request","request_id":"r2","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Welche DB?","header":"DB","multiSelect":true,"options":[{"label":"SQLite","description":"lokal"}]}]}}}"#);
    let SessionEvent::Question {
        request_id,
        questions,
    } = &events[0]
    else {
        panic!("{events:?}");
    };
    assert_eq!(request_id, "r2");
    assert_eq!(questions[0].question, "Welche DB?");
    assert!(questions[0].multi_select);
    assert_eq!(questions[0].options[0].label, "SQLite");
    assert!(parser.take_requests()[0].is_question());

    let events = parser.line(r#"{"type":"control_request","request_id":"r3","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","input":{"plan":"1. Tests\n2. Code"}}}"#);
    assert!(
        matches!(&events[0], SessionEvent::Approval { detail, .. } if detail == "1. Tests\n2. Code")
    );

    let events = parser.line(r#"{"type":"control_cancel_request","request_id":"r1"}"#);
    assert!(matches!(&events[0], SessionEvent::Answered { request_id, .. } if request_id == "r1"));

    // Andere Steuer-Anfragen (z. B. Hooks) sind keine Rückfragen.
    assert!(parser.line(r#"{"type":"control_request","request_id":"r4","request":{"subtype":"hook_callback"}}"#).is_empty());
}

#[test]
fn fragen_erscheinen_nicht_als_arbeitsschritt() {
    let mut parser = StreamParser::new(StreamFormat::Claude);
    let events = parser.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Kurze Frage."},{"type":"tool_use","name":"AskUserQuestion","input":{"questions":[]}}]}}"#);
    assert_eq!(
        events,
        [SessionEvent::Text {
            text: "Kurze Frage.".into()
        }]
    );
}

#[test]
fn ereignisse_fuers_handy_enthalten_keine_dateiinhalte() {
    let mut parser = StreamParser::new(StreamFormat::Claude);
    let big = "x".repeat(50_000);
    let line = format!(
        r#"{{"type":"control_request","request_id":"r1","request":{{"subtype":"can_use_tool","tool_name":"Write","input":{{"file_path":"src/a.rs","content":"{big}"}}}}}}"#
    );
    let events = parser.line(&line);
    let json = serde_json::to_string(&events[0]).unwrap();
    assert!(json.len() < 1000, "{}", json.len());
    assert!(json.contains("src/a.rs"));
    assert_eq!(
        parser.take_requests()[0].input["content"]
            .as_str()
            .unwrap()
            .len(),
        50_000
    );
}

#[test]
fn antworten_gehen_ueber_stdin_an_den_agenten() {
    use devwerft_core::harness::{HarnessCommand, SessionProcess};
    use std::path::PathBuf;

    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-live-harness.sh");
    let mut cmd: HarnessCommand = build_command(&request(HarnessKind::Claude, true)).unwrap();
    cmd.program = sh();
    cmd.args = vec![script.display().to_string()];
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start_command(&cmd, move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    let next = |want: &dyn Fn(&SessionEvent) -> bool| loop {
        let e = rx.recv_timeout(Duration::from_secs(10)).expect("Ereignis");
        if want(&e) {
            return e;
        }
    };

    next(&|e| matches!(e, SessionEvent::Approval { .. }));
    assert_eq!(process.open_requests(), ["req-a"]);
    // Eine Frage-Antwort passt nicht zu einer Freigabe.
    assert_eq!(
        process.answer(
            "req-a",
            &Answer::Choose {
                answers: BTreeMap::new()
            }
        ),
        Err(AnswerError::ApprovalNeedsDecision)
    );
    process.answer("req-a", &Answer::Allow).unwrap();
    // Doppelt (z. B. Handy und Desktop gleichzeitig): nur die erste zählt.
    assert_eq!(
        process.answer("req-a", &Answer::Allow),
        Err(AnswerError::NotOpen)
    );
    let answered = next(&|e| matches!(e, SessionEvent::Answered { .. }));
    assert!(matches!(answered, SessionEvent::Answered { ref summary, .. } if summary == "Erlaubt"));
    let echoed = next(&|e| matches!(e, SessionEvent::Text { .. }));
    let SessionEvent::Text { text } = echoed else {
        unreachable!()
    };
    let reply: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(reply["response"]["request_id"], "req-a");
    assert_eq!(reply["response"]["response"]["behavior"], "allow");
    assert_eq!(
        reply["response"]["response"]["updatedInput"]["command"],
        "npm test"
    );

    next(&|e| matches!(e, SessionEvent::Question { .. }));
    let answers = BTreeMap::from([("Welche Datenbank?".to_string(), "SQLite".to_string())]);
    process
        .answer("req-b", &Answer::Choose { answers })
        .unwrap();
    let echoed = next(&|e| matches!(e, SessionEvent::Text { .. }));
    let SessionEvent::Text { text } = echoed else {
        unreachable!()
    };
    let reply: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        reply["response"]["response"]["updatedInput"]["answers"]["Welche Datenbank?"],
        "SQLite"
    );

    // Vom Agenten zurückgezogen: offene Anfrage verschwindet.
    next(&|e| matches!(e, SessionEvent::Approval { request_id, .. } if request_id == "req-c"));
    let withdrawn = next(&|e| matches!(e, SessionEvent::Answered { .. }));
    assert!(
        matches!(withdrawn, SessionEvent::Answered { ref request_id, .. } if request_id == "req-c")
    );

    // Nach dem Ergebnis schließt Devwerft stdin, und der Agent endet.
    next(&|e| matches!(e, SessionEvent::Finished { success: true, .. }));
    assert!(process.open_requests().is_empty());
    assert_eq!(
        process.answer("req-c", &Answer::Allow),
        Err(AnswerError::NotOpen)
    );
    process.wait();
}
