//! Anhalten und Zeitlimit mit echten Prozessen (ADR-0050), auf jedem System:
//! Danach darf nichts mehr laufen, auch nicht, was sich abgesetzt hat. Der
//! Nachkomme schreibt deshalb laufend in eine Datei; wächst sie nicht mehr, ist
//! er wirklich weg.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use devwerft_core::care::DirRunner;
use devwerft_core::ecc::RunError;
use devwerft_core::flow::{CheckOutcome, Checker, SystemChecker};
use devwerft_core::harness::{SessionEvent, SessionProcess};
use devwerft_core::journey::PatientRunner;
use devwerft_core::sandbox::{self, Job, Stopped};
use tempfile::TempDir;

const INIT: &str = r#"{"type":"system","subtype":"init","session_id":"s","model":"m"}"#;
const RESULT: &str =
    r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s"}"#;

/// Ein Ordner mit einem Starter, der über einen schon beendeten
/// Zwischenprozess einen dauerhaft laufenden Nachkommen hinterlässt.
struct Stage {
    dir: TempDir,
}

/// Was der Starter nach dem Nachkommen tut.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    /// Läuft weiter und überhört Bitten.
    Hang,
    /// Meldet ein Ergebnis und endet nicht.
    ResultThenHang,
    /// Endet, während der Nachkomme die Ausgabe offen hält.
    Exit,
}

impl Stage {
    fn new(then: Then) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let result = if then == Then::Hang { "" } else { RESULT };
        #[cfg(unix)]
        {
            let after = if then == Then::Exit {
                ""
            } else {
                "while :; do sleep 0.2; done"
            };
            fs::write(
                dir.path().join("beat.sh"),
                "trap '' TERM\nwhile :; do echo x >> beat.txt; sleep 0.05; done\n",
            )
            .unwrap();
            // `setsid` wie Agenten, die Befehle in einer eigenen Sitzung starten.
            let apart = if cfg!(target_os = "linux") {
                "setsid "
            } else {
                ""
            };
            fs::write(
                dir.path().join("lead.sh"),
                format!(
                    "trap '' TERM\nsh -c '{apart}sh beat.sh & {pause}'{keep}\n\
                     while [ ! -s beat.txt ]; do sleep 0.02; done\n\
                     echo '{INIT}'\n[ -z '{result}' ] || echo '{result}'\n{after}\n",
                    // Ohne Markierung (macOS) muss die Verwandtschaft bestehen.
                    pause = if cfg!(target_os = "linux") {
                        ""
                    } else {
                        "wait"
                    },
                    keep = if cfg!(target_os = "linux") { "" } else { " &" },
                ),
            )
            .unwrap();
        }
        #[cfg(windows)]
        {
            let start = |file: &str| {
                format!(
                    "Start-Process -NoNewWindow powershell -ArgumentList \
                     '-NoProfile','-ExecutionPolicy','Bypass','-File','{file}'\n"
                )
            };
            fs::write(
                dir.path().join("beat.ps1"),
                "while ($true) { [IO.File]::AppendAllText(\"$PSScriptRoot\\beat.txt\", 'x'); \
                 Start-Sleep -Milliseconds 50 }\n",
            )
            .unwrap();
            // Endet sofort: Danach führt keine Spur mehr zum Nachkommen.
            fs::write(dir.path().join("middle.ps1"), start("beat.ps1")).unwrap();
            let after = if then == Then::Exit {
                ""
            } else {
                "Start-Sleep 600"
            };
            let result = if result.is_empty() {
                String::new()
            } else {
                format!("[Console]::Out.WriteLine('{result}')")
            };
            fs::write(
                dir.path().join("lead.ps1"),
                format!(
                    "{}while (-not (Test-Path beat.txt)) {{ Start-Sleep -Milliseconds 50 }}\n\
                     Start-Sleep 2\n\
                     [Console]::Out.WriteLine('{INIT}')\n{result}\n{after}\n",
                    start("middle.ps1")
                ),
            )
            .unwrap();
        }
        Self { dir }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn call(&self) -> (&'static str, Vec<String>) {
        let words: (&str, &[&str]) = if cfg!(windows) {
            (
                "powershell",
                &[
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                    "lead.ps1",
                ],
            )
        } else {
            ("sh", &["lead.sh"])
        };
        (words.0, words.1.iter().map(ToString::to_string).collect())
    }

