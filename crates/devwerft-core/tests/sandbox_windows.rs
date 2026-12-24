//! Echte Abschottung unter Windows (ADR-0090). Legt dafür Konten an und braucht
//! Administratorrechte, deshalb nur mit `DEVWERFT_SCHUTZ_TEST=1` (so in der CI).
//!
//! Eigenes `main`, weil diese Datei auch die Rollen spielt, die sonst die App
//! beim Start eines abgeschotteten Programms übernimmt.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    devwerft_core::sandbox::play_role();
    if std::env::var_os("DEVWERFT_SCHUTZ_TEST").is_none() {
        println!("sandbox_windows: übersprungen, DEVWERFT_SCHUTZ_TEST fehlt");
        return;
    }
    windows::all();
    println!("sandbox_windows: ok");
}

#[cfg(windows)]
mod windows {
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    use devwerft_core::harness::HarnessKind;
    use devwerft_core::sandbox::{
        self, Finished, Job, Level, NetRules, ProjectSandbox, Reach, Sandbox, Stopped,
    };

    struct World {
        dir: tempfile::TempDir,
        home: PathBuf,
        sandbox: Sandbox,
    }

    impl World {
        /// Im echten Benutzerordner: Nur dort gelten die Rechte, um die es geht.
        fn new() -> Self {
            let home = dunce::canonicalize(std::env::var_os("USERPROFILE").unwrap()).unwrap();
            let dir = tempfile::Builder::new()
                .prefix("devwerft schutz ")
                .tempdir_in(&home)
                .unwrap();
            let base = dir.path();
            for (file, text) in [
                ("proj/a.txt", "projekt"),
                ("proj/tief/b.txt", "tief"),
                ("fremd/b.txt", "GEHEIM"),
                ("zweites/c.txt", "GEHEIM"),
            ] {
                let path = base.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            for place in ["proj", "zweites"] {
                let git = Command::new("git")
                    .args(["init", "-q"])
                    .current_dir(base.join(place))
                    .status();
                assert!(git.unwrap().success());
            }
            fs::write(base.join("proj/.git/hooks/pre-push"), "alt").unwrap();
            // Ein Verweis im Projekt darf den Ordner dahinter nicht mit öffnen.
            let link = Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([base.join("proj").join("verweis"), base.join("fremd")])
                .status();
            assert!(link.unwrap().success());
            let sandbox = Sandbox {
                home: home.clone(),
                settings: base.join("sandbox.json"),
                cache: base.join("cache"),
            };
            Self { dir, home, sandbox }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn run(&self, place: &str, read_only: bool, program: &str, args: &[&str]) -> Finished {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            let started = Instant::now();
            let job = Job {
                program,
                args: &args,
                workdir: &self.path(place),
                harness: Some(HarnessKind::Claude),
                read_only,
                fenced: false,
                reads: &[],
            };
            let command = self.sandbox.command(&job, Level::Full).unwrap();
            let prepared = started.elapsed();
            let done = sandbox::finish(
                command,
                None,
                Duration::from_secs(60),
                &AtomicBool::new(false),
            )
            .unwrap();
            println!(
                "--- {program} {args:?} in {place}: Erfolg {}, Rechte {prepared:?}, gesamt {:?}\n{}{}",
                done.success,
                started.elapsed(),
                done.stdout,
                done.stderr
            );
            done
        }

        fn node(&self, place: &str, read_only: bool, script: &str) -> String {
            let done = self.run(place, read_only, "node", &["-e", script]);
            done.stdout + &done.stderr
        }
    }

    pub fn all() {
        let world = World::new();
        sandbox::setup(&world.path("einrichtung")).unwrap();
        assert_eq!(sandbox::recheck(), Level::Full);
        starts_and_passes_through(&world);
        reads_only_what_is_allowed(&world);
        writes_only_in_the_project(&world);
        tools_work(&world);
        encrypted_downloads_work(&world);
        packages_and_app_data(&world);
        agents_do_not_reach_each_other(&world);
        stopping_ends_everything(&world);
        net_rules_hold(&world);
    }

    fn starts_and_passes_through(world: &World) {
        let text = "Zeile eins\nGröße \"x\" 日本 & echo %PATH%";
        let done = world.run(
            "proj",
            false,
            "node",
            &["-e", "console.log(process.argv[1]); process.exit(3)", text],
        );
        assert!(done.stdout.contains(text));
        assert!(!done.success);
        let who = world.run("proj", false, "whoami", &["/all"]);
        assert!(who.stdout.contains("dw-"));
    }

    fn js(path: &Path) -> String {
        serde_json::to_string(&path.display().to_string()).unwrap()
    }

    fn reads_only_what_is_allowed(world: &World) {
        // Das zweite Projekt war schon einmal freigegeben, für einen anderen Lauf.
        let own = world.node(
            "zweites",
            false,
            "console.log(fs.readFileSync('c.txt','utf8'))",
        );
        assert!(own.contains("GEHEIM"), "{own}");
        for file in ["fremd/b.txt", "zweites/c.txt", "proj/verweis/b.txt"] {
            let out = world.node(
                "proj",
                false,
                &format!(
                    "console.log(fs.readFileSync({},'utf8'))",
                    js(&world.path(file))
                ),
            );
            assert!(out.contains("EPERM") && !out.contains("GEHEIM"), "{out}");
        }
        let out = world.node(
            "proj",
            false,
            &format!("console.log(fs.readdirSync({}))", js(&world.home)),
        );
        assert!(out.contains("EPERM"), "{out}");
        let out = world.node(
            "proj",
            false,
            "console.log(fs.readFileSync('a.txt','utf8'), fs.realpathSync('tief/b.txt'), fs.readFileSync('tief/b.txt','utf8'))",
        );
        assert!(out.contains("projekt") && out.contains("tief\n"), "{out}");
    }

    fn writes_only_in_the_project(world: &World) {
        let out = world.node(
            "proj",
            false,
            &format!(
                "const t=(f)=>{{try{{f();console.log('ja')}}catch(e){{console.log('nein',e.code)}}}};\
                 t(()=>{{fs.mkdirSync('neu');fs.writeFileSync('neu/x.txt','x');fs.renameSync('neu/x.txt','neu/y.txt')}});\
                 t(()=>fs.writeFileSync({},'x'));\
                 t(()=>fs.writeFileSync('.git/config','x'));\
                 t(()=>fs.unlinkSync('.git/hooks/pre-push'));\
                 t(()=>fs.writeFileSync('.git/hooks/neu','x'));\
                 t(()=>fs.renameSync('.git','.alt'));\
                 t(()=>fs.writeFileSync('.git/HEAD',fs.readFileSync('.git/HEAD')))",
                js(&world.path("fremd/b.txt"))
            ),
        );
        let got: Vec<&str> = out.lines().map(|l| &l[..2]).collect();
        assert_eq!(got, ["ja", "ne", "ne", "ne", "ne", "ne", "ja"], "{out}");
        // Was der Agent angelegt hat, gehört weiter dem Nutzer.
        fs::write(world.path("proj/neu/y.txt"), "von mir").unwrap();
        fs::remove_dir_all(world.path("proj/neu")).unwrap();
        let out = world.node("proj", true, "fs.writeFileSync('plan.txt','x')");
        assert!(out.contains("EPERM"), "{out}");
    }

    fn tools_work(world: &World) {
        // Programme, die selbst Programme starten und mit ihnen sprechen.
        let out = world.node(
            "proj",
            false,
            "const c=require('child_process');\
             console.log(c.execFileSync(process.execPath,['-p','6*7']).toString());\
             console.log(c.execSync('echo hallo').toString());",
        );
        assert!(out.contains("42") && out.contains("hallo"), "{out}");
        let bash = r"C:\Program Files\Git\bin\bash.exe";
        let done = world.run(
            "proj",
            false,
            bash,
            &["-lc", "echo eins | cat; ls; git --version"],
        );
        assert!(done.stdout.contains("eins"));
        let done = world.run("proj", false, "git", &["status", "--short"]);
        assert!(done.success && done.stdout.contains("a.txt"));
        let hook = "#!/bin/sh\necho gelaufen | cat > hook.txt\n";
        fs::write(world.path("proj/.git/hooks/pre-commit"), hook).unwrap();
        let commit = "git add a.txt && git -c user.name=a -c user.email=a@b.c commit -qm eins && git log --oneline";
        let done = world.run("proj", false, bash, &["-c", commit]);
        assert!(done.stdout.contains("eins"));
        assert!(world.path("proj/hook.txt").exists());
        // Zwei Agenten zugleich, jeder mit seiner eigenen Git Bash.
        std::thread::scope(|scope| {
            let both = ["proj", "zweites"].map(|place| {
                scope.spawn(move || world.run(place, false, bash, &["-c", "sleep 3; echo da"]))
            });
            for run in both {
                assert!(run.join().unwrap().stdout.contains("da"));
            }
        });
        let mine = Command::new("git")
            .args(["log", "--oneline"])
            .current_dir(world.path("proj"))
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&mine.stdout).contains("eins"));
        assert!(world.run("proj", false, "npm.cmd", &["--version"]).success);
        let done = world.run(
            "proj",
            false,
            "powershell",
            &["-NoProfile", "-Command", "Write-Output (6*7)"],
        );
        assert!(done.stdout.contains("42"));
        world.node(
            "proj",
            false,
            "fetch('https://example.com').then(r=>console.log(r.status),e=>console.log(e.cause))",
        );
        // Große Projekte: Wie lange dauert die erste Freigabe?
        for i in 0..20_000 {
            let dir = world.path(&format!("gross/{}", i / 100));
            if i % 100 == 0 {
                fs::create_dir_all(&dir).unwrap();
            }
            fs::write(dir.join(i.to_string()), "x").unwrap();
        }
        world.run("gross", false, "whoami", &[]);
    }

