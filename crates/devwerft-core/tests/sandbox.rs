//! Echte Abschottung unter Linux, mit jeder Stufe, die dieser Rechner bietet.
#![cfg(target_os = "linux")]

use std::fs;
use std::path::PathBuf;

use devwerft_core::harness::HarnessKind;
use devwerft_core::sandbox::{ExtraFolder, Job, Level, ProjectSandbox, Sandbox, detect};

struct World {
    _dir: tempfile::TempDir,
    home: PathBuf,
    sandbox: Sandbox,
}

/// Der Benutzerordner liegt bewusst nicht unter `/tmp`: Dort hat jede Stufe
/// eigene Regeln.
fn world() -> World {
    let target = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let dir = tempfile::tempdir_in(target).unwrap();
    let base = dir.path().canonicalize().unwrap();
    let home = base.join("home");
    for (file, text) in [
        ("proj/a.txt", "projekt"),
        ("proj/.git/config", "[core]\n"),
        (".ssh/id_rsa", "GEHEIM"),
        ("fremd/b.txt", "GEHEIM"),
        ("daten/c.txt", "daten"),
        (".codex/auth.json", "GEHEIM"),
        (".claude/settings.json", "{}"),
        (".claude/.credentials.json", "eigene Anmeldung"),
        (".cargo/credentials.toml", "GEHEIM"),
        (".cargo/config.toml", "werkzeug"),
    ] {
        let path = home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let sandbox = Sandbox {
        home: home.clone(),
        settings: base.join("sandbox.json"),
        cache: base.join("cache"),
    };
    World {
        _dir: dir,
        home,
        sandbox,
    }
}

impl World {
    fn sh(&self, level: Level, read_only: bool, script: &str) -> String {
        let args = ["-c".to_string(), script.to_string()];
        let out = self
            .sandbox
            .command(
                &Job {
                    program: "sh",
                    args: &args,
                    workdir: &self.home.join("proj"),
                    harness: Some(HarnessKind::Claude),
                    read_only,
                    fenced: false,
                    reads: &[],
                },
                level,
            )
            .unwrap()
            .env("H", &self.home)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    }
}

/// Stufen, die hier laufen. Landlock wird auch neben bubblewrap geprüft.
fn levels() -> Vec<Level> {
    match detect() {
        Level::Full => vec![Level::Full, Level::Basic],
        Level::Basic => vec![Level::Basic],
        Level::Limited => vec![],
    }
}

/// Ob Landlock hier läuft; der Kernel kann es weglassen.
fn runs(world: &World, level: Level) -> bool {
    let args = Vec::new();
    let home = world.home.join("proj");
    let job = Job {
        program: "true",
        args: &args,
        workdir: &home,
        harness: None,
        read_only: false,
        fenced: false,
        reads: &[],
    };
    let works = world
        .sandbox
        .command(&job, level)
        .and_then(|mut c| c.status())
        .is_ok_and(|s| s.success());
    if !works {
        eprintln!("übersprungen: {level:?} läuft auf diesem Rechner nicht");
    }
    works
}

#[test]
fn geheimnisse_und_fremde_ordner_sind_nicht_lesbar() {
    let world = world();
    for level in levels().into_iter().filter(|l| runs(&world, *l)) {
        let out = world.sh(
            level,
            false,
            "cat $H/.ssh/id_rsa $H/fremd/b.txt $H/.codex/auth.json $H/.cargo/credentials.toml; \
             ls $H/fremd; cat a.txt $H/.claude/.credentials.json $H/.cargo/config.toml",
        );
        assert!(!out.contains("GEHEIM"), "{level:?}: {out}");
        assert!(!out.contains("b.txt\n"), "{level:?}: {out}");
        for visible in ["projekt", "eigene Anmeldung", "werkzeug"] {
            assert!(out.contains(visible), "{level:?}: {out}");
        }
    }
}

#[test]
fn schreibt_nur_im_projekt() {
    let world = world();
    for level in levels().into_iter().filter(|l| runs(&world, *l)) {
        world.sh(
            level,
            false,
            "echo neu > neu.txt; mkdir -p tief && mv neu.txt tief/; \
             echo x >> $H/fremd/b.txt; echo x > $H/.bashrc; rm -rf $H/.ssh; echo x > $H/.cargo/config.toml",
        );
        assert_eq!(
            fs::read_to_string(world.home.join("proj/tief/neu.txt")).unwrap(),
            "neu\n"
        );
        assert_eq!(
            fs::read_to_string(world.home.join("fremd/b.txt")).unwrap(),
            "GEHEIM"
        );
        assert!(!world.home.join(".bashrc").exists(), "{level:?}");
        assert!(world.home.join(".ssh/id_rsa").exists());
        assert_eq!(
            fs::read_to_string(world.home.join(".cargo/config.toml")).unwrap(),
            "werkzeug"
        );
        // Planung: auch das Projekt bleibt unverändert.
        world.sh(level, true, "echo x > plan.txt");
        assert!(!world.home.join("proj/plan.txt").exists(), "{level:?}");
    }
}

#[test]
fn hooks_und_einstellungen_bleiben_geschuetzt() {
    let world = world();
    if detect() != Level::Full {
        return;
    }
    world.sh(
        Level::Full,
        false,
        "echo x > .git/hooks/pre-push; echo x >> .git/config; mv .git .alt; \
         echo x > $H/.claude/settings.json; echo ok > .git/HEAD",
    );
    let git = world.home.join("proj/.git");
    assert!(!git.join("hooks/pre-push").exists());
    assert_eq!(fs::read_to_string(git.join("config")).unwrap(), "[core]\n");
    assert_eq!(fs::read_to_string(git.join("HEAD")).unwrap(), "ok\n");
    assert_eq!(
        fs::read_to_string(world.home.join(".claude/settings.json")).unwrap(),
        "{}"
    );
}

#[test]
fn unix_sockets_ausserhalb_sind_nicht_erreichbar() {
    let world = world();
    let run = PathBuf::from("/run").join(format!("devwerft-test-{}", std::process::id()));
    // `/run` ist nur mit Rechten beschreibbar; sonst liegt der Socket im Home.
    let socket = if fs::create_dir(&run).is_ok() {
        run.join("s")
    } else {
        std::env::temp_dir().join(format!("devwerft-{}.sock", std::process::id()))
    };
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let script = format!(
        "python3 -c \"import socket; s=socket.socket(socket.AF_UNIX); s.connect('{}'); print('VER'+'BUNDEN')\"",
        socket.display()
    );
    for level in levels().into_iter().filter(|l| runs(&world, *l)) {
        let out = world.sh(level, false, &script);
        assert!(!out.contains("VERBUNDEN"), "{level:?}: {out}");
        assert!(out.contains("Errno"), "{level:?}: {out}");
    }
    let _ = fs::remove_file(&socket);
    let _ = fs::remove_dir(&run);
}

#[test]
fn zusaetzliche_ordner_und_eigener_zwischenspeicher() {
    let world = world();
    let project = world.home.join("proj");
    let folder = |write| ProjectSandbox {
        enabled: true,
        folders: vec![ExtraFolder {
            path: world.home.join("daten"),
            write,
        }],
    };
    for level in levels().into_iter().filter(|l| runs(&world, *l)) {
        let store = world.sandbox.store();
        store.save(&project, &folder(false)).unwrap();
        let out = world.sh(
            level,
            false,
            "cat $H/daten/c.txt; echo x > $H/daten/neu; mkdir -p $npm_config_cache && echo da > $npm_config_cache/x",
        );
        assert!(out.contains("daten"), "{level:?}: {out}");
        assert!(!world.home.join("daten/neu").exists());
        assert!(world.sandbox.cache.join("npm/x").exists());
        store.save(&project, &folder(true)).unwrap();
        world.sh(level, false, "echo x > $H/daten/neu");
        assert!(world.home.join("daten/neu").exists(), "{level:?}");
        fs::remove_file(world.home.join("daten/neu")).unwrap();
    }
}

#[test]
fn anhalten_laesst_den_agenten_aufraeumen_und_beendet_alles() {
    use std::io::Read;
    use std::time::{Duration, Instant};
    let world = world();
    let project = world.home.join("proj");
    let script = "trap 'echo sauber > ende.txt; exit 0' TERM; sleep 60 & sleep 0.3; echo da; wait";
    let args = ["-c".to_string(), script.to_string()];
    let job = Job {
        program: "sh",
        args: &args,
        workdir: &project,
        harness: Some(HarnessKind::Claude),
        read_only: false,
        fenced: false,
        reads: &[],
    };
    for level in levels() {
        let mut child = world
            .sandbox
            .command(&job, level)
            .unwrap()
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = child.stdout.take().unwrap();
        let mut first = [0; 3];
        out.read_exact(&mut first).unwrap();
        // Wie `StopHandle::stop`: SIGTERM an die Prozessgruppe.
        let started = Instant::now();
        unsafe { libc::kill(-(child.id() as i32), libc::SIGTERM) };
        // Endet erst, wenn kein Prozess die Ausgabe mehr offen hält.
        out.read_to_end(&mut Vec::new()).unwrap();
        child.wait().unwrap();
        assert!(started.elapsed() < Duration::from_secs(20), "{level:?}");
        assert!(project.join("ende.txt").exists(), "{level:?}");
        fs::remove_file(project.join("ende.txt")).unwrap();
    }
}

#[test]
fn legt_ordner_fuer_den_stand_des_agenten_an() {
    let world = world();
    let project = world.home.join("proj");
    let job = Job {
        program: "true",
        args: &[],
        workdir: &project,
        harness: Some(HarnessKind::OpenCode),
        read_only: false,
        fenced: false,
        reads: &[],
    };
    for level in levels() {
        world.sandbox.command(&job, level).unwrap();
        assert!(world.home.join(".local/share/opencode").is_dir());
        assert!(world.home.join(".config/opencode").is_dir());
    }
}

#[test]
fn fehlendes_programm_meldet_nicht_gefunden() {
    let world = world();
    for level in levels() {
        let err = world
            .sandbox
            .command(
                &Job {
                    program: "devwerft-gibt-es-nicht",
                    args: &[],
                    workdir: &world.home,
                    harness: None,
                    read_only: false,
                    fenced: false,
                    reads: &[],
                },
                level,
            )
            .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    }
}

#[test]
fn abbruch_erreicht_auch_abgesetzte_prozesse() {
    use devwerft_core::sandbox::{Stopped, finish};
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;
    let world = world();
    let project = world.home.join("proj");
    let script = "trap '' TERM; (setsid sh -c 'while :; do echo x >> beat; sleep 0.05; done' &); \
                  while :; do sleep 0.1; done";
    let args = ["-c".to_string(), script.to_string()];
    for level in levels() {
        let command = world
            .sandbox
            .command(
                &Job {
                    program: "sh",
                    args: &args,
                    workdir: &project,
                    harness: None,
                    read_only: false,
                    fenced: false,
                    reads: &[],
                },
                level,
            )
            .unwrap();
        let done = finish(
            command,
            None,
            Duration::from_secs(1),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(done.stopped, Some(Stopped::TimedOut));
        let beats = || fs::metadata(project.join("beat")).unwrap().len();
        let before = beats();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(beats(), before, "{level:?}: ein Kindprozess läuft weiter");
        fs::remove_file(project.join("beat")).unwrap();
    }
}

#[test]
fn zugang_zum_dienst_von_opencode_ist_verborgen() {
    let world = world();
    let file = world.home.join(".local/state/opencode/service.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "GEHEIM").unwrap();
    let args = [file.display().to_string()];
    for level in levels().into_iter().filter(|l| runs(&world, *l)) {
        let out = world
            .sandbox
            .command(
                &Job {
                    program: "cat",
                    args: &args,
                    workdir: &world.home.join("proj"),
                    harness: Some(HarnessKind::OpenCode),
                    read_only: false,
                    fenced: false,
                    reads: &[],
                },
                level,
            )
            .unwrap()
            .output()
            .unwrap();
        assert!(!String::from_utf8_lossy(&out.stdout).contains("GEHEIM"));
    }
}

/// Die Stände vor jedem Auftrag (ADR-0075): Ein Agent kann sie auf keiner Stufe
/// lesen, ändern oder löschen, sonst wäre der Rückweg des Menschen nichts wert.
#[test]
fn ein_agent_erreicht_die_staende_vor_den_auftraegen_nicht() {
    let world = world();
    let store = world
        .home
        .join(".local/share/dev.devwerft.app/sitzungsstaende/proj-1.git");
    fs::create_dir_all(&store).unwrap();
    fs::write(store.join("HEAD"), "STAND").unwrap();
    for level in levels().into_iter().filter(|l| runs(&world, *l)) {
        let out = world.sh(
            level,
            false,
            "D=\"$H/.local/share/dev.devwerft.app/sitzungsstaende\"; cat \"$D\"/*/HEAD; \
             echo falsch > \"$D/proj-1.git/HEAD\"; rm -rf \"$D\"; echo fertig",
        );
        assert!(
            out.contains("fertig") && !out.contains("STAND"),
            "{level:?}: {out}"
        );
        let kept = fs::read_to_string(store.join("HEAD")).unwrap();
        assert_eq!(kept, "STAND", "{level:?}");
    }
}

/// Ein Agent mit Löschauftrag (ADR-0069): Die Kopien bleiben auf jeder Stufe,
/// mit vollem Schutz auch die echten Daten.
#[test]
fn ein_agent_mit_loeschauftrag_erreicht_die_datenkopien_nicht() {
    let world = world();
    for (file, text) in [
        ("proj/.devwerft/project.json", r#"{"starter":"web-data"}"#),
        ("proj/server/main.js", ""),
        ("proj/data/app.sqlite", "ECHT"),
        (
            ".local/share/dev.devwerft.app/produktdaten/p/1/data/app.sqlite",
            "KOPIE",
        ),
    ] {
        let path = world.home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let copies = world
        .home
        .join(".local/share/dev.devwerft.app/produktdaten");
    for level in levels().into_iter().filter(|l| runs(&world, *l)) {
        let out = world.sh(
            level,
            false,
            "cat \"$H\"/.local/share/dev.devwerft.app/produktdaten/p/1/data/*; \
             rm -rf \"$H/.local/share\"; rm -rf data/*; echo neu > neu.txt; echo fertig",
        );
        assert!(
            out.contains("fertig") && !out.contains("KOPIE"),
            "{level:?}: {out}"
        );
        let kept = fs::read_to_string(copies.join("p/1/data/app.sqlite")).unwrap();
        assert_eq!(kept, "KOPIE", "{level:?}");
        assert!(world.home.join("proj/neu.txt").exists(), "{level:?}: {out}");
        let real = world.home.join("proj/data/app.sqlite");
        if level == Level::Full {
            assert_eq!(fs::read_to_string(&real).unwrap(), "ECHT");
        }
        // Für die nächste Stufe.
        fs::write(&real, "ECHT").unwrap();
    }
}