    fn session(&self) -> (SessionProcess, Receiver<SessionEvent>) {
        let (tx, rx) = mpsc::channel();
        let (program, args) = self.call();
        let process = SessionProcess::start(program, &args, self.path(), move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        (process, rx)
    }

    fn command(&self) -> Command {
        let (program, args) = self.call();
        sandbox::command(&Job {
            program,
            args: &args,
            workdir: self.path(),
            harness: None,
            read_only: false,
            fenced: false,
            reads: &[],
        })
        .unwrap()
    }

    fn beats(&self) -> u64 {
        fs::metadata(self.path().join("beat.txt")).map_or(0, |m| m.len())
    }

    fn started(&self) {
        let since = Instant::now();
        while self.beats() == 0 {
            assert!(since.elapsed() < Duration::from_secs(60), "kein Nachkomme");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn assert_silent(&self) {
        let before = self.beats();
        assert!(before > 0, "der Nachkomme lief nie");
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(self.beats(), before, "ein Kindprozess läuft weiter");
    }
}

fn wait_for(rx: &Receiver<SessionEvent>, wanted: impl Fn(&SessionEvent) -> bool) {
    loop {
        let event = rx.recv_timeout(Duration::from_secs(60)).unwrap();
        if wanted(&event) {
            return;
        }
    }
}

#[test]
fn anhalten_beendet_auch_wer_nicht_hoeren_will() {
    let stage = Stage::new(Then::Hang);
    let (process, rx) = stage.session();
    wait_for(&rx, |e| matches!(e, SessionEvent::Started { .. }));
    assert!(process.is_running());
    let since = Instant::now();
    process.stop();
    wait_for(&rx, |e| {
        matches!(e, SessionEvent::Finished { success: false, .. })
    });
    process.wait();
    assert!(since.elapsed() < Duration::from_secs(20));
    stage.assert_silent();
}

#[test]
fn anhalten_wirkt_auch_nach_dem_ergebnis() {
    let stage = Stage::new(Then::ResultThenHang);
    let (process, rx) = stage.session();
    wait_for(&rx, |e| {
        matches!(e, SessionEvent::Finished { success: true, .. })
    });
    let since = Instant::now();
    process.wait_or_stop(&AtomicBool::new(true));
    assert!(since.elapsed() < Duration::from_secs(20));
    stage.assert_silent();
}

#[test]
fn zurueckgelassene_prozesse_halten_keinen_lauf_auf() {
    let stage = Stage::new(Then::Exit);
    let (process, rx) = stage.session();
    let since = Instant::now();
    process.wait();
    assert!(since.elapsed() < Duration::from_secs(30));
    wait_for(&rx, |e| {
        matches!(e, SessionEvent::Finished { success: true, .. })
    });
    stage.assert_silent();
}

#[test]
fn abbruch_und_zeitlimit_beenden_den_ganzen_baum() {
    for reason in [Stopped::Cancelled, Stopped::TimedOut] {
        let stage = Stage::new(Then::Hang);
        let cancel = AtomicBool::new(false);
        let limit = if reason == Stopped::TimedOut { 8 } else { 600 };
        let done = std::thread::scope(|s| {
            let run = s.spawn(|| {
                sandbox::finish(stage.command(), None, Duration::from_secs(limit), &cancel).unwrap()
            });
            stage.started();
            if reason == Stopped::Cancelled {
                cancel.store(true, Ordering::Relaxed);
            }
            run.join().unwrap()
        });
        assert_eq!(done.stopped, Some(reason));
        assert!(!done.success);
        stage.assert_silent();
    }
}

/// Ein Projekt, dessen Tests nie enden, wie es ein Agent schreiben kann.
fn endless_project() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let beat = dir.path().join("beat.txt");
    fs::write(
        dir.path().join("package.json"),
        r#"{"scripts":{"test":"node endlos.mjs"}}"#,
    )
    .unwrap();
    fs::write(dir.path().join("package-lock.json"), "{}").unwrap();
    fs::write(
        dir.path().join("endlos.mjs"),
        "import { appendFileSync } from 'node:fs';\n\
         console.log('Test 1 läuft');\n\
         setInterval(() => appendFileSync('beat.txt', 'x'), 50);\n",
    )
    .unwrap();
    (dir, beat)
}

#[test]
fn endloser_test_wird_beendet_und_verstaendlich_gemeldet() {
    let (dir, beat) = endless_project();
    let runner = PatientRunner::new(Arc::default(), Duration::from_secs(10));
    match runner.run_in(dir.path(), "node", &["--version"]) {
        Err(RunError::NotFound(_)) => return,
        other => assert!(other.unwrap().success),
    }
    let checker = SystemChecker::new(dir.path(), runner);
    let check = checker.checks().remove(0);
    let result = checker.run(&check);
    assert_eq!(result.outcome, CheckOutcome::TimedOut, "{}", result.output);
    assert!(result.failed());
    assert!(result.output.contains("Test 1 läuft"), "{}", result.output);
    assert!(
        result
            .output
            .contains("Nach 10 Sekunden abgebrochen: `npm run test` wurde nicht fertig"),
        "{}",
        result.output
    );
    let size = fs::metadata(&beat).unwrap().len();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(fs::metadata(&beat).unwrap().len(), size);
}

/// Beendet jemand DEVwerft samt allem, was es gestartet hat, trifft es den
/// Agenten oft zuerst. DEVwerft darf ihm das nicht mehr als Fehler anlasten,
/// sonst steht nach dem Neustart „gescheitert“ da, statt dass es weitergeht.
#[test]
fn ein_wortloses_ende_gilt_erst_wenn_die_app_es_ueberlebt() {
    let quiet = |script: &str| {
        let dir = tempfile::tempdir().unwrap();
        let (program, flag) = if cfg!(windows) {
            ("cmd", "/c")
        } else {
            ("sh", "-c")
        };
        let since = Instant::now();
        let (tx, rx) = mpsc::channel();
        SessionProcess::start(
            program,
            &[flag.into(), script.into()],
            dir.path(),
            move |event| {
                let _ = tx.send((since.elapsed(), event));
            },
        )
        .unwrap()
        .wait();
        rx.iter().last().unwrap()
    };
    let (after, end) = quiet("exit 1");
    assert!(after >= Duration::from_millis(1500), "Schon nach {after:?}");
    assert!(
        matches!(end, SessionEvent::Finished { success: false, summary, .. }
            if summary == "Der Agent wurde mit Code 1 beendet.")
    );
}