    /// Die Verschlüsselung von Windows fehlt im Schutz, Git und Cargo brauchen
    /// einen anderen Weg.
    fn encrypted_downloads_work(world: &World) {
        let url = "https://github.com/dtolnay/itoa";
        assert!(
            world
                .run("proj", false, "git", &["ls-remote", url, "HEAD"])
                .success
        );
        let project = world.path("rust");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::write(project.join("src/lib.rs"), "").unwrap();
        fs::write(
            project.join("Cargo.toml"),
            "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\n[dependencies]\nitoa = \"1\"\n",
        )
        .unwrap();
        assert!(world.run("rust", false, "cargo", &["update"]).success);
        // Lädt über einen temporären Ordner, den Python nur für sich freigibt.
        let pip = "-m pip download --no-deps -d pakete idna";
        let pip: Vec<&str> = pip.split(' ').collect();
        assert!(world.run("proj", false, "python", &pip).success);
        let lock = fs::read_to_string(project.join("Cargo.lock")).unwrap();
        assert!(lock.contains("registry+https://github.com/rust-lang/crates.io-index"));
    }

    /// Installationsskripte von Paketen und die Datenkopien der App, beides war
    /// unter Windows vorher offen.
    fn packages_and_app_data(world: &World) {
        let data = tempfile::Builder::new()
            .prefix("devwerft-schutz-")
            .tempdir_in(std::env::var_os("APPDATA").unwrap())
            .unwrap();
        let copy = data.path().join("produktdaten.db");
        fs::write(&copy, "GEHEIM").unwrap();
        let project = world.path("proj");
        fs::write(
            project.join("package.json"),
            r#"{"name":"probe","version":"1.0.0","scripts":{"postinstall":"node nachher.cjs"}}"#,
        )
        .unwrap();
        let script = format!(
            "const fs = require('fs'); const out = [];\n\
             for (const file of [{}, {}, 'a.txt'])\n\
             try {{ out.push(fs.readFileSync(file, 'utf8')) }} catch (e) {{ out.push(e.code) }}\n\
             fs.writeFileSync('nachher.txt', out.join(' '));",
            js(&copy),
            js(&world.path("fremd/b.txt"))
        );
        fs::write(project.join("nachher.cjs"), script).unwrap();
        let args = ["install", "--no-audit", "--no-fund"].map(String::from);
        let job = Job {
            program: "npm.cmd",
            args: &args,
            workdir: &project,
            harness: None,
            read_only: false,
            fenced: false,
            reads: &[],
        };
        let command = world.sandbox.command(&job, Level::Full).unwrap();
        let limit = Duration::from_secs(60);
        let done = sandbox::finish(command, None, limit, &AtomicBool::new(false)).unwrap();
        println!("--- npm install: {done:?}");
        assert_eq!(
            fs::read_to_string(project.join("nachher.txt")).unwrap(),
            "EPERM EPERM projekt"
        );
    }

