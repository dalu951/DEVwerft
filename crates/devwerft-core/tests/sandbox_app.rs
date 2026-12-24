//! Der Schutz, wie ihn die App einschaltet: einmal für alle Starts. Eigene
//! Testdatei, weil er für den ganzen Prozess gilt.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use devwerft_core::care::DirRunner;
use devwerft_core::harness::{SessionEvent, SessionProcess};
use devwerft_core::journey::PatientRunner;
use devwerft_core::sandbox::{self, Level, ProjectSandbox, Sandbox};

#[test]
fn gilt_fuer_pruefungen_und_sitzungen_bis_das_projekt_ihn_abschaltet() {
    let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let dir = tempfile::tempdir_in(target).unwrap();
    let home = dir.path().canonicalize().unwrap().join("home");
    let project = home.join("proj");
    fs::create_dir_all(&project).unwrap();
    fs::write(home.join("fremd.txt"), "GEHEIM").unwrap();
    let place = Sandbox {
        home: home.clone(),
        settings: dir.path().join("sandbox.json"),
        cache: dir.path().join("cache"),
    };
    let read = || {
        let out = PatientRunner::new(Default::default(), Duration::from_secs(60))
            .run_in(&project, "cat", &["../fremd.txt"])
            .unwrap();
        out.stdout
    };
    assert_eq!(read(), "GEHEIM", "ohne App kein Schutz");

    sandbox::configure(place.clone());
    if sandbox::detect() == Level::Limited {
        return;
    }
    assert_eq!(read(), "");
    let (tx, rx) = mpsc::channel();
    let script = "cat ../fremd.txt >&2; exit 3".to_string();
    SessionProcess::start("sh", &["-c".into(), script], &project, move |e| {
        let _ = tx.send(e);
    })
    .unwrap()
    .wait();
    let last = rx.iter().last().unwrap();
    assert!(
        matches!(&last, SessionEvent::Finished { success: false, summary, .. } if !summary.contains("GEHEIM")),
        "{last:?}"
    );

    let off = ProjectSandbox {
        enabled: false,
        net: Default::default(),
        folders: vec![],
    };
    place.store().save(&project, &off).unwrap();
    assert_eq!(read(), "GEHEIM");
    assert!(!sandbox::replaces_own_sandbox(&project));
}
