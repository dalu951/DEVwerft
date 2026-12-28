//! Kommt das Gespräch mit dem Agenten nicht zustande, läuft der Auftrag ohne
//! Rückfragen (ADR-0086). Ein Skript spielt Qwen Code.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use devwerft_core::harness::{
    Autonomy, HarnessCommand, HarnessKind, SessionEvent, SessionProcess, SessionRequest,
    build_command, build_command_with,
};
use devwerft_core::models::HarnessEnv;

const HELLO: &str =
    r#"read line; echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}'; read line"#;

/// Ein eigener Prozess legt das Programm an: Schriebe dieser hier selbst, könnte ein
/// gleichzeitig startender Test die offene Datei erben, und der Start scheitert mit
/// „Text file busy“.
fn install(program: &Path, text: &str) {
    let source = program.with_extension("quelle");
    fs::write(&source, text).unwrap();
    let done = std::process::Command::new("install")
        .args(["-m", "755"])
        .args([source.as_path(), program])
        .status();
    assert!(done.unwrap().success());
}

/// Ein Agent, der mit `--acp` tut, was in `talk` steht, und sonst arbeitet.
fn command(dir: &Path, talk: &str, work: &str) -> HarnessCommand {
    let script = dir.join("qwen");
    let text = format!(
        "#!/bin/sh\nif [ \"$1\" = --acp ]; then\n{talk}\nexit\nfi\necho \"$2\" >> auftrag.txt\n{work}\n"
    );
    install(&script, &text);
    let program: &'static str = Box::leak(script.display().to_string().into_boxed_str());
    let mut command = build_command(&SessionRequest {
        harness: HarnessKind::Qwen,
        workdir: dir.to_path_buf(),
        task: "Los".into(),
        autonomy: Autonomy::Careful,
        resume: None,
        ask: true,
        steerable: false,
        attachments: Default::default(),
    })
    .unwrap();
    command.program = program;
    command.fallback.as_mut().unwrap().program = program;
    command
}

const DONE: &str = r#"echo '{"type":"result","subtype":"success","is_error":false,"result":"Geschafft","session_id":"s-1"}'"#;

fn start(command: &HarnessCommand) -> (SessionProcess, Receiver<SessionEvent>) {
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start_command(command, move |event| {
        let _ = tx.send(event);
    })
    .unwrap();
    (process, rx)
}

/// Alle Ereignisse bis zum Ende des Laufs.
fn all(command: &HarnessCommand) -> Vec<SessionEvent> {
    let (process, rx) = start(command);
    process.wait();
    rx.try_iter().collect()
}

fn ends(events: &[SessionEvent]) -> Vec<(bool, &str)> {
    let ends = events.iter().filter_map(|event| match event {
        SessionEvent::Finished {
            success, summary, ..
        } => Some((*success, summary.as_str())),
        _ => None,
    });
    ends.collect()
}

fn says_so(events: &[SessionEvent]) -> bool {
    events.iter().any(|event| {
        matches!(event, SessionEvent::Notice { message } if message.contains("Qwen Code kann gerade nicht nachfragen"))
    })
}

#[test]
fn ohne_gespraech_arbeitet_der_agent_wie_bisher() {
    let refuse = format!(
        "{HELLO}; echo '{{\"id\":2,\"error\":{{\"code\":-32603,\"message\":\"kaputt\"}}}}'; exec sleep 60"
    );
    let no_mode = format!(
        "{HELLO}; echo '{{\"id\":2,\"result\":{{\"sessionId\":\"s\"}}}}'; read line; echo '{{\"id\":3,\"error\":{{\"message\":\"Modus fehlt\"}}}}'"
    );
    for talk in [
        // Eine Version, die den Schalter nicht kennt.
        "echo 'Unknown argument: acp' >&2; exit 1",
        // Eine, die ablehnt und dann nicht geht.
        &refuse,
        // Eine, der die verlangte Stufe fehlt.
        &no_mode,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let events = all(&command(dir.path(), talk, DONE));
        assert!(says_so(&events), "{talk}: {events:?}");
        assert_eq!(ends(&events), [(true, "Geschafft")], "{talk}");
        // Vom abgebrochenen Gespräch bleibt nichts im Verlauf.
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SessionEvent::Started { .. })),
            "{events:?}"
        );
    }
}

