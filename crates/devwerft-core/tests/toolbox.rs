//! Vom leeren Rechner zum angemeldeten Agenten (ADR-0104). Jeder Fall läuft in
//! einem eigenen Prozess mit leerem Suchpfad und eigenem Benutzerordner. Git,
//! Node.js, npm und der Agent sind Attrappen, die dieses Programm selbst spielt.
//!
//! `cargo test -p devwerft-core --test toolbox -- echt` lädt stattdessen die
//! wirklichen Archive von Git und Node.js und startet sie.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::ecc::{CommandRunner, Readiness, Setup, SystemRunner};
use devwerft_core::harness::HarnessKind;
use devwerft_core::toolbox::{
    Bundle, Condition, Event, Login, Phase, Places, Signed, Tool, Toolbox, ToolboxError,
    activate_with, signed_in,
};
use sha2::{Digest, Sha256};

const CASE: &str = "TOOLBOX_FALL";
const SELF: &str = "TOOLBOX_ATTRAPPE";
const NPM_FAILS: &str = "TOOLBOX_NPM";

const ECC_READY: &str = r#"{"packageVersion":"2.2.0","results":[{"adapter":{"id":"claude-home","target":"claude"},"status":"ok","issues":[]}]}"#;

type Case = (&'static str, fn(&Path));

const CASES: [Case; 9] = [
    ("alles fehlt", everything),
    ("Eigenes bleibt", keeps),
    ("altes Node.js", outdated),
    ("ohne Internet", offline),
    ("beschädigt", damaged),
    ("npm ohne Internet", npm_offline),
    ("ohne Schreibrecht", no_access),
    ("Anmeldung", login),
    ("npm gehört dem System", foreign_npm),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "als") {
        return play(&args[1], &args[2..]);
    }
    let me = std::env::current_exe().unwrap();
    let name = me.file_stem().unwrap().to_string_lossy().into_owned();
    if ["git", "node", "npm", "claude", "ecc"].contains(&name.as_str()) {
        return play(&name, &args);
    }
    if let Ok(case) = std::env::var(CASE) {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        // Wie in der App ganz am Anfang, aber ohne die Ordner der Hersteller.
        activate_with(&home, &[]);
        sealed();
        if case == "echt" {
            return real(&home);
        }
        let (_, run) = CASES.iter().find(|(name, _)| *name == case).unwrap();
        return run(&home);
    }
    let cases: Vec<&str> = if args.iter().any(|a| a == "echt") {
        vec!["echt"]
    } else {
        CASES.iter().map(|(name, _)| *name).collect()
    };
    let started: Vec<_> = cases
        .into_iter()
        .map(|case| (case, start(&me, case)))
        .collect();
    let mut failed = 0;
    for (case, (mut child, _dir)) in started {
        let ok = child.wait().unwrap().success();
        println!("{case} ... {}", if ok { "ok" } else { "FEHLER" });
        failed += usize::from(!ok);
    }
    assert_eq!(failed, 0, "{failed} Fälle gescheitert");
}

/// Bricht ab, bevor ein Fall echte Programme dieses Rechners benutzt: Er würde
/// sonst mit dem echten npm einen echten Agenten installieren und starten.
fn sealed() {
    for program in ["git", "node", "npm", "claude", "ecc"] {
        let found = SystemRunner.run(program, &["--version"]);
        assert!(found.is_err(), "{program} dieses Rechners ist erreichbar");
    }
}

fn start(me: &Path, case: &str) -> (std::process::Child, tempfile::TempDir) {
    let dir = tempfile::Builder::new()
        .prefix("mit leer ")
        .tempdir()
        .unwrap();
    let path = dir.path().join("pfad");
    fs::create_dir(&path).unwrap();
    // Mehr als das braucht unser Startskript für Git nicht.
    #[cfg(unix)]
    {
        let dirname = ["/usr/bin/dirname", "/bin/dirname"]
            .into_iter()
            .find(|file| Path::new(file).exists())
            .unwrap();
        std::os::unix::fs::symlink(dirname, path.join("dirname")).unwrap();
    }
    let mut command = Command::new(me);
    command
        .env(CASE, case)
        .env(SELF, me)
        .env("HOME", dir.path())
        .env("USERPROFILE", dir.path())
        .env("APPDATA", dir.path().join("roaming"))
        .env("PATH", path)
        // Auf den Rechnern der CI zeigt das auf einen anderen Ordner.
        .env_remove("NPM_CONFIG_PREFIX")
        .env_remove("npm_config_prefix");
    (command.spawn().unwrap(), dir)
}

