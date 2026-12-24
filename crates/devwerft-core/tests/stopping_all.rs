//! Das Ende der App (ADR-0050). Eigene Testdatei, weil es alle Läufe des
//! Prozesses trifft. Unter Windows erledigt das System selbst.
#![cfg(unix)]

use std::fs;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use devwerft_core::harness::{SessionEvent, SessionProcess};
use devwerft_core::sandbox;

#[test]
fn mit_der_app_enden_alle_laeufe() {
    let dir = tempfile::tempdir().unwrap();
    let script = "trap '' TERM; while :; do echo x >> beat; sleep 0.05; done".to_string();
    let (tx, rx) = mpsc::channel();
    let process = SessionProcess::start("sh", &["-c".into(), script], dir.path(), move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    let beats = || fs::metadata(dir.path().join("beat")).map_or(0, |m| m.len());
    let since = Instant::now();
    while beats() == 0 {
        assert!(since.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!sandbox::ending());
    sandbox::stop_all();
    assert!(sandbox::ending());
    let before = beats();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(beats(), before);
    process.wait();
    assert!(matches!(
        rx.iter().last(),
        Some(SessionEvent::Finished { success: false, .. })
    ));

    // Der Ablauf darf jetzt keinen neuen Agenten mehr nachschieben.
    assert!(
        SessionProcess::start("sh", &["-c".into(), "true".into()], dir.path(), |_| {}).is_err()
    );
}
