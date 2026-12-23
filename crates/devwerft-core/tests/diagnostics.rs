//! Protokoll und Absturzbericht (ADR-0055). Für echte Abstürze startet sich
//! dieses Testprogramm selbst noch einmal.

use std::path::Path;
use std::process::Command;

use devwerft_core::diagnostics::{
    Cleaner, CrashKind, Diagnostics, Report, content_url, install, issue_url,
};
use devwerft_core::diagnostics::{fault, note, private_fault};

const CRASH: &str = "DEVWERFT_TESTABSTURZ";
const DIR: &str = "DEVWERFT_TESTORDNER";
const TOKEN: &str = "ghp_0123456789abcdefghijklmnopqrstuvwxyz";
const TASK: &str = "Baue einen Shop für Omas Marmelade";

fn open(dir: &Path) -> Diagnostics {
    Diagnostics::new(dir, "1.2.3", Cleaner::default())
}

/// Läuft nur als Kindprozess und stürzt dann wie gewünscht ab.
#[test]
fn absturz_im_kindprozess() {
    let (Ok(kind), Some(dir)) = (std::env::var(CRASH), std::env::var_os(DIR)) else {
        return;
    };
    install(Path::new(&dir), "1.2.3");
    note("Gestartet");
    fault(
        "Verlauf nicht gespeichert",
        format!("/home/oma/{TASK}/x.json: Verboten (os error 13)"),
    );
    private_fault("Mein Produkt unterbrochen", TASK);
    match kind.as_str() {
        "panic" => panic!("Token {TOKEN} für „{TASK}“ in /home/oma/projekt abgelehnt"),
        // Schneidet mitten in ein Zeichen. Rust zitiert dabei den ganzen Text.
        "slice" => drop(std::hint::black_box(TASK)[..18].to_string()),
        "abort" => std::process::abort(),
        // SAFETY: Der Absturz ist der Zweck.
        _ => unsafe { std::hint::black_box(std::ptr::without_provenance::<u8>(8)).read_volatile() }
            .to_string()
            .clear(),
    }
}

fn crash(kind: &str, dir: &Path) -> Report {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "absturz_im_kindprozess", "--nocapture"])
        .env(CRASH, kind)
        .env(DIR, dir)
        .env("USER", "oma")
        .output()
        .unwrap();
    assert!(!output.status.success(), "{kind} muss abstürzen");
    // Der nächste Start macht aus der Markierung einen Bericht.
    let next = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "naechster_start"])
        .env(DIR, dir)
        .status()
        .unwrap();
    assert!(next.success());
    open(dir).report()
}

#[test]
fn naechster_start() {
    if let (Err(_), Some(dir)) = (std::env::var(CRASH), std::env::var_os(DIR)) {
        install(Path::new(&dir), "1.2.3");
    }
}

/// Alles, was auf der Platte liegt, muss sauber sein, nicht nur der Bericht.
fn assert_private(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).to_lowercase();
        for private in [TOKEN, "ghp_", "Marmelade", "Shop", "oma", "/home"] {
            assert!(
                !text.contains(&private.to_lowercase()),
                "{private} steht in {}: {text}",
                path.display()
            );
        }
    }
}

#[test]
fn ein_testabsturz_ergibt_einen_lesbaren_bericht_ohne_vertrauliches() {
    let dir = tempfile::tempdir().unwrap();
    let report = crash("panic", dir.path());
    let crash = report.crash.unwrap();
    assert!(report.pending);
    assert_eq!(crash.kind, CrashKind::Panic);
    assert_eq!(crash.version, "1.2.3");
    assert_eq!(crash.message, "Token ‹Schlüssel› für ‹Text› in ‹Pfad›");
    let place = crash.place.unwrap();
    assert!(
        place.starts_with("crates/devwerft-core/tests/diagnostics.rs:"),
        "{place}"
    );
    let log: Vec<&str> = report
        .log
        .iter()
        .map(|line| line.split_once("  ").unwrap().1)
        .collect();
    assert_eq!(
        log,
        [
            "Gestartet",
            "Verlauf nicht gespeichert: ‹Pfad› (os error 13)",
            "Mein Produkt unterbrochen",
            "Absturz"
        ]
    );
    assert_private(dir.path());
}

#[test]
fn zitierte_auftraege_kommen_nicht_in_den_bericht() {
    let dir = tempfile::tempdir().unwrap();
    let crash = crash("slice", dir.path()).crash.unwrap();
    assert!(crash.message.contains("char boundary"), "{}", crash.message);
    assert_private(dir.path());
}

#[test]
fn speicherfehler_und_abbruch_ergeben_beim_naechsten_start_einen_bericht() {
    for (kind, name) in [("segv", "SIGSEGV"), ("abort", "SIGABRT")] {
        // Windows meldet einen Abbruch nicht an die App.
        if cfg!(windows) && kind == "abort" {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let report = crash(kind, dir.path());
        let crash = report.crash.unwrap();
        assert!(report.pending);
        assert_eq!(crash.kind, CrashKind::Signal);
        if cfg!(unix) {
            assert!(crash.message.starts_with(name), "{}", crash.message);
        }
        assert_private(dir.path());

        // Einmal gemeldet, nicht bei jedem Start.
        open(dir.path()).seen().unwrap();
        assert!(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "naechster_start"])
                .env(DIR, dir.path())
                .status()
                .unwrap()
                .success()
        );
        assert!(!open(dir.path()).report().pending);
    }
}

#[test]
fn gesehene_abstuerze_bleiben_abrufbar() {
    let dir = tempfile::tempdir().unwrap();
    open(dir.path()).seen().unwrap();
    assert_eq!(open(dir.path()).report(), Report::default());
    let before = crash("panic", dir.path()).crash;
    let diagnostics = open(dir.path());
    diagnostics.seen().unwrap();
    let after = diagnostics.report();
    assert!(!after.pending);
    assert_eq!(after.crash, before);
}

#[test]
fn das_protokoll_bleibt_begrenzt_und_wiederholt_sich_nicht() {
    let dir = tempfile::tempdir().unwrap();
    let diagnostics = open(dir.path());
    for _ in 0..5 {
        diagnostics.note("immer dasselbe");
    }
    assert_eq!(diagnostics.report().log.len(), 1);
    for nr in 0..8_000 {
        diagnostics.fault(
            "Verlauf nicht gespeichert",
            &format!("Versuch {nr} schlug fehl"),
        );
    }
    let size: u64 = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .sum();
    assert!(size < 300_000, "{size}");
    let log = diagnostics.report().log;
    assert_eq!(log.len(), 60);
    assert!(log[59].ends_with("Versuch 7999 schlug fehl"));
}

#[test]
fn ein_unbeschreibbarer_ordner_stoert_nicht() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("datei");
    std::fs::write(&file, "x").unwrap();
    let diagnostics = open(&file);
    diagnostics.note("geht nicht");
    assert_eq!(diagnostics.report(), Report::default());
}

#[test]
fn die_adresse_traegt_nur_die_version() {
    assert_eq!(
        issue_url("0.1.1&body=x"),
        "https://github.com/dalu951/devwerft/issues/new?template=fehler.yml&version=0.1.1bodyx"
    );
    assert_eq!(
        content_url("0.1.1&body=x"),
        "https://github.com/dalu951/devwerft/issues/new?template=ki-inhalt.yml&version=0.1.1bodyx"
    );
}