/// Die Attrappen.
fn play(name: &str, args: &[String]) {
    let has = |word: &str| args.iter().any(|a| a == word);
    // Node.js bekommt unter Windows das Skript von npm.
    let npm = name == "npm" || args.first().is_some_and(|a| a.ends_with("npm-cli.js"));
    match name {
        _ if npm => npm_install(args),
        "git" => println!("git version 9.8.7"),
        "alt" => println!("v12.0.0"),
        "node" => println!("v26.1.0"),
        "claude" if has("status") => {
            let signed = Path::new(&std::env::var_os("HOME").unwrap())
                .join("angemeldet")
                .exists();
            println!("{{\"loggedIn\": {signed}}}");
            std::process::exit(i32::from(!signed));
        }
        "claude" if has("login") => {
            println!("Öffnet https://claude.com/anmelden?code=true");
            let mut code = String::new();
            std::io::stdin().read_line(&mut code).unwrap();
            if code.trim() != "richtig" {
                std::process::exit(1);
            }
            let home = std::env::var_os("HOME").unwrap();
            fs::write(Path::new(&home).join("angemeldet"), "").unwrap();
        }
        "ecc" => println!("{ECC_READY}"),
        "claude" if has("list") => println!("[]"),
        "claude" => println!("2.1.0 (Claude Code)"),
        other => panic!("unbekannte Attrappe {other}"),
    }
}

fn npm_install(args: &[String]) {
    if let Ok(error) = std::env::var(NPM_FAILS) {
        eprintln!("npm error code {error}\nnpm error {error}: ging nicht");
        std::process::exit(1);
    }
    let ecc = args.iter().any(|a| a == "ecc-universal");
    if ecc && !args.iter().any(|a| a == "--prefix") {
        eprintln!("npm error code EACCES\nnpm error syscall mkdir");
        std::process::exit(243);
    }
    assert!(
        ecc || args.contains(&"--allow-scripts=@anthropic-ai/claude-code".into()),
        "{args:?}"
    );
    let at = args.iter().position(|a| a == "--prefix").unwrap();
    let prefix = Path::new(&args[at + 1]);
    let bin = if cfg!(windows) {
        prefix.to_path_buf()
    } else {
        prefix.join("bin")
    };
    let program = if ecc { "ecc" } else { "claude" };
    put(&bin, program, program);
}

/// Legt ein Programm ab, das dieses hier als `part` startet.
fn put(dir: &Path, name: &str, part: &str) {
    fs::create_dir_all(dir).unwrap();
    if cfg!(windows) {
        fs::copy(
            std::env::var_os(SELF).unwrap(),
            dir.join(format!("{part}.exe")),
        )
        .unwrap();
        return;
    }
    let file = dir.join(name);
    fs::write(&file, script(part)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn script(part: &str) -> String {
    format!("#!/bin/sh\nexec \"${SELF}\" als {part} \"$@\"\n")
}

/// Ein Archiv, wie es der Hersteller packt.
fn archive(tool: Tool) -> Vec<u8> {
    if cfg!(windows) {
        let me = fs::read(std::env::var_os(SELF).unwrap()).unwrap();
        let shim = b"SET \"_prog=node\"\r\n\"%_prog%\"  \"%dp0%\\node_modules\\npm\\bin\\npm-cli.js\" %*\r\n";
        let files: Vec<(&str, &[u8])> = match tool {
            Tool::Git => vec![("cmd/git.exe", &me), ("LICENSE.txt", b"")],
            Tool::Node => vec![
                ("node-win/node.exe", &me),
                ("node-win/npm.cmd", shim),
                ("node-win/node_modules/npm/bin/npm-cli.js", b""),
            ],
        };
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, content) in files {
            zip.start_file(name, plain).unwrap();
            zip.write_all(content).unwrap();
        }
        return zip.finish().unwrap().into_inner();
    }
    let files = match tool {
        Tool::Git => vec![("bin/git", "git"), ("ssl/cacert.pem", "git")],
        Tool::Node => vec![("node-x/bin/node", "node"), ("node-x/bin/npm", "npm")],
    };
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for (name, part) in files {
        let content = script(part);
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, name, content.as_bytes())
            .unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

/// Gibt die Archive heraus und zählt mit.
struct Shop {
    bundles: Vec<Bundle>,
    asked: Arc<AtomicUsize>,
}

fn shop() -> Shop {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let end = if cfg!(windows) { "zip" } else { "tar.gz" };
    let goods = [Tool::Git, Tool::Node].map(|tool| (tool, archive(tool)));
    let bundles = goods
        .iter()
        .map(|(tool, content)| Bundle {
            tool: *tool,
            url: format!("{address}/{}.{end}", tool.program()),
            sha256: Sha256::digest(content)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            size: content.len() as u64,
            unpacked: content.len() as u64,
        })
        .collect();
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let first = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
            counter.fetch_add(1, Ordering::Relaxed);
            let (_, content) = goods
                .iter()
                .find(|(tool, _)| first.contains(&format!("/{}.", tool.program())))
                .unwrap();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                content.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(content);
        }
    });
    Shop { bundles, asked }
}

