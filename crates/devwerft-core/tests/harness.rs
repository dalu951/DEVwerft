//! Verhaltenstests für die Harness-Steuerung: Befehlsaufbau, Lesen der
//! Stream-JSON-Ausgabe und echte Prozesse mit einem nachgebauten Harness-Skript.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use devwerft_core::harness::{
    Autonomy, HarnessKind, SessionEvent, SessionProcess, SessionRequest, StreamParser, Tokens,
    build_command,
};

#[path = "common/shell.rs"]
mod shell;
use shell::sh;

fn request(kind: HarnessKind, autonomy: Autonomy) -> SessionRequest {
    SessionRequest {
        harness: kind,
        workdir: std::env::temp_dir(),
        task: "Füge eine Funktion add hinzu".into(),
        autonomy,
        resume: None,
        ask: false,
        steerable: false,
        attachments: Default::default(),
    }
}

// ---------- Befehlsaufbau ----------

#[test]
fn claude_vorsichtig_nutzt_accept_edits_und_stream_json() {
    let cmd = build_command(&request(HarnessKind::Claude, Autonomy::Careful)).unwrap();
    assert_eq!(cmd.program, "claude");
    let args = cmd.args.join(" ");
    assert!(args.starts_with("-p Füge eine Funktion add hinzu"));
    assert!(args.contains("--output-format stream-json --verbose"));
    assert!(args.contains("--permission-mode acceptEdits"));
    assert!(args.contains("--permission-prompts none"));
    assert!(args.contains("--append-system-prompt"));
    assert!(!args.contains("--resume"));
}

#[test]
fn claude_selbststaendig_nutzt_auto_modus() {
    let cmd = build_command(&request(HarnessKind::Claude, Autonomy::Autonomous)).unwrap();
    assert!(cmd.args.join(" ").contains("--permission-mode auto"));
}

#[test]
fn qwen_nutzt_approval_mode() {
    let careful = build_command(&request(HarnessKind::Qwen, Autonomy::Careful)).unwrap();
    assert_eq!(careful.program, "qwen");
    let args = careful.args.join(" ");
    assert!(args.contains("--output-format stream-json"));
    assert!(args.contains("--approval-mode auto-edit"));
    let auto = build_command(&request(HarnessKind::Qwen, Autonomy::Autonomous)).unwrap();
    assert!(auto.args.join(" ").contains("--approval-mode yolo"));
}

#[test]
fn arbeitsweise_wird_als_systemanweisung_mitgegeben() {
    let cmd = build_command(&request(HarnessKind::Claude, Autonomy::Careful)).unwrap();
    let pos = cmd
        .args
        .iter()
        .position(|a| a == "--append-system-prompt")
        .unwrap();
    let prompt = &cmd.args[pos + 1];
    assert!(prompt.contains("failing test"));
    assert!(prompt.contains("verification"));
}

#[test]
fn fortsetzen_haengt_resume_an() {
    let mut req = request(HarnessKind::Claude, Autonomy::Careful);
    req.resume = Some("abc-123".into());
    let cmd = build_command(&req).unwrap();
    assert!(cmd.args.join(" ").contains("--resume abc-123"));
}

#[test]
fn leere_aufgabe_und_fehlender_ordner_werden_abgelehnt() {
    let mut req = request(HarnessKind::Claude, Autonomy::Careful);
    req.task = "   ".into();
    assert!(build_command(&req).is_err());

    let mut req = request(HarnessKind::Claude, Autonomy::Careful);
    req.workdir = PathBuf::from("/gibt/es/sicher/nicht");
    assert!(build_command(&req).is_err());
}

#[test]
fn aufgabe_die_wie_option_aussieht_bleibt_ein_argument() {
    let mut req = request(HarnessKind::Claude, Autonomy::Careful);
    req.task = "--dangerously-skip-permissions".into();
    let cmd = build_command(&req).unwrap();
    assert_eq!(cmd.args[0], "-p");
    assert_eq!(cmd.args[1], "--dangerously-skip-permissions");
}

#[test]
fn ungueltige_resume_id_wird_abgelehnt() {
    let mut req = request(HarnessKind::Claude, Autonomy::Careful);
    req.resume = Some("--model x".into());
    assert!(build_command(&req).is_err());
}

