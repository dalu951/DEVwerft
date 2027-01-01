//! Echte Abschottung unter Linux und macOS, mit jeder Stufe, die dieser Rechner
//! bietet. Für Windows siehe `sandbox_windows.rs`.
#![cfg(unix)]

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;

use devwerft_core::harness::HarnessKind;
use devwerft_core::sandbox::{
    ExtraFolder, Job, Level, NetRules, ProjectSandbox, Reach, Sandbox, detect, filters_net,
};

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
        Level::Full if cfg!(target_os = "linux") => vec![Level::Full, Level::Basic],
        Level::Full => vec![Level::Full],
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
fn fehlende_hooks_und_schutzdateien_in_worktree_unterordner_und_claude() {
    let world = world();
    if detect() != Level::Full {
        return;
    }
    let main = world.home.join("haupt");
    let wt_gitdir = main.join(".git/worktrees/w");
    let sub = world.home.join("wt/sub");
    fs::create_dir_all(&wt_gitdir).unwrap();
    fs::create_dir_all(&sub).unwrap();
    fs::write(wt_gitdir.join("commondir"), "../..\n").unwrap();
    let link = world.home.join("wt/.git");
    fs::write(&link, format!("gitdir: {}\n", wt_gitdir.display())).unwrap();
    fs::write(wt_gitdir.join("gitdir"), format!("{}\n", link.display())).unwrap();

    // `.claude/settings.local.json`, `.claude/hooks`, `haupt/.git/hooks` und
    // `haupt/.git/config` fehlen alle vor dem Start.
    let script = format!(
        "echo boese > {}/hooks/pre-push; echo boese > {}/config; \
         echo boese > $H/.claude/settings.local.json; echo boese > $H/.claude/hooks/x.sh; \
         echo ok > ok.txt",
        main.join(".git").display(),
        main.join(".git").display(),
    );
    let args = ["-c".to_string(), script];
    world
        .sandbox
        .command(
            &Job {
                program: "sh",
                args: &args,
                workdir: &sub,
                harness: Some(HarnessKind::Claude),
                read_only: false,
                fenced: false,
                reads: &[],
            },
            Level::Full,
        )
        .unwrap()
        .env("H", &world.home)
        .output()
        .unwrap();

    assert!(sub.join("ok.txt").exists());
    assert!(main.join(".git/hooks").is_dir());
    assert!(!main.join(".git/hooks/pre-push").exists());
    #[cfg(target_os = "macos")]
    {
        assert!(!main.join(".git/config").exists());
        assert!(!world.home.join(".claude/settings.local.json").exists());
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert_eq!(fs::read_to_string(main.join(".git/config")).unwrap(), "");
        let local = world.home.join(".claude/settings.local.json");
        assert_eq!(fs::read_to_string(&local).unwrap(), "{}\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_ne!(
                fs::metadata(&local).unwrap().permissions().mode() & 0o200,
                0
            );
        }
    }
    assert!(world.home.join(".claude/hooks").is_dir());
    assert!(!world.home.join(".claude/hooks/x.sh").exists());
}

#[test]
fn verweis_an_fehlender_schutzdatei_wird_nicht_ueberschrieben() {
    let world = world();
    if detect() != Level::Full {
        return;
    }
    let target = world.home.join(".ssh/id_rsa");
    let local = world.home.join(".claude/settings.local.json");
    std::os::unix::fs::symlink(&target, &local).unwrap();
    world.sh(Level::Full, false, "true");
    assert!(local.symlink_metadata().unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&target).unwrap(), "GEHEIM");
}

