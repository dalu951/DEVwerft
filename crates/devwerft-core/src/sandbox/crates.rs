//! Rust-Pakete für abgeschottete Programme unter Windows (ADR-0090). Windows
//! verweigert ihnen seine eigene Verschlüsselung, und Cargo kennt dort keine
//! andere. Die App holt deshalb Verzeichnis und Pakete von crates.io und reicht
//! sie auf diesem Rechner unverändert weiter. Cargo prüft jedes Paket weiter
//! gegen die Prüfsumme aus dem Verzeichnis und der Sperrdatei.

use std::io::{self, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use super::net::read_head;

const INDEX: &str = "https://index.crates.io";
const FILES: &str = "https://static.crates.io";
/// Cargo legt je Adresse einen eigenen Zwischenspeicher an, deshalb möglichst
/// immer derselbe Anschluss.
const PORT: u16 = 47_821;
const LIMIT: Duration = Duration::from_secs(120);
const MAX_HEAD: u64 = 16 * 1024;
const MAX_OPEN: usize = 64;

/// Zählt eine laufende Verbindung und gibt den Platz auch bei Abbruch frei.
struct OpenSlot(Arc<AtomicUsize>);

impl OpenSlot {
    fn take(open: &Arc<AtomicUsize>) -> Option<Self> {
        let mut count = open.load(Ordering::Acquire);
        loop {
            if count >= MAX_OPEN {
                return None;
            }
            match open.compare_exchange_weak(count, count + 1, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return Some(Self(Arc::clone(open))),
                Err(actual) => count = actual,
            }
        }
    }
}

impl Drop for OpenSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Trägt den Umweg in `cargo_home` ein, das nur Agenten benutzen.
pub(super) fn offer(cargo_home: &Path) -> io::Result<()> {
    static RUNNING: OnceLock<Option<u16>> = OnceLock::new();
    let Some(port) = *RUNNING.get_or_init(|| serve(PORT, INDEX, FILES).ok()) else {
        return Err(io::Error::other("Kein Anschluss frei."));
    };
    let text = config(port);
    let file = cargo_home.join("config.toml");
    if std::fs::read_to_string(&file).is_ok_and(|known| known == text) {
        return Ok(());
    }
    std::fs::create_dir_all(cargo_home)?;
    crate::storage::write_atomic(&file, text.as_bytes())
}

fn config(port: u16) -> String {
    format!(
        "# Von DEVwerft, wird bei jedem Start erneuert.\n\
         [source.crates-io]\nreplace-with = \"devwerft\"\n\n\
         [source.devwerft]\nregistry = \"sparse+http://127.0.0.1:{port}/index/\"\n"
    )
}

fn serve(port: u16, index: &'static str, files: &'static str) -> io::Result<u16> {
    let listener =
        TcpListener::bind(("127.0.0.1", port)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)))?;
    let port = listener.local_addr()?.port();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(LIMIT))
        .user_agent("devwerft")
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let open = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let Some(slot) = OpenSlot::take(&open) else {
                let _ = client.shutdown(Shutdown::Both);
                continue;
            };
            let agent = agent.clone();
            // Bricht Cargo ab, ist das kein Fehler der App.
            std::thread::spawn(move || {
                let _slot = slot;
                let _ = answer(&client, &agent, port, index, files);
            });
        }
    });
    Ok(port)
}