// ---------- Stream-JSON lesen ----------

const CLAUDE_STREAM: &str = include_str!("fixtures/claude-stream.jsonl");
const QWEN_STREAM: &str = include_str!("fixtures/qwen-stream.jsonl");

fn parse_all(text: &str) -> Vec<SessionEvent> {
    let mut parser = StreamParser::default();
    text.lines().flat_map(|l| parser.line(l)).collect()
}

#[test]
fn claude_stream_wird_in_ereignisse_uebersetzt() {
    let events = parse_all(CLAUDE_STREAM);
    assert_eq!(
        events[0],
        SessionEvent::Started {
            session_id: "s-1".into(),
            model: Some("claude-opus-5-5".into())
        }
    );
    assert!(events.contains(&SessionEvent::Text {
        text: "Ich schreibe zuerst einen Test.".into()
    }));
    assert!(events.contains(&SessionEvent::Tool {
        name: "Edit".into(),
        detail: "src/lib.rs".into()
    }));
    assert!(events.contains(&SessionEvent::Tool {
        name: "Bash".into(),
        detail: "cargo test".into()
    }));
    assert!(events.contains(&SessionEvent::ToolFailed));
    assert_eq!(
        events.last().unwrap(),
        &SessionEvent::Finished {
            success: true,
            summary: "add ist umgesetzt, Tests grün.".into(),
            session_id: Some("s-1".into()),
            cost_usd: Some(0.42),
            tokens: None,
        }
    );
}

#[test]
fn qwen_stream_wird_gleich_behandelt() {
    let events = parse_all(QWEN_STREAM);
    assert!(matches!(&events[0], SessionEvent::Started { session_id, .. } if session_id == "q-1"));
    assert!(events.contains(&SessionEvent::Text {
        text: "Fertig.".into()
    }));
    assert!(matches!(
        events.last().unwrap(),
        SessionEvent::Finished {
            success: true,
            tokens: Some(Tokens {
                input: 30,
                output: 8
            }),
            ..
        }
    ));
}

#[test]
fn claude_tokens_zaehlen_zwischengespeicherte_eingaben_mit() {
    let mut parser = StreamParser::default();
    let events = parser.line(
        r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","total_cost_usd":0.1,"usage":{"input_tokens":5,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000,"output_tokens":42}}"#,
    );
    assert!(matches!(
        &events[0],
        SessionEvent::Finished {
            tokens: Some(Tokens {
                input: 1105,
                output: 42
            }),
            ..
        }
    ));
}

#[test]
fn fehlerhafte_ergebnisse_und_wiederholungen_werden_gemeldet() {
    let mut parser = StreamParser::default();
    let retry = parser.line(r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"error":"overloaded"}"#);
    assert_eq!(
        retry,
        [SessionEvent::Notice {
            message: "Verbindung wird erneut versucht (2/10): overloaded".into()
        }]
    );
    let failed = parser
        .line(r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in"}"#);
    assert_eq!(
        failed,
        [SessionEvent::Finished {
            success: false,
            summary: "Not logged in".into(),
            session_id: None,
            cost_usd: None,
            tokens: None
        }]
    );
}

#[test]
fn unbekannte_und_kaputte_zeilen_werden_ignoriert_oder_als_text_gezeigt() {
    let mut parser = StreamParser::default();
    assert!(parser.line("").is_empty());
    assert!(parser.line(r#"{"type":"stream_event"}"#).is_empty());
    assert_eq!(
        parser.line("Warnung: kein Sandbox"),
        [SessionEvent::Notice {
            message: "Warnung: kein Sandbox".into()
        }]
    );
}

#[test]
fn lange_details_werden_gekuerzt() {
    let long = "x".repeat(500);
    let line = format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"Bash","input":{{"command":"{long}"}}}}]}}}}"#
    );
    let events = StreamParser::default().line(&line);
    let SessionEvent::Tool { detail, .. } = &events[0] else {
        panic!("kein Tool-Ereignis");
    };
    assert!(detail.chars().count() <= 121);
    assert!(detail.ends_with('…'));
}

// ---------- echte Prozesse ----------

fn fake_harness() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-harness.sh")
}