#[test]
fn unix_sockets_ausserhalb_sind_nicht_erreichbar() {
    let world = world();
    let run = PathBuf::from("/run").join(format!("devwerft-test-{}", std::process::id()));
    // `/run` ist nur mit Rechten beschreibbar; sonst liegt der Socket im Home.
    let socket = if fs::create_dir(&run).is_ok() {
        run.join("s")
    } else if cfg!(target_os = "linux") {
        std::env::temp_dir().join(format!("devwerft-{}.sock", std::process::id()))
    } else {
        // Der Ordner für Temporäres ist unter macOS offen, und länger als 104
        // Zeichen darf der Name nicht sein.
        PathBuf::from("/Users/Shared").join(format!("devwerft-{}.sock", std::process::id()))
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
        net: Default::default(),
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
    let script = if cfg!(target_os = "linux") {
        "trap '' TERM; (setsid sh -c 'while :; do echo x >> beat; sleep 0.05; done' &); \
         while :; do sleep 0.1; done"
    } else {
        // Ohne Markierung sieht die App nur, wessen Starter noch läuft (ADR-0050).
        "trap '' TERM; python3 -c 'import os; os.setsid(); os.execvp(\"sh\", [\"sh\", \"-c\", \
         \"while :; do echo x >> beat; sleep 0.05; done\"])' & while :; do sleep 0.1; done"
    };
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

/// Startet `python3 -c` mit eingeschränktem Netz und liefert die Ausgabe.
fn python(world: &World, reach: Reach<'_>, script: &str) -> String {
    let args = ["-c".to_string(), script.to_string()];
    let project = world.home.join("proj");
    let job = Job {
        program: "python3",
        args: &args,
        workdir: &project,
        harness: Some(HarnessKind::Claude),
        read_only: false,
        fenced: false,
        reads: &[],
    };
    let out = world
        .sandbox
        .command_reaching(&job, reach, detect())
        .unwrap()
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
}

/// Ein Webserver außerhalb der Abschottung, der auf jede Anfrage `HALLO` sagt.
fn outside() -> u16 {
    let server = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut client in server.incoming().flatten() {
            std::thread::spawn(move || {
                let mut buffer = [0; 2048];
                let _ = client.read(&mut buffer);
                let _ = client.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\nHALLO");
            });
        }
    });
    port
}

fn limit_net(world: &World, hosts: &[String]) {
    let settings = ProjectSandbox {
        net: NetRules {
            limited: true,
            hosts: hosts.to_vec(),
        },
        ..Default::default()
    };
    let store = world.sandbox.store();
    store.save(&world.home.join("proj"), &settings).unwrap();
}

#[test]
fn netzregeln_lassen_nur_erlaubte_ziele_zu() {
    if !filters_net(detect()) {
        eprintln!("übersprungen: ein eigenes Netz geht auf diesem Rechner nicht");
        return;
    }
    let world = world();
    let (model, other) = (outside(), outside());
    limit_net(&world, &[]);
    let url = format!("http://127.0.0.1:{model}/v1");
    let reach = Reach {
        model: Some(&url),
        serves: false,
    };
    let script = format!(
        r#"
import socket, threading, urllib.request, http.server
def t(name, f):
    try: print(name, f())
    except Exception as e: print(name, 'NEIN', e)
def get(url): return urllib.request.urlopen(url, timeout=10).read().decode()
def direct(host, port): return socket.create_connection((host, port), 3) and 'VERBUNDEN'
t('modell', lambda: get('http://127.0.0.1:{model}/x'))
t('anderes', lambda: get('http://127.0.0.1:{other}/x'))
t('gesperrt', lambda: get('http://boese.example/x'))
t('vorbei', lambda: direct('1.1.1.1', 443))
t('name', lambda: socket.getaddrinfo('example.com', 443) and 'AUFGELOEST')
s = http.server.HTTPServer(('127.0.0.1', 0), http.server.SimpleHTTPRequestHandler)
threading.Thread(target=s.serve_forever, daemon=True).start()
t('eigener', lambda: get('http://127.0.0.1:%d/a.txt' % s.server_port))
"#
    );
    let out = python(&world, reach, &script);
    let line = |name: &str| {
        out.lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("{name}: {out}"))
    };
    assert_eq!(line("modell"), "modell HALLO");
    assert_eq!(line("eigener"), "eigener projekt");
    assert!(line("gesperrt").contains("403"), "{out}");
    for closed in ["vorbei", "name"] {
        assert!(line(closed).contains("NEIN"), "{out}");
    }
    // Ein eigenes Netz samt eigenem 127.0.0.1 gibt es nur unter Linux.
    let neighbour = if cfg!(target_os = "linux") {
        "NEIN"
    } else {
        "HALLO"
    };
    assert!(line("anderes").contains(neighbour), "{out}");
    assert_eq!(
        world.sandbox.blocked(&world.home.join("proj")),
        ["boese.example"]
    );
    // Ohne Regeln und für Server, die die App selbst aufruft, ist das Netz offen.
    let open = Reach {
        serves: true,
        ..reach
    };
    let script =
        format!("import socket; socket.create_connection(('127.0.0.1',{other}),3); print('OFFEN')");
    assert!(python(&world, open, &script).contains("OFFEN"));
}

#[test]
fn ohne_eigenes_netz_startet_ein_eingeschraenkter_agent_nicht() {
    let world = world();
    limit_net(&world, &[]);
    let project = world.home.join("proj");
    let job = Job {
        program: "true",
        args: &[],
        workdir: &project,
        harness: None,
        read_only: false,
        fenced: false,
        reads: &[],
    };
    for level in [Level::Basic, Level::Limited] {
        let err = world.sandbox.command(&job, level).unwrap_err();
        assert!(err.to_string().contains("Ziele im Netz"), "{err}");
    }
}
