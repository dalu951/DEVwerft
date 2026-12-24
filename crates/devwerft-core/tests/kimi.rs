//! Kimi Code über ACP starten (ADR-0082). Ein nachgebautes `kimi` spricht das
//! Protokoll wie Version 2.11. Ob die echten Versionen ihre Sperren halten,
//! prüft der Verträglichkeitswächter.
#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use devwerft_core::harness::{
    Answer, Autonomy, HarnessCommand, HarnessKind, SessionEvent, SessionProcess, SessionRequest,
    build_command,
};
use serde_json::json;

const FAKE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fake-kimi.mjs");

fn command(workdir: &Path, autonomy: Autonomy, ask: bool) -> HarnessCommand {
    let mut command = build_command(&SessionRequest {
        harness: HarnessKind::Kimi,
        workdir: workdir.to_path_buf(),
        task: "Los".into(),
        autonomy,
        resume: None,
        ask,
        steerable: false,
        attachments: Default::default(),
    })
    .unwrap();
    command.program = FAKE;
    command
}

fn start(command: &HarnessCommand) -> (SessionProcess, Receiver<SessionEvent>) {
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start_command(command, move |event| {
        let _ = tx.send(event);
    })
    .unwrap();
    (process, rx)
}

fn next(rx: &Receiver<SessionEvent>, want: impl Fn(&SessionEvent) -> bool) -> SessionEvent {
    loop {
        let event = rx.recv_timeout(Duration::from_secs(20)).expect("Ereignis");
        if want(&event) {
            return event;
        }
    }
}

fn request_id(event: SessionEvent) -> String {
    match event {
        SessionEvent::Approval { request_id, .. } | SessionEvent::Question { request_id, .. } => {
            request_id
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn fragen_und_freigaben_erreichen_den_menschen_und_zurueck() {
    let dir = tempfile::tempdir().unwrap();
    let (process, rx) = start(&command(dir.path(), Autonomy::Careful, true));

    let id = request_id(next(&rx, |e| matches!(e, SessionEvent::Question { .. })));
    let answers = BTreeMap::from([("Welche Farbe?".to_string(), "Blau".to_string())]);
    process.answer(&id, &Answer::Choose { answers }).unwrap();

    let id = request_id(next(&rx, |e| matches!(e, SessionEvent::Approval { .. })));
    process
        .answer(&id, &Answer::Deny { message: None })
        .unwrap();
    let approval = next(&rx, |e| matches!(e, SessionEvent::Approval { .. }));
    assert!(
        matches!(&approval, SessionEvent::Approval { tool, detail, .. } if tool == "Bash" && detail == "echo x > befehl.txt")
    );
    process
        .answer(&request_id(approval), &Answer::Allow)
        .unwrap();

    let end = next(&rx, |e| matches!(e, SessionEvent::Finished { .. }));
    assert!(
        matches!(&end, SessionEvent::Finished { success: true, session_id: Some(id), .. } if id == "session_1"),
        "{end:?}"
    );
    // Der Agent endet von selbst, sobald die App nichts mehr sagt.
    process.wait();
    assert!(dir.path().join("befehl.txt").exists());
    assert!(!dir.path().join("verboten.txt").exists());
}

#[test]
fn nur_lesen_haelt_ohne_den_menschen_zu_fragen() {
    let dir = tempfile::tempdir().unwrap();
    let (process, rx) = start(&command(dir.path(), Autonomy::ReadOnly, false));
    let end = next(&rx, |e| {
        !matches!(e, SessionEvent::Text { .. } | SessionEvent::Started { .. })
    });
    assert!(matches!(end, SessionEvent::Finished { success: true, .. }));
    process.wait();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

/// Ein `kimi`, das nur seine Version nennt und die Sperre festhält.
fn printing(dir: &Path, version: &str) -> PathBuf {
    let source = dir.join("quelle");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo {version}; else \
         printf %s \"$KIMI_CODE_TOOLS_DISABLED\" > sperre; fi\n"
    );
    fs::write(&source, script).unwrap();
    let program = dir.join("kimi");
    // Ein eigener Prozess legt das Programm an, sonst droht „Text file busy“.
    let done = std::process::Command::new("install")
        .args(["-m", "755"])
        .args([&source, &program])
        .status();
    assert!(done.unwrap().success());
    program
}

#[test]
fn nur_lesen_verlangt_eine_version_mit_sperre() {
    let dir = tempfile::tempdir().unwrap();
    for (version, refused) in [("2.10.2", true), ("unlesbar", true), ("2.11.0", false)] {
        let mut command = command(dir.path(), Autonomy::ReadOnly, false);
        command.program = printing(dir.path(), version).display().to_string().leak();
        let started = SessionProcess::start_command(&command, |_| {});
        match started {
            Err(err) => assert!(refused && err.to_string().contains("2.11"), "{err}"),
            Ok(process) => {
                assert!(!refused, "{version}");
                process.wait();
            }
        }
    }
}

#[test]
fn sperren_des_nutzers_kommen_dazu() {
    let dir = tempfile::tempdir().unwrap();
    let settings = dir.path().join("einstellungen");
    fs::create_dir(&settings).unwrap();
    fs::write(
        settings.join("config.toml"),
        "[tools]\ndisabled = [\"FetchURL\"]\n",
    )
    .unwrap();
    let mut command = command(dir.path(), Autonomy::Careful, false);
    command.program = printing(dir.path(), "2.11.0").display().to_string().leak();
    command
        .env
        .put("KIMI_CODE_HOME", &settings.display().to_string());
    SessionProcess::start_command(&command, |_| {})
        .unwrap()
        .wait();
    let off = fs::read_to_string(dir.path().join("sperre")).unwrap();
    assert_eq!(off, "AskUserQuestion,Bash,CronCreate,CronDelete,FetchURL");
}

/// Kimi Code merkt sich beim ersten Auftrag, welche Werkzeuge es gibt.
fn started(tools: &[&str], autonomy: Autonomy) -> String {
    let dir = tempfile::tempdir().unwrap();
    let session = dir
        .path()
        .join("kimi/sessions/wd_1/session_alt/agents/main");
    fs::create_dir_all(&session).unwrap();
    let tools: Vec<_> = tools.iter().map(|name| json!({ "name": name })).collect();
    fs::write(
        session.join("wire.jsonl"),
        format!("{}\n", json!({ "type": "tools.settled", "tools": tools })),
    )
    .unwrap();
    let mut command = command(dir.path(), autonomy, false);
    let order = command.acp.as_mut().unwrap();
    order.resume = Some("session_alt".into());
    let home = dir.path().join("kimi").display().to_string();
    command.env.put("KIMI_CODE_HOME", &home);
    let (process, rx) = start(&command);
    let event = next(&rx, |e| matches!(e, SessionEvent::Started { .. }));
    process.wait();
    match event {
        SessionEvent::Started { session_id, .. } => session_id,
        other => panic!("{other:?}"),
    }
}

#[test]
fn nach_nur_lesen_beginnt_fuer_mehr_rechte_eine_neue_unterhaltung() {
    let reads = ["Read", "Grep"];
    assert_eq!(started(&reads, Autonomy::ReadOnly), "session_alt");
    assert_eq!(started(&reads, Autonomy::Careful), "session_1");
    let writes = ["Read", "Write", "Edit", "Agent"];
    assert_eq!(started(&writes, Autonomy::Careful), "session_alt");
}