#[test]
fn prozess_liefert_ereignisse_und_ende() {
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start(
        sh(),
        &[fake_harness().to_string_lossy().into_owned(), "ok".into()],
        &std::env::temp_dir(),
        move |event| {
            let _ = tx.send(event);
        },
    )
    .unwrap();
    let mut events = Vec::new();
    while let Ok(e) = rx.recv_timeout(Duration::from_secs(10)) {
        let done = matches!(e, SessionEvent::Finished { .. });
        events.push(e);
        if done {
            break;
        }
    }
    process.wait();
    assert!(matches!(events[0], SessionEvent::Started { .. }));
    assert!(matches!(
        events.last().unwrap(),
        SessionEvent::Finished { success: true, .. }
    ));
}

#[test]
fn absturz_ohne_ergebnis_meldet_fehler_mit_stderr() {
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start(
        sh(),
        &[
            fake_harness().to_string_lossy().into_owned(),
            "crash".into(),
        ],
        &std::env::temp_dir(),
        move |event| {
            let _ = tx.send(event);
        },
    )
    .unwrap();
    let last = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok())
        .find(|e| matches!(e, SessionEvent::Finished { .. }))
        .unwrap();
    process.wait();
    let SessionEvent::Finished {
        success, summary, ..
    } = last
    else {
        unreachable!()
    };
    assert!(!success);
    assert!(summary.contains("kaputt"));
}

#[test]
fn abbrechen_beendet_den_prozess() {
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start(
        sh(),
        &[fake_harness().to_string_lossy().into_owned(), "hang".into()],
        &std::env::temp_dir(),
        move |event| {
            let _ = tx.send(event);
        },
    )
    .unwrap();
    // Warten, bis der Prozess läuft.
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(10)).unwrap(),
        SessionEvent::Started { .. }
    ));
    process.stop();
    let last = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok())
        .find(|e| matches!(e, SessionEvent::Finished { .. }))
        .unwrap();
    assert!(matches!(
        last,
        SessionEvent::Finished { success: false, .. }
    ));
}

#[test]
fn fehlendes_programm_wird_gemeldet() {
    let result =
        SessionProcess::start("devwerft-gibt-es-nicht", &[], &std::env::temp_dir(), |_| {});
    assert!(result.is_err());
}

#[test]
fn modell_backend_kommt_als_umgebung_an_und_alte_variablen_fallen_weg() {
    use devwerft_core::models::HarnessEnv;

    let env = HarnessEnv {
        set: vec![("OPENAI_MODEL".into(), "qwen3-coder".into())],
        remove: vec!["QWEN_MODEL".into()],
        args: Vec::new(),
        ..HarnessEnv::default()
    };
    let script = r#"printf '{"type":"result","subtype":"success","is_error":false,"result":"%s|%s","session_id":"e"}\n' "$OPENAI_MODEL" "$QWEN_MODEL""#;
    // SAFETY: Nur dieser Test setzt QWEN_MODEL; der Wert soll im Kindprozess fehlen.
    unsafe { std::env::set_var("QWEN_MODEL", "alt") };
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start_with_env(
        sh(),
        &["-c".into(), script.into()],
        &std::env::temp_dir(),
        &env,
        move |event| {
            let _ = tx.send(event);
        },
    )
    .unwrap();
    let last = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok())
        .find(|e| matches!(e, SessionEvent::Finished { .. }))
        .unwrap();
    process.wait();
    let SessionEvent::Finished { summary, .. } = last else {
        unreachable!()
    };
    assert_eq!(summary, "qwen3-coder|");
}

#[cfg(unix)]
#[test]
fn eigenes_modell_meldet_keine_erfundenen_kosten() {
    use devwerft_core::models::HarnessEnv;

    let script = r#"printf '{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"e","total_cost_usd":0.18}\n'"#;
    for (address, expected) in [
        ("http://192.168.1.20:8096", None),
        ("https://api.anthropic.com", Some(0.18)),
    ] {
        let env = HarnessEnv {
            set: vec![("ANTHROPIC_BASE_URL".into(), address.into())],
            ..HarnessEnv::default()
        };
        let (tx, rx) = mpsc::channel();
        let process = SessionProcess::start_with_env(
            "sh",
            &["-c".into(), script.into()],
            &std::env::temp_dir(),
            &env,
            move |event| {
                let _ = tx.send(event);
            },
        )
        .unwrap();
        let cost = std::iter::from_fn(|| rx.recv_timeout(Duration::from_secs(10)).ok())
            .find_map(|e| match e {
                SessionEvent::Finished { cost_usd, .. } => Some(cost_usd),
                _ => None,
            })
            .unwrap();
        process.wait();
        assert_eq!(cost, expected, "{address}");
    }
}

