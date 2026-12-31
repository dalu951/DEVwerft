//! Produkte mit eigener Datenbank am Handy ausprobieren (ADR-0133): Genau ein Gerät
//! kommt hinein, die echten Einträge bleiben unberührt, und mit dem Schließen ist Schluss.
//! Das Produkt läuft dabei wirklich.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use devwerft_core::care::SystemDirRunner;
use devwerft_core::project::{NewProject, ProjectKind, StarterTemplate, Template, create_project};
use devwerft_core::publish::prepare_local;
use devwerft_core::share::{Content, Product, ProductError, Share};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(120);
static GO: AtomicBool = AtomicBool::new(false);

fn project(starter: StarterTemplate) -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let request = NewProject {
        kind: ProjectKind::App,
        parent: dir.path().to_path_buf(),
        name: "Haushaltsbuch".into(),
        starter,
        design: None,
    };
    let made = create_project(&request, &SystemDirRunner, None, &Template::game_studios());
    let root = made.unwrap().path;
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "--allow-empty",
            "-qm",
            "x",
        ],
    ] {
        let done = Command::new("git").current_dir(&root).args(args).status();
        assert!(done.unwrap().success());
    }
    (dir, root)
}

/// Legt einen Eintrag in der echten Datenbank an, so wie das Produkt es täte.
fn enter(root: &std::path::Path, title: &str) {
    let script = r#"
import path from "node:path";
import { pathToFileURL } from "node:url";
const load = (file) => import(pathToFileURL(path.resolve(file)).href);
const { openDatabase } = await load("server/db.js");
const { entryStore } = await load("server/entries.js");
const db = openDatabase(path.resolve("data"), path.resolve("migrations"));
if (process.argv[1]) entryStore(db).add({ title: process.argv[1], note: "", done: false });
console.log(entryStore(db).list().map((e) => e.title).join(","));
db.close();
"#;
    let done = Command::new("node")
        .current_dir(root)
        .args(["--no-warnings", "--input-type=module", "-e", script, title])
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}

fn start(root: &std::path::Path, copy: bool) -> Result<Product, ProductError> {
    start_with(root, copy, &[])
}

fn start_with(
    root: &std::path::Path,
    copy: bool,
    env: &[(String, String)],
) -> Result<Product, ProductError> {
    let site = prepare_local(root, "HEAD", &SystemDirRunner)
        .unwrap()
        .unwrap();
    Product::start(
        Arc::new(site),
        copy.then(|| root.join("data")).as_deref(),
        env,
        &GO,
    )
}

fn open(product: Product) -> Share {
    let content = Content::Product(Box::new(product));
    let refusal = "Bitte neu scannen".to_string();
    Share::open(content, Ipv4Addr::LOCALHOST, LONG, refusal, || {}).unwrap()
}

/// Adresse und Code.
fn parts(share: &Share) -> (SocketAddr, String) {
    let url = share.url();
    let (address, code) = url
        .strip_prefix("http://")
        .unwrap()
        .split_once('/')
        .unwrap();
    (address.parse().unwrap(), code.to_string())
}

fn ask(to: SocketAddr, line: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(to).unwrap();
    let host = if headers.contains("Host:") {
        String::new()
    } else {
        format!("Host: {to}\r\n")
    };
    let length = if body.is_empty() {
        String::new()
    } else {
        format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        )
    };
    write!(
        stream,
        "{line} HTTP/1.1\r\n{host}{headers}{length}\r\n{body}"
    )
    .unwrap();
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    text
}

fn status(answer: &str) -> &str {
    answer.split(' ').nth(1).unwrap_or_default()
}

fn cookie(answer: &str) -> String {
    assert_eq!(status(answer), "303", "{answer}");
    let value = answer.split("Set-Cookie: ").nth(1).unwrap();
    format!(
        "Cookie: anderes=1; {}\r\n",
        value.split(';').next().unwrap()
    )
}

/// Hält fest, was in der Umgebung des laufenden Produkts steht.
/// Gehört vor den Start: Danach käme der Test der Datei zuvor.
const NOTE: &str = r#"
import { mkdirSync as noteDir, writeFileSync as note } from "node:fs";
noteDir(process.env.DATA_DIR, { recursive: true });
note(`${process.env.DATA_DIR}/umgebung`, `${process.env.KARTEN_API_KEY} ${process.env.HOST}`);
"#;