fn answer(
    client: &TcpStream,
    agent: &ureq::Agent,
    port: u16,
    index: &str,
    files: &str,
) -> io::Result<()> {
    client.set_read_timeout(Some(LIMIT))?;
    client.set_write_timeout(Some(LIMIT))?;
    let head = read_head(&mut BufReader::new(client.take(MAX_HEAD)))?;
    let head = String::from_utf8_lossy(&head);
    let path = head
        .strip_prefix("GET ")
        .and_then(|rest| rest.split(' ').next())
        .filter(|path| is_plain(path))
        .unwrap_or_default();
    if path == "/index/config.json" {
        let text = format!(
            r#"{{"dl":"http://127.0.0.1:{port}/crates/{{crate}}/{{crate}}-{{version}}.crate"}}"#
        );
        return reply(client, 200, "", &mut text.as_bytes());
    }
    let url = if let Some(name) = path.strip_prefix("/index/") {
        format!("{index}/{name}")
    } else if path.starts_with("/crates/") {
        format!("{files}{path}")
    } else {
        return reply(client, 404, "", &mut io::empty());
    };
    let mut request = agent.get(url);
    for line in head.lines().skip(1) {
        if let Some((name, value)) = line.split_once(':')
            && (name.eq_ignore_ascii_case("if-none-match")
                || name.eq_ignore_ascii_case("if-modified-since"))
        {
            request = request.header(name, value.trim());
        }
    }
    let mut response = match request.call() {
        Ok(response) => response,
        // Cargo versucht es danach von selbst noch einmal.
        Err(err) => return reply(client, 502, "", &mut err.to_string().as_bytes()),
    };
    let mut extra = String::new();
    for name in ["etag", "last-modified"] {
        if let Some(value) = response.headers().get(name).and_then(|v| v.to_str().ok()) {
            extra.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    let code = response.status().as_u16();
    reply(client, code, &extra, &mut response.body_mut().as_reader())
}

/// Nur Pfade, wie sie im Verzeichnis und bei Paketen vorkommen.
fn is_plain(path: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '/');
    path.chars().all(fits) && !path.contains("..")
}

/// In Stücken: So merkt Cargo, wenn unterwegs etwas abreißt.
fn reply(mut client: &TcpStream, code: u16, extra: &str, body: &mut dyn Read) -> io::Result<()> {
    write!(client, "HTTP/1.1 {code} -\r\nConnection: close\r\n{extra}")?;
    if code == 304 {
        client.write_all(b"\r\n")?;
        return client.shutdown(Shutdown::Write);
    }
    client.write_all(b"Transfer-Encoding: chunked\r\n\r\n")?;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let n = body.read(&mut buffer)?;
        write!(client, "{n:x}\r\n")?;
        client.write_all(&buffer[..n])?;
        client.write_all(b"\r\n")?;
        if n == 0 {
            return client.shutdown(Shutdown::Write);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Antwortet mit dem Kopf der Anfrage, auf bekannte Fassungen mit 304.
    fn upstream() -> &'static str {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut client in listener.incoming().flatten() {
                let mut reader = BufReader::new(client.try_clone().unwrap());
                let head = String::from_utf8(read_head(&mut reader).unwrap()).unwrap();
                let known = head.to_lowercase().contains("if-none-match: \"alt\"");
                let (code, body) = if known {
                    (304, "")
                } else {
                    (200, head.lines().next().unwrap())
                };
                let _ = write!(
                    client,
                    "HTTP/1.1 {code} x\r\nETag: \"neu\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Box::leak(format!("http://127.0.0.1:{port}").into_boxed_str())
    }

    fn ask(port: u16, path: &str, extra: &str) -> String {
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(client, "GET {path} HTTP/1.1\r\nHost: x\r\n{extra}\r\n").unwrap();
        let mut out = String::new();
        client.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn reicht_verzeichnis_und_pakete_weiter() {
        let up = upstream();
        let port = serve(0, up, up).unwrap();
        let out = ask(port, "/index/config.json", "");
        assert!(out.contains(&format!("127.0.0.1:{port}/crates/{{crate}}")));
        let out = ask(port, "/index/se/rd/serde", "");
        assert!(out.starts_with("HTTP/1.1 200") && out.contains("GET /se/rd/serde "));
        assert!(out.contains("etag: \"neu\"") && out.ends_with("\r\n0\r\n\r\n"));
        let out = ask(port, "/index/se/rd/serde", "If-None-Match: \"alt\"\r\n");
        assert!(out.starts_with("HTTP/1.1 304"), "{out}");
        let out = ask(port, "/crates/a/a-1.0.0+x.crate", "");
        assert!(out.contains("GET /crates/a/a-1.0.0+x.crate "), "{out}");
        for bad in ["/andere", "/index/../x", "/index/a?b", "http://x/index/"] {
            assert!(ask(port, bad, "").starts_with("HTTP/1.1 404"), "{bad}");
        }
    }

    #[test]
    fn traegt_den_umweg_ein_und_erneuert_ihn() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("cargo");
        offer(&home).unwrap();
        let file = home.join("config.toml");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("sparse+http://127.0.0.1:"), "{text}");
        std::fs::write(&file, "verändert").unwrap();
        offer(&home).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }

    #[test]
    fn begrenzt_gleichzeitige_verbindungen_und_gibt_sie_frei() {
        let open = Arc::new(AtomicUsize::new(0));
        let mut slots = Vec::new();
        for _ in 0..MAX_OPEN {
            slots.push(OpenSlot::take(&open).expect("Platz frei"));
        }
        assert!(OpenSlot::take(&open).is_none());
        assert_eq!(open.load(Ordering::Acquire), MAX_OPEN);
        drop(slots.pop());
        assert_eq!(open.load(Ordering::Acquire), MAX_OPEN - 1);
        assert!(OpenSlot::take(&open).is_some());
        drop(slots);
        assert_eq!(open.load(Ordering::Acquire), 0);
    }

    #[test]
    fn setzt_schreib_zeitlimit_auf_der_verbindung() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (server, _) = listener.accept().unwrap();
        write!(client, "GET /index/config.json HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
        answer(
            &server,
            &agent,
            port,
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
        )
        .unwrap();
        assert_eq!(server.read_timeout().unwrap(), Some(LIMIT));
        assert_eq!(server.write_timeout().unwrap(), Some(LIMIT));
    }
}