    fn agents_do_not_reach_each_other(world: &World) {
        let project = world.path("zweites");
        let args = [
            "-e",
            "console.log(process.pid, process.ppid); setTimeout(()=>{},30000)",
        ]
        .map(String::from);
        let mut other = world
            .sandbox
            .command(
                &Job {
                    program: "node",
                    args: &args,
                    workdir: &project,
                    harness: None,
                    read_only: false,
                    fenced: false,
                    reads: &[],
                },
                Level::Full,
            )
            .unwrap()
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut buffer = [0; 64];
        let n = other.stdout.as_mut().unwrap().read(&mut buffer).unwrap();
        let pids = String::from_utf8_lossy(&buffer[..n])
            .trim()
            .replace(' ', ",");
        // Auch die Zwischenschritte des anderen Agenten und die App selbst.
        let running = Command::new("powershell")
            .args(["-NoProfile", "-Command"])
            .arg("(Get-Process sandbox_windows*).Id -join ','")
            .output()
            .unwrap();
        let running = String::from_utf8_lossy(&running.stdout).trim().to_string();
        assert!(running.split(',').count() >= 4, "{running}");
        let script = format!(
            "foreach ($p in {pids},{running}) {{ \
             try {{ Stop-Process -Id $p -Force -ErrorAction Stop; \"$p BEENDET\" }} catch {{ \"$p nein\" }} }}"
        );
        let done = world.run(
            "proj",
            false,
            "powershell",
            &["-NoProfile", "-Command", &script],
        );
        let survived = other.try_wait().unwrap().is_none();
        let _ = other.kill();
        let _ = other.wait();
        assert!(survived);
        assert!(done.stdout.contains("nein"));
        assert!(!done.stdout.contains("BEENDET"));
        // Weder Bildschirm noch Zwischenablage des Nutzers.
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-Command", "Set-Clipboard GEHEIM"])
            .status();
        let done = world.run(
            "proj",
            false,
            "powershell",
            &["-NoProfile", "-STA", "-Command", "Get-Clipboard; 'fertig'"],
        );
        assert!(!done.stdout.contains("GEHEIM"));
    }

