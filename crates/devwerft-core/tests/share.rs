//! Am eigenen Handy ansehen (ADR-0109): nur mit Code, nur diese Dateien, nur kurz.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use devwerft_core::care::SystemDirRunner;
use devwerft_core::publish::{Site, prepare};
use devwerft_core::share::{Content, Share};

const LONG: Duration = Duration::from_secs(60);

fn site() -> Arc<Site> {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in [
        (
            "index.html",
            "<title>Gießplan</title><script src=app.js></script>",
        ),
        ("app.js", "1"),
        ("unter/index.html", "<p>Unten"),
        ("README.md", "nur für mich"),
        ("AGENTS.md", "nur für mich"),
    ] {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    git(dir.path(), &["init", "-q"]);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-qm", "x"]);
    Arc::new(
        prepare(dir.path(), "HEAD", &SystemDirRunner)
            .unwrap()
            .unwrap(),
    )
}

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap();
    assert!(done.success());
}

fn open(
    limit: Duration,
    changed: impl Fn() + Send + Sync + 'static,
) -> (Share, SocketAddr, String) {
    let share = Share::open(
        Content::Page(site()),
        Ipv4Addr::LOCALHOST,
        limit,
        "Bitte neu scannen".into(),
        changed,
    )
    .unwrap();
    let url = share.url();
    let (address, code) = url
        .strip_prefix("http://")
        .unwrap()
        .split_once('/')
        .unwrap();
    let parts = (address.parse().unwrap(), code.to_string());
    (share, parts.0, parts.1)
}

fn ask(to: SocketAddr, path: &str, headers: &str) -> String {
    let mut stream = TcpStream::connect(to).unwrap();
    let host = if headers.contains("Host:") {
        String::new()
    } else {
        format!("Host: {to}\r\n")
    };
    write!(stream, "GET {path} HTTP/1.1\r\n{host}{headers}\r\n").unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    text
}

/// Scannt den Code und gibt die Kopfzeile zurück, die das Handy danach mitschickt.
fn scan(to: SocketAddr, code: &str) -> String {
    let answer = ask(to, &format!("/{code}"), "");
    assert!(
        answer.starts_with("HTTP/1.1 303") && answer.contains("Location: /\r\n"),
        "{answer}"
    );
    let cookie = answer
        .split("Set-Cookie: ")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    assert!(answer.contains("HttpOnly"));
    format!("Cookie: anderes=1; {cookie}\r\n")
}

#[test]
fn nur_mit_code_und_nur_die_seite() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&calls);
    let (share, to, code) = open(LONG, move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(code.len(), 32);
    for path in ["/", "/app.js", "/0123456789abcdef0123456789abcdef"] {
        let refused = ask(to, path, "");
        assert!(refused.starts_with("HTTP/1.1 403") && refused.ends_with("Bitte neu scannen"));
    }
    assert!(
        ask(
            to,
            "/",
            &format!("Cookie: devwerft-{}=falsch\r\n", to.port())
        )
        .starts_with("HTTP/1.1 403")
    );
    assert!(!share.visited());

    let cookie = scan(to, &code);
    assert!(share.visited());
    scan(to, &code);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(ask(to, "/", &cookie).contains("Gießplan"));
    assert!(ask(to, "/app.js", &cookie).ends_with("\r\n\r\n1"));
    assert!(ask(to, "/unter/", &cookie).ends_with("Unten"));
    assert!(ask(to, "/app-manifest.json", &cookie).starts_with("HTTP/1.1 200"));
    for hidden in ["/README.md", "/AGENTS.md", "/.git/config", "/../x"] {
        assert!(
            ask(to, hidden, &cookie).starts_with("HTTP/1.1 404"),
            "{hidden}"
        );
    }
    // Eine fremde Seite, deren Name auf diesen Rechner zeigt.
    assert!(ask(to, "/", &format!("Host: boese.example\r\n{cookie}")).starts_with("HTTP/1.1 421"));
}

#[test]
fn jede_freigabe_hat_einen_eigenen_code() {
    let (_a, first, old) = open(LONG, || {});
    let (_b, second, new) = open(LONG, || {});
    assert_ne!(old, new);
    let cookie = scan(first, &old);
    assert!(ask(second, "/", &cookie).starts_with("HTTP/1.1 403"));
}

fn unreachable(to: SocketAddr) -> bool {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(10) {
        if TcpStream::connect_timeout(&to, Duration::from_secs(1)).is_err() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn nach_ablauf_ist_schluss() {
    let ended = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&ended);
    let (share, to, code) = open(Duration::from_secs(2), move || {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let cookie = scan(to, &code);
    assert!(ask(to, "/", &cookie).starts_with("HTTP/1.1 200"));
    assert!(share.is_open());
    assert!(unreachable(to));
    assert!(!share.is_open());
    std::thread::sleep(Duration::from_millis(200));
    // Einmal für den Besuch, einmal für das Ende.
    assert_eq!(ended.load(Ordering::Relaxed), 2);
}

#[test]
fn beenden_schliesst_sofort() {
    let (share, to, code) = open(LONG, || {});
    scan(to, &code);
    drop(share);
    assert!(unreachable(to));
}
