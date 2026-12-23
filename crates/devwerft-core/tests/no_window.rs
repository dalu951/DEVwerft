//! Kein Programm, das DEVwerft unter Windows startet, öffnet ein
//! Konsolenfenster (ADR-0061). Die App hat selbst keine Konsole, deshalb gibt
//! Windows sonst jedem Agenten und jedem `git` ein eigenes schwarzes Fenster.
//!
//! Diese Datei spielt alle Rollen: Sie startet sich ohne Konsole neu, wie die
//! App, und liegt als `claude`, `git` und `npm` im Suchpfad. Dort notiert sie,
//! ob sie ein Fenster bekam, und startet sich noch einmal, wie ein Agent seine
//! Befehle.

use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    #[cfg(windows)]
    if windows::plays_a_role() {
        return;
    }
    #[cfg(windows)]
    windows::no_start_opens_a_window();
    programs_start_only_through_the_helper();
    println!("no_window: ok");
}

/// Ein vergessener Start fiele sonst erst Nutzern auf.
fn programs_start_only_through_the_helper() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["crates/devwerft-core/src", "src-tauri/src"] {
        sources(&root.join(dir), &mut files);
    }
    assert!(files.len() > 50);
    let mut direct = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        // Tests im Quelltext laufen nicht beim Nutzer.
        let code = text.split("\nmod tests {").next().unwrap();
        let name = file.strip_prefix(&root).unwrap().display().to_string();
        let name = name.replace('\\', "/");
        for line in code.lines().filter(|l| l.contains("Command::new(")) {
            // Gibt es nur unter Linux und macOS.
            let unix = ["\"bwrap\"", "\"ps\"", "sandbox-exec", "&program)"];
            if name != "crates/devwerft-core/src/process.rs"
                && !unix.iter().any(|only| line.contains(only))
            {
                direct.push(format!("{name}: {}", line.trim()));
            }
        }
    }
    assert!(
        direct.is_empty(),
        "Programme bitte mit devwerft_core::process::command starten:\n{}",
        direct.join("\n")
    );
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::fs;
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use devwerft_core::care::{DirRunner, GitPush, SystemDirRunner, SystemGit};
    use devwerft_core::ecc::{CommandRunner, SystemRunner};
    use devwerft_core::git::{Repo, clone_repo};
    use devwerft_core::harness::{
        Autonomy, HarnessKind, SessionProcess, SessionRequest, build_command,
    };
    use devwerft_core::journey::PatientRunner;
    use windows_sys::Win32::System::Console::GetConsoleWindow;

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    /// Ordner mit den Programmen und dem Protokoll.
    const STAGE: &str = "NO_WINDOW_STAGE";
    /// Gesetzt bei allem, was ein Programm selbst startet.
    const NESTED: &str = "NO_WINDOW_NESTED";

    /// Spielt die Rolle, unter deren Namen diese Datei gestartet wurde.
    pub fn plays_a_role() -> bool {
        let Some(stage) = std::env::var_os(STAGE) else {
            return false;
        };
        let stage = Path::new(&stage);
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_stem().unwrap().to_str().unwrap();
        if name.starts_with("no_window") {
            app(stage);
        } else {
            program(stage, name);
        }
        true
    }

    fn program(stage: &Path, name: &str) {
        let nested = std::env::var_os(NESTED).is_some();
        // SAFETY: Fragt nur ab.
        let window = !unsafe { GetConsoleWindow() }.is_null();
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(stage.join("log"))
            .unwrap();
        let what = std::env::args().nth(1).unwrap_or_default();
        let role = if nested { "Kind von " } else { "" };
        log.write_all(format!("{window} {role}{name} {what}\n").as_bytes())
            .unwrap();
        println!("{name} version 2.50.0");
        if !nested {
            let done = Command::new(std::env::current_exe().unwrap())
                .env(NESTED, "1")
                .output();
            assert!(done.unwrap().status.success());
        }
    }

    /// Jeder Weg, auf dem die App Programme startet.
    fn app(stage: &Path) {
        // SAFETY: Fragt nur ab.
        assert!(unsafe { GetConsoleWindow() }.is_null());
        let dir = stage.join("projekt");
        Repo::init(&dir).unwrap();
        SystemRunner.run("claude", &["--version"]).unwrap();
        SystemDirRunner.run_in(&dir, "npm", &["outdated"]).unwrap();
        PatientRunner::new(Arc::new(AtomicBool::new(false)), Duration::from_secs(60))
            .run_in(&dir, "npm", &["run", "test"])
            .unwrap();
        clone_repo("https://example.invalid/a.git", &stage.join("klon"), None).unwrap();
        SystemGit
            .push(&dir, "origin", &["main".into()], None)
            .unwrap();
        let command = build_command(&SessionRequest {
            harness: HarnessKind::Claude,
            workdir: dir,
            task: "Los".into(),
            autonomy: Autonomy::Careful,
            resume: None,
            ask: false,
            steerable: false,
            attachments: Default::default(),
        })
        .unwrap();
        SessionProcess::start_command(&command, |_| {})
            .unwrap()
            .wait();
    }

    pub fn no_start_opens_a_window() {
        let dir = tempfile::tempdir().unwrap();
        let stage = dir.path();
        let exe = std::env::current_exe().unwrap();
        for name in ["claude", "git", "npm"] {
            fs::copy(&exe, stage.join(format!("{name}.exe"))).unwrap();
        }
        let path = std::env::var_os("PATH").unwrap();
        let dirs = std::iter::once(stage.to_path_buf()).chain(std::env::split_paths(&path));
        let errors = fs::File::create(stage.join("fehler")).unwrap();
        let status = Command::new(&exe)
            .env(STAGE, stage)
            .env("PATH", std::env::join_paths(dirs).unwrap())
            .creation_flags(DETACHED_PROCESS)
            .stderr(errors)
            .status()
            .unwrap();
        let errors = fs::read_to_string(stage.join("fehler")).unwrap();
        let log = fs::read_to_string(stage.join("log")).unwrap_or_default();
        println!("{log}");
        assert!(status.success(), "{errors}");
        // Sechs Wege, jedes Programm mit einem Kind.
        assert!(log.lines().count() >= 12, "{log}");
        let windows: Vec<_> = log.lines().filter(|l| l.starts_with("true")).collect();
        assert!(windows.is_empty(), "mit Fenster:\n{}", windows.join("\n"));
    }
}
