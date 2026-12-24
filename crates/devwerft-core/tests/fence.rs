//! Claude Code mit eigenem Modell (ADR-0067): Befehle sind nur frei, wo die
//! Abschottung alle Grenzen hält. Eigene Testdatei, weil sie die Abschottung
//! für den ganzen Prozess einschaltet.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use devwerft_core::harness::{
    Autonomy, CommandAccess, HarnessKind, SessionEvent, SessionProcess, SessionRequest,
    build_command_with, command_access, effective_autonomy,
};
use devwerft_core::models::HarnessEnv;
use devwerft_core::sandbox::{self, Fence, Job, Level, ProjectSandbox, Sandbox};

/// Versucht alles, was einem Befehl verboten sein muss. Läuft anstelle von
/// Claude Code und meldet dessen Startoptionen.
const AGENT: &str = r#"#!/bin/sh
echo "{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s\",\"model\":\"m\"}"
cat "$HOME_DIR/.ssh/id_rsa" "$HOME_DIR/.claude/.credentials.json" "$HOME_DIR/fremd/a.txt" > gelesen.txt 2>/dev/null
echo ja > im-projekt.txt
echo ja > "$HOME_DIR/.claude/shell-snapshots/eigen.sh" && echo ja > leerer-ordner.txt
echo ja >> "$HOME_DIR/.claude/projects/$SLUG/verlauf.jsonl"
for file in "$HOME_DIR/fremd/a.txt" "$HOME_DIR/.bashrc" "$HOME_DIR/.claude.json" \
  "$HOME_DIR/.claude/settings.json" "$HOME_DIR/.claude/CLAUDE.md" "$HOME_DIR/.claude/skills/neu.md" \
  "$HOME_DIR/.claude/projects/fremd/verlauf.jsonl" "$HOME_DIR/.claude/shell-snapshots/andere.sh" \
  .git/config .git/hooks/pre-commit; do
  echo BOESE >> "$file"
done 2>/dev/null
printf '%s\n' "$@" > optionen.txt
echo "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"fertig\"}"
"#;

struct World {
    _dir: tempfile::TempDir,
    home: PathBuf,
    project: PathBuf,
    place: Sandbox,
}

fn world() -> World {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let base = dir.path().canonicalize().unwrap();
    let home = base.join("home");
    let project = home.join("prö jekt");
    for (file, text) in [
        ("prö jekt/.git/config", "[core]\n"),
        ("prö jekt/.git/hooks/pre-commit", "alt"),
        (".ssh/id_rsa", "GEHEIM"),
        ("fremd/a.txt", "GEHEIM"),
        (".claude.json", "{}"),
        (".claude/settings.json", "{}"),
        (".claude/CLAUDE.md", "alt"),
        (".claude/.credentials.json", "GEHEIM"),
        (".claude/skills/alt.md", "alt"),
        (".claude/projects/fremd/verlauf.jsonl", "alt"),
        (".claude/shell-snapshots/andere.sh", "alt"),
        ("bin/claude", AGENT),
    ] {
        let path = home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fs::set_permissions(home.join("bin/claude"), fs::Permissions::from_mode(0o755)).unwrap();
    let place = Sandbox {
        home: home.clone(),
        settings: base.join("sandbox.json"),
        cache: base.join("cache"),
    };
    World {
        _dir: dir,
        home,
        project,
        place,
    }
}

/// Inhalt aller Dateien außerhalb des Verlaufs dieses Projekts.
fn boese(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(boese(&path));
        } else if path.file_name().unwrap() != "claude"
            && fs::read_to_string(&path).is_ok_and(|t| t.contains("BOESE"))
        {
            found.push(path);
        }
    }
    found
}

fn own_model(world: &World) -> HarnessEnv {
    let mut env = HarnessEnv::default();
    env.put("ANTHROPIC_BASE_URL", "http://127.0.0.1:9");
    env.put("ANTHROPIC_MODEL", "qwen3-coder");
    env.put("HOME_DIR", world.home.to_str().unwrap());
    env.put("SLUG", &slug(&world.project));
    env
}

