//! Die Einrichtung einer Arbeitskopie mit Schutz und Vertrauensprüfung, wie die
//! App sie einschaltet. Eigene Testdatei, weil beides für den ganzen Prozess gilt.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use devwerft_core::copies::{Copies, CopyError, CopySettings, SetupRun};
use devwerft_core::git::Repo;
use devwerft_core::sandbox::{self, Level, Sandbox};
use devwerft_core::trust::{self, Seen, Trust};

fn write(file: &Path, content: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

#[test]
fn einrichtung_laeuft_erst_nach_freigabe_und_abgeschottet() {
    let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let dir = tempfile::tempdir_in(target).unwrap();
    let base = dir.path().canonicalize().unwrap();
    let home = base.join("home");
    let root = home.join("app");
    write(&home.join("fremd.txt"), "GEHEIM");
    write(
        &root.join("scripts/setup.sh"),
        "cat ../../../../home/fremd.txt > gesehen.txt 2>/dev/null\n\
         cat \"$1\" >> gesehen.txt 2>/dev/null\n\
         echo gelaufen >> gesehen.txt\n",
    );
    let raw = git2::Repository::init(&root).unwrap();
    raw.set_head("refs/heads/main").unwrap();
    let repo = Repo::open(&root).unwrap();
    repo.set_identity("Test Person", "test@example.com")
        .unwrap();
    repo.stage(&["scripts/setup.sh"]).unwrap();
    repo.commit("feat: Einrichtung").unwrap();

    let file = base.join("config/arbeitskopien.json");
    let copies = Copies::new(&file, &home, base.join("data"));
    let settings = CopySettings {
        setup: format!("sh scripts/setup.sh '{}'", home.join("fremd.txt").display()),
        ..CopySettings::default()
    };
    copies.save(&repo, &settings).unwrap();
    sandbox::configure(Sandbox {
        home: home.clone(),
        settings: base.join("config/sandbox.json"),
        cache: base.join("cache"),
    });
    let trust = Trust::new(base.join("config/trust.json"), &home).with_copies(&file);
    trust::configure(trust.clone());

    let path = copies
        .create(&repo, "Suche", "claude", None)
        .unwrap()
        .copy
        .worktree
        .path;
    let cancel = AtomicBool::new(false);
    let run = SetupRun {
        limit: Duration::from_secs(60),
        cancel: &cancel,
    };
    let err = copies.set_up(&repo, "suche", &run).unwrap_err();
    assert!(matches!(err, CopyError::Untrusted(_)), "{err}");
    assert!(!path.join("gesehen.txt").exists());

    let seen: Vec<Seen> = trust
        .report(&path)
        .open
        .into_iter()
        .map(|open| Seen {
            path: open.part.path,
            hash: open.part.hash,
        })
        .collect();
    trust.approve(&path, &seen).unwrap();
    let report = copies.set_up(&repo, "suche", &run).unwrap();
    assert!(report.success, "{report:?}");
    let text = fs::read_to_string(path.join("gesehen.txt")).unwrap();
    assert!(text.contains("gelaufen"));
    if sandbox::detect() != Level::Limited {
        assert!(!text.contains("GEHEIM"), "{text}");
    }
}