fn toolbox(home: &Path, bundles: Vec<Bundle>) -> Toolbox<'static, SystemRunner> {
    Toolbox {
        bundles,
        ..Toolbox::new(Places::in_home(home), &SystemRunner)
    }
}

fn install(toolbox: &Toolbox<'_, SystemRunner>) -> (Result<(), ToolboxError>, Vec<Event>) {
    let mut events = Vec::new();
    let result = toolbox.install(HarnessKind::Claude, &Arc::default(), &mut |event| {
        events.push(event)
    });
    (result, events)
}

fn conditions(toolbox: &Toolbox<'_, SystemRunner>) -> Vec<Condition> {
    toolbox.parts().iter().map(|p| p.condition).collect()
}

/// Nie darf eine rohe Meldung des Systems übrig bleiben.
fn readable(err: &ToolboxError) {
    let text = err.to_string();
    assert!(!text.contains("os error"), "{text}");
}

fn everything(home: &Path) {
    let shop = shop();
    let toolbox = toolbox(home, shop.bundles.clone());
    assert_eq!(conditions(&toolbox), [Condition::Missing; 2]);
    assert!(toolbox.parts().iter().all(|p| p.download > 0 && !p.manual));

    let (result, events) = install(&toolbox);
    assert_eq!(result, Ok(()));
    let phases: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::Phase(phase, tool) => Some((*phase, *tool)),
            Event::Bytes(..) => None,
        })
        .collect();
    assert_eq!(
        phases,
        [
            (Phase::Download, Some(Tool::Git)),
            (Phase::Unpack, Some(Tool::Git)),
            (Phase::Download, Some(Tool::Node)),
            (Phase::Unpack, Some(Tool::Node)),
            (Phase::Agent, None),
        ]
    );
    // Ohne Neustart gefunden, und nichts liegt mehr herum.
    assert_eq!(conditions(&toolbox), [Condition::Ready; 2]);
    assert!(SystemRunner.run("claude", &["--version"]).unwrap().success);
    let downloads = fs::read_dir(toolbox.places.root.join("downloads")).unwrap();
    assert_eq!(downloads.count(), 0);

    // Ein zweites Mal gibt es nichts zu tun.
    let (result, events) = install(&toolbox);
    assert_eq!((result, events), (Ok(()), vec![]));
    assert_eq!(shop.asked.load(Ordering::Relaxed), 2);
}

/// Was der Nutzer selbst installiert hat, geht vor.
fn keeps(home: &Path) {
    put(&home.join("pfad"), "git", "git");
    let shop = shop();
    let toolbox = toolbox(home, shop.bundles.clone());
    assert_eq!(conditions(&toolbox), [Condition::Ready, Condition::Missing]);
    assert_eq!(install(&toolbox).0, Ok(()));
    assert_eq!(shop.asked.load(Ordering::Relaxed), 1);
    assert!(!toolbox.places.root.join("ergaenzend/git").exists());
}

/// Ein zu altes Node.js steht vor unserem im Suchpfad.
fn outdated(home: &Path) {
    if cfg!(windows) {
        // Die Attrappe erkennt sich dort am Dateinamen und kennt nur eine Fassung.
        return;
    }
    put(&home.join("pfad"), "node", "alt");
    let toolbox = toolbox(home, shop().bundles);
    assert_eq!(conditions(&toolbox), [Condition::Missing, Condition::Old]);
    assert_eq!(install(&toolbox).0, Ok(()));
    assert_eq!(conditions(&toolbox), [Condition::Ready; 2]);
    assert!(toolbox.places.root.join("vorrang/node").exists());
}

fn offline(home: &Path) {
    let mut bundles = shop().bundles;
    for bundle in &mut bundles {
        bundle.url = format!("http://127.0.0.1:9/{}", bundle.file());
    }
    let toolbox = toolbox(home, bundles);
    let err = install(&toolbox).0.unwrap_err();
    assert_eq!(err, ToolboxError::Offline);
    readable(&err);
}

fn damaged(home: &Path) {
    let mut bundles = shop().bundles;
    bundles[0].sha256 = "0".repeat(64);
    let toolbox = toolbox(home, bundles);
    assert_eq!(install(&toolbox).0, Err(ToolboxError::Damaged));
    assert_eq!(conditions(&toolbox)[0], Condition::Missing);
    let downloads = fs::read_dir(toolbox.places.root.join("downloads")).unwrap();
    assert_eq!(downloads.count(), 0);
}