/// Gemini CLI übersieht über ACP eine Anmeldung, die nur in der Umgebung steht.
#[test]
fn gemini_arbeitet_auch_mit_anmeldung_aus_der_umgebung() {
    let locked = format!(
        "{HELLO}; echo '{{\"id\":2,\"error\":{{\"code\":-32000,\"message\":\"Gemini API key is missing\"}}}}'"
    );
    let done = r#"echo '{"type":"result","status":"success","stats":{}}'"#;
    let dir = tempfile::tempdir().unwrap();
    let script = command(dir.path(), &locked, done).program;
    let mut gemini = build_command(&SessionRequest {
        harness: HarnessKind::Gemini,
        workdir: dir.path().to_path_buf(),
        task: "Los".into(),
        autonomy: Autonomy::Careful,
        resume: None,
        ask: false,
        steerable: false,
        attachments: Default::default(),
    })
    .unwrap();
    gemini.program = script;
    gemini.fallback.as_mut().unwrap().program = script;
    let events = all(&gemini);
    assert!(
        events.iter().any(
            |e| matches!(e, SessionEvent::Notice { message } if message.contains("package.json"))
        ),
        "{events:?}"
    );
    assert!(ends(&events)[0].0, "{events:?}");
}

#[test]
fn der_lauf_gilt_auch_beim_wechsel_als_laufend() {
    let dir = tempfile::tempdir().unwrap();
    let (process, rx) = start(&command(dir.path(), "exit 1", "exec sleep 60"));
    let notice = rx.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(says_so(&[notice]));
    assert!(process.is_running());
    process.stop();
    process.wait();
    let events: Vec<_> = rx.try_iter().collect();
    assert_eq!(ends(&events).len(), 1, "{events:?}");
}

#[test]
fn wer_anhaelt_bekommt_keinen_zweiten_anlauf() {
    let dir = tempfile::tempdir().unwrap();
    let (process, rx) = start(&command(dir.path(), "exec sleep 60", DONE));
    let stopper = process.stopper();
    std::thread::sleep(Duration::from_millis(300));
    stopper.stop();
    process.wait();
    let events: Vec<_> = rx.try_iter().collect();
    assert!(!says_so(&events));
    assert!(!ends(&events)[0].0);
    assert!(!dir.path().join("auftrag.txt").exists());
}

#[test]
fn nichts_laeuft_doppelt() {
    // Nicht angemeldet: Auch der andere Weg scheiterte.
    let locked = format!(
        "{HELLO}; echo '{{\"id\":2,\"error\":{{\"code\":-32000,\"message\":\"Authentication required\"}}}}'"
    );
    // Der Auftrag war schon beim Agenten und kann etwas geändert haben.
    let halfway = format!(
        "{HELLO}; echo '{{\"id\":2,\"result\":{{\"sessionId\":\"s\"}}}}'; read line; echo '{{\"id\":3,\"result\":{{}}}}'; read line; exit 3"
    );
    for (talk, reason) in [(locked, "nicht angemeldet"), (halfway, "Code 3")] {
        let dir = tempfile::tempdir().unwrap();
        let events = all(&command(dir.path(), &talk, DONE));
        assert!(!says_so(&events), "{events:?}");
        let ends = ends(&events);
        assert!(ends.len() == 1 && ends[0].1.contains(reason), "{ends:?}");
        assert!(!dir.path().join("auftrag.txt").exists());
    }
}

/// Hat der Nutzer in Antigravity CLI alles erlaubt, bliebe „Rückfragen an mich“
/// ein leeres Versprechen: Es liefe jeder Befehl ohne Frage.
#[test]
fn erlaubt_der_nutzer_alles_startet_antigravity_mit_festen_regeln() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let settings = home.join(".gemini/antigravity-cli");
    fs::create_dir_all(&settings).unwrap();
    let script = dir.path().join("agy");
    let text = "#!/bin/sh\necho \"$*\" >> start.txt\nread line\necho '{\"event\":\"result\",\"result\":{\"status\":\"SUCCESS\",\"response\":\"\"}}'\n";
    install(&script, text);
    let program: &'static str = Box::leak(script.display().to_string().into_boxed_str());
    let mut env = HarnessEnv::default();
    env.put("HOME", &home.display().to_string());
    let request = SessionRequest {
        harness: HarnessKind::Antigravity,
        workdir: dir.path().to_path_buf(),
        task: "Los".into(),
        autonomy: Autonomy::Careful,
        resume: None,
        ask: true,
        steerable: false,
        attachments: Default::default(),
    };
    let mut command = build_command_with(&request, &env).unwrap();
    command.program = program;
    command.fallback.as_mut().unwrap().program = program;

    fs::write(
        settings.join("settings.json"),
        r#"{"toolPermission":"always-proceed","permissions":{"deny":["read_file(geheim)"]}}"#,
    )
    .unwrap();
    let events = all(&command);
    let told = |event: &SessionEvent| matches!(event, SessionEvent::Notice { message } if message.contains("ohne Rückfragen"));
    assert_eq!(events.iter().filter(|e| told(e)).count(), 1, "{events:?}");
    assert_eq!(ends(&events), [(true, "")]);
    let started = fs::read_to_string(dir.path().join("start.txt")).unwrap();
    assert!(!started.starts_with("acp"), "{started}");
    for rule in ["command(*)", "read_file(geheim)", "request-review"] {
        assert!(started.contains(rule), "{started}");
    }
}
