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
use devwerft_core::process::{alone, in_use};
use devwerft_core::toolbox::{
    Bundle, Condition, Event, Freshness, Login, Phase, Places, Signed, Tool, Toolbox, ToolboxError,
    activate_with, signed_in,
};
use sha2::{Digest, Sha256};

const CASE: &str = "TOOLBOX_FALL";
const SELF: &str = "TOOLBOX_ATTRAPPE";
const NPM_FAILS: &str = "TOOLBOX_NPM";
/// Wo eine Attrappe liegt, die als Skript startet.
const PLACE: &str = "TOOLBOX_ORT";
/// Statt der verlangten Fassung installiert npm diese.
const CLAUDE_IS: &str = "TOOLBOX_CLAUDE";
const CLAUDE: &str = "@anthropic-ai/claude-code";

const ECC_READY: &str = r#"{"packageVersion":"2.2.0","results":[{"adapter":{"id":"claude-home","target":"claude"},"status":"ok","issues":[]}]}"#;

type Case = (&'static str, fn(&Path));

const CASES: [Case; 13] = [
    ("alles fehlt", everything),
    ("Eigenes bleibt", keeps),
    ("altes Node.js", outdated),
    ("ohne Internet", offline),
    ("beschädigt", damaged),
    ("npm ohne Internet", npm_offline),
    ("ohne Schreibrecht", no_access),
    ("Anmeldung", login),
    ("npm gehört dem System", foreign_npm),
    ("alte Fassungen", renews),
    ("Neues läuft nicht", falls_back),
    ("Neues läuft nur daneben", breaks_in_place),
    ("in Benutzung", waits),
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
    // Unser Startskript für Git braucht `dirname`, npm und seine Pakete die anderen.
    #[cfg(unix)]
    for name in ["dirname", "sh", "env"] {
        let program = [Path::new("/usr/bin"), Path::new("/bin")]
            .iter()
            .map(|dir| dir.join(name))
            .find(|file| file.exists())
            .unwrap();
        std::os::unix::fs::symlink(program, path.join(name)).unwrap();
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

/// Welche Fassung die Attrappe spielt, steht in einer Datei bei ihr.
fn version(usual: &str) -> String {
    let place = std::env::var_os(PLACE)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_exe().unwrap().parent().unwrap().into());
    let agent = Path::new("../lib/node_modules").join(CLAUDE);
    let found = [Path::new(""), Path::new(".."), &agent]
        .iter()
        .find_map(|dir| fs::read_to_string(place.join(dir).join("fassung")).ok());
    let version = found.unwrap_or_else(|| usual.into());
    // Läuft beim Ausprobieren, an seinem Platz aber nicht mehr.
    let (version, only_beside) = match version.strip_prefix("daneben ") {
        Some(version) => (version.to_string(), true),
        None => (version, false),
    };
    let beside = place.components().any(|c| c.as_os_str() == "downloads");
    if version == "kaputt" || only_beside && !beside {
        std::process::exit(1);
    }
    version
}

/// Die Attrappen.
fn play(name: &str, args: &[String]) {
    let has = |word: &str| args.iter().any(|a| a == word);
    // Node.js bekommt unter Windows das Skript von npm.
    let npm = name == "npm" || args.first().is_some_and(|a| a.ends_with("npm-cli.js"));
    match name {
        _ if npm && has("--version") => println!("11.0.0"),
        _ if npm => npm_install(args),
        "git" => println!("git version {}", version("9.8.7")),
        "alt" => println!("v12.0.0"),
        "node" => println!("v{}", version("26.1.0")),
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
        "claude" => println!("{} (Claude Code)", version("2.1.0")),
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
    if ecc {
        return put(&bin, "ecc", "ecc");
    }
    let package = args.last().unwrap();
    let version = package.strip_prefix(&format!("{CLAUDE}@")).unwrap();
    let version = std::env::var(CLAUDE_IS).unwrap_or_else(|_| version.into());
    claude(prefix, &version);
}

/// Legt den Agenten so ab wie npm.
fn claude(prefix: &Path, version: &str) {
    let modules = if cfg!(windows) {
        prefix.join("node_modules")
    } else {
        prefix.join("lib").join("node_modules")
    };
    let package = modules.join(CLAUDE);
    put(&package.join("bin"), "claude", "claude");
    let named = version.trim_start_matches("daneben ");
    fs::write(
        package.join("package.json"),
        format!("{{\"version\": \"{named}\"}}"),
    )
    .unwrap();
    fs::write(package.join("fassung"), version).unwrap();
    if cfg!(windows) {
        let call = "\"%dp0%\\node_modules\\@anthropic-ai\\claude-code\\bin\\claude.exe\"   %*\r\n";
        fs::write(prefix.join("claude.cmd"), call).unwrap();
    }
    #[cfg(unix)]
    {
        fs::create_dir_all(prefix.join("bin")).unwrap();
        let link = prefix.join("bin/claude");
        let _ = fs::remove_file(&link);
        let target = format!("../lib/node_modules/{CLAUDE}/bin/claude");
        std::os::unix::fs::symlink(target, link).unwrap();
    }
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
    format!("#!/bin/sh\n{PLACE}=$(dirname \"$0\") exec \"${SELF}\" als {part} \"$@\"\n")
}

/// Ein Archiv, wie es der Hersteller packt.
fn archive(tool: Tool, version: &str) -> Vec<u8> {
    if cfg!(windows) {
        let me = fs::read(std::env::var_os(SELF).unwrap()).unwrap();
        let shim = b"SET \"_prog=node\"\r\n\"%_prog%\"  \"%dp0%\\node_modules\\npm\\bin\\npm-cli.js\" %*\r\n";
        let files: Vec<(&str, &[u8])> = match tool {
            // Mehr als ein Eintrag oben, sonst gälte `cmd` als bloße Verpackung.
            Tool::Git => vec![
                ("cmd/git.exe", &me),
                ("cmd/fassung", version.as_bytes()),
                ("LICENSE.txt", b""),
            ],
            Tool::Node => vec![
                ("node-win/node.exe", &me),
                ("node-win/fassung", version.as_bytes()),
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
        Tool::Git => vec![
            ("bin/git", script("git")),
            ("bin/fassung", version.into()),
            ("ssl/cacert.pem", String::new()),
        ],
        Tool::Node => vec![
            ("node-x/bin/node", script("node")),
            ("node-x/bin/fassung", version.into()),
            ("node-x/bin/npm", script("npm")),
            ("node-x/lib/node_modules/npm/bin/npm-cli.js", String::new()),
        ],
    };
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for (name, content) in files {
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
    shop_with(["9.8.7", "26.1.0"], ["9.8.7", "26.1.0"])
}

/// `inside`: was die Programme wirklich sind, falls es nicht stimmt.
fn shop_with(versions: [&str; 2], inside: [&str; 2]) -> Shop {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let end = if cfg!(windows) { "zip" } else { "tar.gz" };
    let goods = [
        (Tool::Git, archive(Tool::Git, inside[0])),
        (Tool::Node, archive(Tool::Node, inside[1])),
    ];
    let bundles = goods
        .iter()
        .zip(versions)
        .map(|((tool, content), version)| Bundle {
            tool: *tool,
            version: version.into(),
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

    // Auch beim Erneuern: Ein altes Git des Nutzers bleibt, wie es ist.
    let newer = Toolbox {
        bundles: shop_with(["10.0.0", "26.1.0"], ["10.0.0", "26.1.0"]).bundles,
        ..toolbox
    };
    let labels: Vec<_> = newer.held().iter().map(|held| held.label).collect();
    assert_eq!(labels, ["Node.js", "Claude Code"]);
    assert_eq!(renew(&newer, false), Ok(()));
    assert_eq!(installed("git"), "git version 9.8.7");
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
    assert!(alone().is_none(), "ein laufender Agent hält Austausch auf");
    drop(left);

    let right = Login::start(agent, true).unwrap();
    wait(|| right.status().has_link);
    right.code(" richtig ").unwrap();
    wait(|| !right.status().running);
    assert!(right.status().done, "{:?}", right.status());
    assert_eq!(signed_in(&SystemRunner, agent), Signed::In);
    assert!(alone().is_some(), "eine fertige Anmeldung hält auf");
}

/// Der Ordner von npm gehört oft dem System. Dann landet die Grundausstattung
/// bei uns, statt an fehlenden Rechten zu scheitern.
fn foreign_npm(home: &Path) {
    let toolbox = toolbox(home, shop().bundles);
    assert_eq!(install(&toolbox).0, Ok(()));
    let ready = Setup::new(&SystemRunner).prepare_harness(HarnessKind::Claude, None, true);
    assert!(matches!(ready, Ok(Readiness::Ready)), "{ready:?}");
}

fn renew(toolbox: &Toolbox<'_, SystemRunner>, again: bool) -> Result<(), ToolboxError> {
    toolbox.renew(again, &|| true, &Arc::default(), &mut |_| {})
}

/// Was ein Start über den Suchpfad meldet.
fn installed(program: &str) -> String {
    let out = SystemRunner.run(program, &["--version"]).unwrap();
    assert!(out.success, "{program}: {out:?}");
    out.stdout.trim().to_string()
}

fn freshness(toolbox: &Toolbox<'_, SystemRunner>) -> Vec<Freshness> {
    toolbox.held().iter().map(|h| h.freshness).collect()
}

/// Nichts Halbes darf liegen bleiben.
fn tidy(toolbox: &Toolbox<'_, SystemRunner>) {
    let root = &toolbox.places.root;
    assert!(!root.join("vorher").exists());
    assert_eq!(fs::read_dir(root.join("downloads")).unwrap().count(), 0);
}

/// Alles installiert, der Agent in einer alten Fassung. Dazu ein Laden, der
/// Git und Node.js neuer anbietet.
fn outgrown(home: &Path, inside: [&str; 2]) -> (Toolbox<'static, SystemRunner>, Shop) {
    let toolbox = toolbox(home, shop().bundles);
    assert_eq!(install(&toolbox).0, Ok(()));
    assert_eq!(freshness(&toolbox), [Freshness::Current; 3]);
    claude(&toolbox.places.packages(), "2.0.0");
    let shop = shop_with(["9.8.10", "26.2.0"], inside);
    let bundles = shop.bundles.clone();
    (Toolbox { bundles, ..toolbox }, shop)
}

fn renews(home: &Path) {
    let (toolbox, shop) = outgrown(home, ["9.8.10", "26.2.0"]);
    // Ein erneutes Installieren fände alles vorhanden.
    assert_eq!(conditions(&toolbox), [Condition::Ready; 2]);
    assert_eq!(freshness(&toolbox), [Freshness::Old; 3]);
    assert_eq!(installed("claude"), "2.0.0 (Claude Code)");

    assert_eq!(renew(&toolbox, false), Ok(()));
    assert_eq!(freshness(&toolbox), [Freshness::Current; 3]);
    assert_eq!(installed("git"), "git version 9.8.10");
    assert_eq!(installed("node"), "v26.2.0");
    assert_eq!(installed("npm"), "11.0.0");
    let wanted = &toolbox.held()[2].wanted;
    assert_eq!(installed("claude"), format!("{wanted} (Claude Code)"));
    tidy(&toolbox);

    assert_eq!(renew(&toolbox, false), Ok(()));
    assert_eq!(shop.asked.load(Ordering::Relaxed), 2);
}

/// Die alten Fassungen, unverändert und startbar.
fn still_old(toolbox: &Toolbox<'_, SystemRunner>) {
    assert_eq!(installed("git"), "git version 9.8.7");
    assert_eq!(installed("node"), "v26.1.0");
    assert_eq!(installed("claude"), "2.0.0 (Claude Code)");
    assert_eq!(freshness(toolbox), [Freshness::Refused; 3]);
    tidy(toolbox);
}

fn falls_back(home: &Path) {
    let (toolbox, shop) = outgrown(home, ["kaputt", "kaputt"]);
    // SAFETY: Der Laden liest keine Umgebung, sonst läuft hier nichts.
    unsafe { std::env::set_var(CLAUDE_IS, "kaputt") };
    let err = renew(&toolbox, false).unwrap_err();
    assert_eq!(err, ToolboxError::Kept("Claude Code"));
    readable(&err);
    still_old(&toolbox);

    // Von selbst kommt dieselbe Fassung nicht noch einmal.
    assert_eq!(renew(&toolbox, false), Ok(()));
    assert_eq!(shop.asked.load(Ordering::Relaxed), 2);

    // Auf Wunsch schon, etwa nachdem ein Virenscanner sie freigegeben hat.
    // SAFETY: wie oben.
    unsafe { std::env::remove_var(CLAUDE_IS) };
    let toolbox = Toolbox {
        bundles: shop_with(["9.8.10", "26.2.0"], ["9.8.10", "26.2.0"]).bundles,
        ..toolbox
    };
    assert_eq!(renew(&toolbox, true), Ok(()));
    assert_eq!(freshness(&toolbox), [Freshness::Current; 3]);
    tidy(&toolbox);
}

/// Der Fehler zeigt sich erst nach dem Austausch.
fn breaks_in_place(home: &Path) {
    let (toolbox, _shop) = outgrown(home, ["daneben 9.8.10", "daneben 26.2.0"]);
    let wanted = toolbox.held()[2].wanted.clone();
    // SAFETY: Der Laden liest keine Umgebung, sonst läuft hier nichts.
    unsafe { std::env::set_var(CLAUDE_IS, format!("daneben {wanted}")) };
    assert!(matches!(renew(&toolbox, false), Err(ToolboxError::Kept(_))));
    still_old(&toolbox);
}

fn waits(home: &Path) {
    let (toolbox, shop) = outgrown(home, ["9.8.10", "26.2.0"]);
    let asked = || shop.asked.load(Ordering::Relaxed);
    let busy = in_use();
    assert_eq!(renew(&toolbox, false), Err(ToolboxError::InUse));
    drop(busy);
    let agent = |idle: &dyn Fn() -> bool| toolbox.renew(false, idle, &Arc::default(), &mut |_| {});
    assert_eq!(agent(&|| false), Err(ToolboxError::InUse));
    assert_eq!(asked(), 0, "umsonst geladen");

    // Während des Ladens beginnt ein Agent.
    let looks = AtomicUsize::new(0);
    let late = || looks.fetch_add(1, Ordering::Relaxed) == 0;
    assert_eq!(agent(&late), Err(ToolboxError::InUse));
    assert_eq!(installed("git"), "git version 9.8.7");
    assert_eq!(freshness(&toolbox), [Freshness::Old; 3]);
    assert_eq!(renew(&toolbox, false), Ok(()));
    assert_eq!(freshness(&toolbox), [Freshness::Current; 3]);
    tidy(&toolbox);

    // Wer während des Austauschs startet, wartet ihn ab.
    let quiet = alone().unwrap();
    let started = Arc::new(AtomicBool::new(false));
    let seen = Arc::clone(&started);
    let other = std::thread::spawn(move || {
        let version = installed("git");
        seen.store(true, Ordering::Relaxed);
        version
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(!started.load(Ordering::Relaxed));
    // Der Austausch selbst darf ausprobieren.
    assert_eq!(installed("git"), "git version 9.8.10");
    drop(quiet);
    assert_eq!(other.join().unwrap(), "git version 9.8.10");
}

fn wait(done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(30), "dauert zu lange");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Lädt die wirklichen Archive und erneuert wirkliche Agenten, ohne sie zu mehr
/// als `--version` zu starten. Alles liegt in einem Wegwerf-Ordner.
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

    // Alte Agenten, dazu ein Git und ein Node.js, die nicht mehr starten.
    let spans: serde_json::Value =
        serde_json::from_str(include_str!("../src/harness/checked-versions.json")).unwrap();
    for agent in ["claude", "codex"] {
        let all = spans.as_array().unwrap();
        let span = all.iter().find(|span| span["agent"] == agent).unwrap();
        let name = span["package"].as_str().unwrap();
        let package = format!("{name}@{}", span["from"].as_str().unwrap());
        let scripts = format!("--allow-scripts={name}");
        let args = ["install", "--global", "--no-audit", &scripts, &package];
        let out = SystemRunner.run("npm", &args).unwrap();
        assert!(out.success, "{out:?}");
    }
    let own = toolbox.places.root.join("ergaenzend");
    let programs = if cfg!(windows) {
        ["git/cmd/git.exe", "node/node.exe"]
    } else {
        ["git/bin/git", "node/bin/node"]
    };
    for program in programs {
        fs::remove_file(own.join(program)).unwrap();
    }
    assert_eq!(freshness(&toolbox), [Freshness::Old; 4]);
    assert_eq!(renew(&toolbox, false), Ok(()));
    assert_eq!(freshness(&toolbox), [Freshness::Current; 4]);
    for held in toolbox.held() {
        println!("{held:?}");
    }
    for program in ["git", "node", "npm", "claude", "codex"] {
        println!("{program}: {}", installed(program));
    }
    tidy(&toolbox);
}