/// Git und Node.js bleiben, beim nächsten Mal fehlt nur noch der Agent.
fn npm_offline(home: &Path) {
    let shop = shop();
    let toolbox = toolbox(home, shop.bundles.clone());
    // SAFETY: Der Laden liest keine Umgebung, sonst läuft hier nichts.
    unsafe { std::env::set_var(NPM_FAILS, "ENOTFOUND") };
    assert_eq!(install(&toolbox).0, Err(ToolboxError::Offline));
    assert_eq!(conditions(&toolbox), [Condition::Ready; 2]);
    // SAFETY: wie oben.
    unsafe { std::env::set_var(NPM_FAILS, "EACCES") };
    let err = install(&toolbox).0.unwrap_err();
    assert!(matches!(err, ToolboxError::NoAccess(_)), "{err:?}");
    // SAFETY: wie oben.
    unsafe { std::env::remove_var(NPM_FAILS) };
    assert_eq!(install(&toolbox).0, Ok(()));
    assert_eq!(shop.asked.load(Ordering::Relaxed), 2);
}

/// Ein gesperrter Ordner, auch wenn die Tests als Administrator laufen.
fn no_access(home: &Path) {
    let places = Places::in_home(home);
    fs::create_dir_all(places.root.parent().unwrap()).unwrap();
    fs::write(&places.root, "").unwrap();
    let err = install(&toolbox(home, shop().bundles)).0.unwrap_err();
    readable(&err);
    assert!(err.to_string().contains("noch einmal"), "{err}");
}

fn login(home: &Path) {
    let toolbox = toolbox(home, shop().bundles);
    assert_eq!(install(&toolbox).0, Ok(()));
    let agent = HarnessKind::Claude;
    assert_eq!(signed_in(&SystemRunner, agent), Signed::Out);

    let wrong = Login::start(agent, false).unwrap();
    wait(|| wrong.status().has_link);
    assert_eq!(
        wrong.status().link.as_deref(),
        Some("https://claude.com/anmelden?code=true")
    );
    assert!(wrong.code("zwei\nZeilen").is_err());
    wrong.code("falsch").unwrap();
    wait(|| !wrong.status().running);
    assert!(!wrong.status().done);
    assert!(wrong.status().error.unwrap().contains("Anmelden"));

    // Wer abbricht, lässt nichts laufen.
    let left = Login::start(agent, false).unwrap();
    wait(|| left.status().has_link);
    drop(left);

    let right = Login::start(agent, true).unwrap();
    wait(|| right.status().has_link);
    right.code(" richtig ").unwrap();
    wait(|| !right.status().running);
    assert!(right.status().done, "{:?}", right.status());
    assert_eq!(signed_in(&SystemRunner, agent), Signed::In);
}

/// Der Ordner von npm gehört oft dem System. Dann landet die Grundausstattung
/// bei uns, statt an fehlenden Rechten zu scheitern.
fn foreign_npm(home: &Path) {
    let toolbox = toolbox(home, shop().bundles);
    assert_eq!(install(&toolbox).0, Ok(()));
    let ready = Setup::new(&SystemRunner).prepare_harness(HarnessKind::Claude, None, true);
    assert!(matches!(ready, Ok(Readiness::Ready)), "{ready:?}");
}

fn wait(done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "dauert zu lange");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Lädt die wirklichen Archive. Der Agent selbst wird nicht installiert, nur
/// geprüft, dass npm läuft und in unseren Ordner zeigt.
fn real(home: &Path) {
    let toolbox = Toolbox::new(Places::in_home(home), &SystemRunner);
    let stop = Arc::new(AtomicBool::new(false));
    toolbox.install_tools(&stop, &mut |_| {}).unwrap();
    assert_eq!(conditions(&toolbox), [Condition::Ready; 2]);
    println!("{:?}", toolbox.parts());
    let npm = SystemRunner.run("npm", &["prefix", "--global"]).unwrap();
    println!("{npm:?}");
    let prefix = Path::new(npm.stdout.trim());
    assert_eq!(prefix, toolbox.places.packages());
    // Ein wirkliches Repository über das Netz braucht Zertifikate und Helfer.
    let git = |args: &[&str]| {
        let out = SystemRunner.run_in(Some(home), "git", args).unwrap();
        assert!(out.success, "{out:?}");
        out.stdout
    };
    git(&["init", "probe"]);
    let heads = git(&["ls-remote", "https://github.com/git/git-scm.com", "HEAD"]);
    assert!(heads.contains("HEAD"), "{heads}");
}