#[test]
fn das_produkt_bekommt_seine_schluessel_auch_fuers_handy() {
    let (_dir, root) = project(StarterTemplate::WebData);
    let main = root.join("server/main.js");
    let code = fs::read_to_string(&main).unwrap();
    fs::write(&main, format!("{NOTE}{code}")).unwrap();
    let done = Command::new("git")
        .current_dir(&root)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["commit", "-qam", "x"])
        .status();
    assert!(done.unwrap().success());

    let env = [
        ("KARTEN_API_KEY", "geheim-1234"),
        // Der Schutz des Produkts lässt sich darüber nicht lockern.
        ("HOST", "0.0.0.0"),
    ]
    .map(|(name, value)| (name.to_string(), value.to_string()));
    let product = start_with(&root, false, &env).unwrap();
    let seen = fs::read_to_string(product.data().unwrap().join("umgebung")).unwrap();
    assert_eq!(seen, "geheim-1234 127.0.0.1");
}

#[test]
fn genau_ein_geraet_arbeitet_mit_einer_kopie() {
    let (_dir, root) = project(StarterTemplate::WebData);
    enter(&root, "Miete");
    let share = open(start(&root, true).unwrap());
    let (to, code) = parts(&share);

    // Mit der richtigen Adresse, aber ohne Code: nichts.
    for path in [
        "GET /",
        "GET /api/entries",
        "POST /api/entries",
        "GET /server/app.js",
    ] {
        let refused = ask(to, path, "", "");
        assert!(
            status(&refused) == "403" && refused.ends_with("Bitte neu scannen"),
            "{refused}"
        );
    }
    // Was Seiten nur vorab lädt, verbraucht den Code nicht.
    let scan = format!("GET /{code}");
    assert_eq!(status(&ask(to, &format!("HEAD /{code}"), "", "")), "403");
    assert_eq!(
        status(&ask(to, &scan, "Sec-Purpose: prefetch\r\n", "")),
        "403"
    );
    assert!(!share.visited());

    let first = ask(to, &scan, "", "");
    let phone = cookie(&first);
    assert!(
        !first.contains(&format!("={code};")),
        "Der Code darf nicht weiter gelten."
    );
    assert!(share.visited());
    // Ein zweites Gerät mit demselben Code kommt zu spät, das erste darf noch einmal scannen.
    assert_eq!(status(&ask(to, &scan, "", "")), "403");
    assert_eq!(status(&ask(to, &scan, &phone, "")), "303");

    assert!(ask(to, "GET /", &phone, "").contains("Haushaltsbuch"));
    assert!(ask(to, "GET /api/entries", &phone, "").contains("Miete"));
    let own = format!("{phone}Origin: http://{to}\r\n");
    let added = ask(to, "POST /api/entries", &own, r#"{"title":"Vom Handy"}"#);
    assert_eq!(status(&added), "201", "{added}");
    assert!(ask(to, "GET /api/entries", &phone, "").contains("Vom Handy"));

    // Fremde Seiten dürfen im Browser des Handys nichts ändern und nicht mitlesen.
    let foreign = format!("{phone}Origin: http://boese.example\r\n");
    assert_eq!(
        status(&ask(to, "POST /api/entries", &foreign, r#"{"title":"x"}"#)),
        "403"
    );
    let rebound = format!("{phone}Host: boese.example\r\n");
    assert_eq!(status(&ask(to, "GET /api/entries", &rebound, "")), "421");

    // Die echten Einträge hat das alles nicht berührt.
    let real = rusqlite::Connection::open(root.join("data/app.sqlite")).unwrap();
    let titles: Vec<String> = real
        .prepare("SELECT title FROM entries")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(titles, ["Miete"]);
}

/// Unter Linux gehört der ganze Bereich 127.x zum eigenen Rechner, so lässt sich ein
/// zweites Gerät nachstellen, das im WLAN das Cookie mitgelesen hat.
#[cfg(target_os = "linux")]
#[test]
fn mitgelesenes_cookie_gilt_auf_keinem_anderen_geraet() {
    let (_dir, root) = project(StarterTemplate::WebData);
    let share = open(start(&root, false).unwrap());
    let (to, code) = parts(&share);
    let phone = cookie(&ask(to, &format!("GET /{code}"), "", ""));
    assert_eq!(status(&ask(to, "GET /", &phone, "")), "200");
    let mut other = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .build()
        .unwrap()
        .block_on(async {
            let socket = tokio::net::TcpSocket::new_v4().unwrap();
            socket.bind("127.0.0.2:0".parse().unwrap()).unwrap();
            socket.connect(to).await.unwrap().into_std().unwrap()
        });
    other.set_nonblocking(false).unwrap();
    write!(other, "GET / HTTP/1.1\r\nHost: {to}\r\n{phone}\r\n").unwrap();
    let mut text = String::new();
    other.read_to_string(&mut text).unwrap();
    assert_eq!(status(&text), "403");
}

#[test]
fn neuer_code_sperrt_das_alte_geraet_aus() {
    let (_dir, root) = project(StarterTemplate::WebData);
    let share = open(start(&root, false).unwrap());
    let (to, old) = parts(&share);
    let first = cookie(&ask(to, &format!("GET /{old}"), "", ""));
    ask(to, "POST /api/entries", &first, r#"{"title":"Bleibt"}"#);

    share.renew().unwrap();
    assert!(!share.visited());
    let (same, new) = parts(&share);
    assert!(same == to && new != old);
    assert_eq!(status(&ask(to, "GET /api/entries", &first, "")), "403");
    assert_eq!(status(&ask(to, &format!("GET /{old}"), "", "")), "403");
    let second = cookie(&ask(to, &format!("GET /{new}"), "", ""));
    // Das Produkt lief weiter, Eingaben bleiben also da.
    assert!(ask(to, "GET /api/entries", &second, "").contains("Bleibt"));
}

#[test]
fn schliessen_beendet_produkt_verbindungen_und_kopie() {
    let (_dir, root) = project(StarterTemplate::WebData);
    enter(&root, "Miete");
    let product = start(&root, true).unwrap();
    let (port, data) = (product.port(), product.data().unwrap());
    assert!(data.join("app.sqlite").is_file());
    let share = open(product);
    let (to, code) = parts(&share);
    let phone = cookie(&ask(to, &format!("GET /{code}"), "", ""));
    // Eine Anfrage, die noch läuft: Der Rest des Inhalts fehlt.
    let mut hanging = TcpStream::connect(to).unwrap();
    write!(
        hanging,
        "POST /api/entries HTTP/1.1\r\nHost: {to}\r\n{phone}Content-Length: 50\r\n\r\n{{"
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));

    drop(share);
    assert!(
        !data.exists(),
        "Die Kopie der Einträge bleibt nicht liegen."
    );
    hanging
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut rest = Vec::new();
    let ended = hanging.read_to_end(&mut rest);
    assert!(!matches!(&ended, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    assert!(!String::from_utf8_lossy(&rest).contains("201"));
    for address in [to, (Ipv4Addr::LOCALHOST, port).into()] {
        let gone = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            TcpStream::connect_timeout(&address, Duration::from_secs(1)).is_err()
        });
        assert!(gone, "{address}");
    }
}

#[test]
fn produkte_mit_konten_beginnen_immer_leer() {
    let (_dir, root) = project(StarterTemplate::WebLogin);
    fs::create_dir_all(root.join("data")).unwrap();
    fs::write(root.join("data/eigenes.txt"), "echt").unwrap();
    let product = start(&root, true).unwrap();
    assert!(product.accounts() && !product.copied());
    assert!(!product.data().unwrap().join("eigenes.txt").exists());
    let share = open(product);
    let (to, code) = parts(&share);
    let phone = cookie(&ask(to, &format!("GET /{code}"), "", ""));
    assert_eq!(status(&ask(to, "GET /api/entries", &phone, "")), "401");
    // Das erste Konto braucht keine Einladung, und das Produkt meldet das Handy an.
    let body = r#"{"name":"Mia","email":"mia@example.org","password":"nur-zum-ausprobieren-7"}"#;
    let made = ask(to, "POST /api/register", &phone, body);
    assert!(status(&made).starts_with('2'), "{made}");
    let session = made.split("set-cookie: ").nth(1).unwrap();
    let session = session.split(';').next().unwrap();
    assert!(!made.contains("Secure"));
    let signed = format!("{}; {session}\r\n", phone.trim());
    let list = ask(to, "GET /api/entries", &signed, "");
    assert_eq!(status(&list), "200", "{list}");
}

#[test]
fn ein_produkt_das_nicht_startet_wird_gemeldet() {
    let (_dir, root) = project(StarterTemplate::WebData);
    fs::write(root.join("server/app.js"), "throw new Error('kaputt');").unwrap();
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "y",
        ],
    ] {
        assert!(
            Command::new("git")
                .current_dir(&root)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    assert!(matches!(start(&root, false), Err(ProductError::Start)));
}
