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
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    use devwerft_core::harness::HarnessKind;
    use devwerft_core::sandbox::{self, Finished, Job, Level, Sandbox};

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
                ("proj/.git/config", "[core]\n"),
                ("proj/.git/hooks/pre-push", "alt"),
                ("proj/tief/b.txt", "tief"),
                ("fremd/b.txt", "GEHEIM"),
                ("zweites/c.txt", "GEHEIM"),
            ] {
                let path = base.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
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
        let own = world.node("zweites", false, "console.log(fs.readFileSync('c.txt','utf8'))");
        assert!(own.contains("GEHEIM"), "{own}");
        for file in ["fremd/b.txt", "zweites/c.txt"] {
            let out = world.node(
                "proj",
                false,
                &format!("console.log(fs.readFileSync({},'utf8'))", js(&world.path(file))),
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
                 t(()=>fs.writeFileSync('.git/HEAD','ok'))",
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
        let done = world.run("proj", false, bash, &["-lc", "echo eins | cat; ls; git --version"]);
        assert!(done.stdout.contains("eins"));
        world.run("proj", false, "git", &["status"]);
        world.run("proj", false, "npm", &["--version"]);
        world.run("proj", false, "npm.cmd", &["view", "left-pad", "version"]);
        world.run("proj", false, "powershell", &["-NoProfile", "-Command", "Get-Date; $env:USERNAME"]);
        world.run("proj", false, "python", &["-c", "import subprocess;print(subprocess.run(['cmd','/c','echo py'],capture_output=True))"]);
        world.run("proj", false, "curl", &["-sI", "https://example.com"]);
    }
}