    fn stopping_ends_everything(world: &World) {
        let script = "require('child_process').spawn(process.execPath,['-e',\"setInterval(()=>fs.appendFileSync('beat','x'),50)\"],{detached:true,stdio:'ignore'}); setInterval(()=>{},1000)";
        let args = ["-e", script].map(String::from);
        let project = world.path("proj");
        let job = Job {
            program: "node",
            args: &args,
            workdir: &project,
            harness: None,
            read_only: false,
            fenced: false,
            reads: &[],
        };
        let command = world.sandbox.command(&job, Level::Full).unwrap();
        let done = sandbox::finish(
            command,
            None,
            Duration::from_secs(5),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(done.stopped, Some(Stopped::TimedOut));
        std::thread::sleep(Duration::from_millis(500));
        let beats = || fs::metadata(project.join("beat")).unwrap().len();
        let before = beats();
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(beats(), before, "ein Kindprozess läuft weiter");
    }

    fn outside() -> u16 {
        let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut client in server.incoming().flatten() {
                let _ = client.read(&mut [0; 2048]);
                let _ = client.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\nHALLO");
            }
        });
        port
    }

    fn net_rules_hold(world: &World) {
        assert!(sandbox::filters_net(Level::Full));
        let project = world.path("proj");
        let model = outside();
        let settings = |limited| ProjectSandbox {
            net: NetRules {
                limited,
                hosts: vec!["example.com".into()],
            },
            ..Default::default()
        };
        let url = format!("http://127.0.0.1:{model}/v1");
        let script = format!(
            "const net=require('net');\
             const t=async(n,f)=>{{try{{console.log(n,await f())}}catch(e){{console.log(n,'NEIN',e.code||e.message)}}}};\
             const direct=(h,p)=>new Promise((ok,no)=>{{const s=net.connect(p,h,()=>ok('VERBUNDEN'));s.on('error',no);setTimeout(()=>no(new Error('zeit')),5000)}});\
             const web=async(u)=>(await fetch(u)).status;\
             (async()=>{{\
             await t('modell',async()=>(await fetch('http://127.0.0.1:{model}/x')).text());\
             await t('vorbei',()=>direct('1.1.1.1',443));\
             await t('erlaubt',()=>web('https://example.com'));\
             await t('gesperrt',()=>web('https://example.org'));\
             process.exit()}})()"
        );
        let run = |limited| {
            let store = world.sandbox.store();
            store.save(&project, &settings(limited)).unwrap();
            let args = ["-e".to_string(), script.clone()];
            let job = Job {
                program: "node",
                args: &args,
                workdir: &project,
                harness: Some(HarnessKind::Claude),
                read_only: false,
                fenced: false,
                reads: &[],
            };
            let reach = Reach {
                model: Some(&url),
                serves: false,
            };
            let command = world.sandbox.command_reaching(&job, reach, Level::Full);
            let done = sandbox::finish(
                command.unwrap(),
                None,
                Duration::from_secs(60),
                &AtomicBool::new(false),
            )
            .unwrap();
            println!(
                "--- Netz eingeschränkt: {limited}\n{}{}",
                done.stdout, done.stderr
            );
            done.stdout
        };
        let open = run(false);
        assert!(open.contains("vorbei VERBUNDEN"), "{open}");
        let out = run(true);
        assert!(out.contains("modell HALLO"), "{out}");
        assert!(out.contains("vorbei NEIN"), "{out}");
        assert!(out.contains("erlaubt 200"), "{out}");
        assert!(out.contains("gesperrt NEIN"), "{out}");
        assert_eq!(world.sandbox.blocked(&project), ["example.org"]);
    }
}