#[test]
fn nur_lesen_nutzt_den_standardmodus_ohne_rueckfragen() {
    let claude = build_command(&request(HarnessKind::Claude, Autonomy::ReadOnly)).unwrap();
    let args = claude.args.join(" ");
    assert!(args.contains("--permission-mode default"), "{args}");
    assert!(args.contains("--permission-prompts none"), "{args}");
    let qwen = build_command(&request(HarnessKind::Qwen, Autonomy::ReadOnly)).unwrap();
    assert!(qwen.args.join(" ").contains("--approval-mode default"));
}

#[test]
fn kosten_beim_fortsetzen_zaehlen_nur_den_neuen_lauf() {
    use devwerft_core::harness::own_cost;

    let claude = HarnessKind::Claude.sums_cost(false);
    assert_eq!(own_cost(claude, None, Some(0.5)), Some(0.5));
    assert_eq!(own_cost(claude, Some(0.5), Some(0.75)), Some(0.25));
    // Vor 2.1.277 zählte Claude Code jeden Lauf einzeln.
    assert_eq!(own_cost(claude, Some(0.5), Some(0.25)), Some(0.25));
    let opencode = |ask| own_cost(HarnessKind::OpenCode.sums_cost(ask), Some(0.5), Some(0.75));
    assert_eq!(opencode(false), Some(0.75));
    // Mit Rückfragen zählt es die ganze Unterhaltung (ADR-0082).
    assert_eq!(opencode(true), Some(0.25));
    assert_eq!(own_cost(claude, Some(0.5), None), None);

    let finished = SessionEvent::Finished {
        success: true,
        summary: String::new(),
        session_id: None,
        cost_usd: Some(0.75),
        tokens: None,
    };
    assert!(matches!(
        finished.with_own_cost(claude, Some(0.5)),
        SessionEvent::Finished { cost_usd: Some(c), .. } if c == 0.25
    ));
}

#[test]
fn claude_nennt_den_grund_wenn_schritte_ungeprueft_wegfielen() {
    let line = r#"{"type":"result","subtype":"success","is_error":true,"result":"Fast fertig","errors":["Auto mode could not check some actions Claude tried, so they did not run: Bash (8 calls). [auto_mode_unchecked]"]}"#;
    let events = StreamParser::default().line(line);
    let Some(SessionEvent::Finished {
        success: false,
        summary,
        ..
    }) = events.last()
    else {
        panic!("{events:?}");
    };
    assert!(summary.starts_with("Fast fertig\n\n"), "{summary}");
    assert!(summary.contains("weggelassen"), "{summary}");
}

/// Mitschnitt von Qwen Code 0.31.0 und Claude Code 2.1.357, gekürzt.
#[test]
fn ein_fehler_ohne_antwort_nennt_seinen_grund() {
    for line in [
        r#"{"type":"result","subtype":"error_during_execution","is_error":true,"error":{"message":"[API Error: 401 abgelehnt]"}}"#,
        r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["[API Error: 401 abgelehnt]"]}"#,
    ] {
        let events = StreamParser::default().line(line);
        let [
            SessionEvent::Finished {
                success, summary, ..
            },
        ] = &events[..]
        else {
            panic!("{events:?}");
        };
        assert!(!success);
        assert_eq!(summary, "[API Error: 401 abgelehnt]");
    }
}

#[test]
fn lange_auftraege_gehen_bei_claude_nicht_als_argument_mit() {
    let task = "Prüfe das. ".repeat(3_000);
    let mut req = request(HarnessKind::Claude, Autonomy::ReadOnly);
    req.task = task.clone();
    let command = build_command(&req).unwrap();
    assert!(command.stdin.unwrap().contains(task.trim()));
    assert!(command.args.iter().all(|a| a.len() < 10_000));
    req.task = "Prüfe das.".into();
    assert_eq!(build_command(&req).unwrap().stdin, None);
}