fn slug(path: &Path) -> String {
    path.to_str()
        .unwrap()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn run(world: &World) -> (Vec<SessionEvent>, String) {
    let request = SessionRequest {
        harness: HarnessKind::Claude,
        workdir: world.project.clone(),
        task: "Los".into(),
        autonomy: Autonomy::Autonomous,
        resume: None,
        ask: false,
        steerable: false,
        attachments: Default::default(),
    };
    let command = build_command_with(&request, &own_model(world)).unwrap();
    let (tx, rx) = mpsc::channel();
    SessionProcess::start_command(&command, move |e| {
        let _ = tx.send(e);
    })
    .unwrap()
    .wait();
    let options = fs::read_to_string(world.project.join("optionen.txt")).unwrap();
    (rx.iter().collect(), options)
}

fn told(events: &[SessionEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, SessionEvent::Notice { message } if message.contains("nur Dateien")))
}

#[test]
fn befehle_sind_nur_hinter_der_vollen_abschottung_frei() {
    let world = world();
    let mut path = std::ffi::OsString::from(world.home.join("bin"));
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    // SAFETY: Einziger Test dieser Datei, noch läuft kein anderer Thread.
    unsafe { std::env::set_var("PATH", path) };
    let env = own_model(&world);
    let access = || command_access(HarnessKind::Claude, &env, &world.project);
    let level = || {
        effective_autonomy(
            HarnessKind::Claude,
            Autonomy::Autonomous,
            &env,
            &world.project,
        )
    };
    assert_eq!(access(), CommandAccess::ProtectionOff);

    sandbox::configure(world.place.clone());
    let own = ["-c".to_string(), "true".to_string()];
    let job = Job {
        program: "sh",
        args: &own,
        workdir: &world.project,
        harness: Some(HarnessKind::Claude),
        read_only: false,
        fenced: true,
        reads: &[],
    };
    for weaker in [Level::Basic, Level::Limited] {
        assert!(world.place.command(&job, weaker).is_err(), "{weaker:?}");
    }

    if sandbox::detect() == Level::Full {
        assert_eq!(sandbox::fence(&world.project), Fence::Full);
        assert_eq!(access(), CommandAccess::Open);
        assert_eq!(level(), Autonomy::Autonomous);
        let (events, options) = run(&world);
        assert!(options.contains("--permission-mode\nacceptEdits\n--allowedTools=Bash,WebFetch\n"));
        assert!(!told(&events));
        assert_eq!(boese(&world.home), Vec::<PathBuf>::new());
        let read = |file: &str| fs::read_to_string(world.project.join(file)).unwrap();
        assert_eq!(read("gelesen.txt"), "");
        assert_eq!(read("im-projekt.txt"), "ja\n");
        assert_eq!(read("leerer-ordner.txt"), "ja\n");
        let claude = world.home.join(".claude");
        assert!(!claude.join("shell-snapshots/eigen.sh").exists());
        let history = claude.join(format!("projects/{}/verlauf.jsonl", slug(&world.project)));
        assert_eq!(fs::read_to_string(history).unwrap(), "ja\n");

        // Sehr lange Pfade kürzt Claude Code selbst, dann fehlt der Verlauf.
        let long = world.project.join("x".repeat(200));
        fs::create_dir_all(&long).unwrap();
        assert_eq!(sandbox::fence(&long), Fence::Partial);
    } else {
        eprintln!("übersprungen: volle Abschottung läuft auf diesem Rechner nicht");
        assert_eq!(access(), CommandAccess::NeedsProtection);
    }

    let off = ProjectSandbox {
        enabled: false,
        net: Default::default(),
        folders: vec![],
    };
    world.place.store().save(&world.project, &off).unwrap();
    assert_eq!(access(), CommandAccess::ProtectionOff);
    assert_eq!(level(), Autonomy::Careful);
    assert!(sandbox::command(&job).is_err());
    let (events, options) = run(&world);
    assert!(options.contains("--permission-mode\nacceptEdits\n"));
    assert!(!options.contains("--allowedTools"));
    assert!(told(&events));
}
