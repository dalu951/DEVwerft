//! Liefert einen Ordner mit einer fertigen Seite aus, nur an diesen Rechner
//! und nur lesend. So verhält sie sich wie online und nicht wie eine Datei.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

const MAX_HEAD: u64 = 64 * 1024;
const MAX_OPEN: usize = 64;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

struct OpenGuard(Arc<AtomicUsize>);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) struct Server {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let open = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                if open.fetch_add(1, Ordering::Relaxed) >= MAX_OPEN {
                    open.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let guard = OpenGuard(Arc::clone(&open));
                let root = root.clone();
                std::thread::spawn(move || {
                    let _guard = guard;
                    let _ = answer(stream, &root);
                });
            }
        });
        Ok(Self { address, stop })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    pub fn url(&self) -> String {
        format!("http://localhost:{}/", self.port())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Weckt den wartenden Faden, damit er endet.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
    }
}

fn is_loopback_authority(host: &str) -> bool {
    let host = host.trim();
    if host.is_empty()
        || host.contains(['@', '/', '\\', '?', '#'])
        || host.chars().any(char::is_whitespace)
    {
        return false;
    }
    let name = if let Some(rest) = host.strip_prefix('[') {
        let Some((addr, after)) = rest.split_once(']') else {
            return false;
        };
        if !after.is_empty()
            && after
                .strip_prefix(':')
                .is_none_or(|port| port.parse::<u16>().is_err())
        {
            return false;
        }
        addr
    } else if let Some((addr, port)) = host.split_once(':') {
        if port.contains(':') || port.parse::<u16>().is_err() {
            return false;
        }
        addr
    } else {
        host
    };
    crate::url::is_loopback_host(name)
}

fn answer(stream: TcpStream, root: &Path) -> io::Result<()> {
    let call = Call::read(stream)?;
    let host_count = call
        .headers
        .iter()
        .filter(|(n, _)| n.eq_ignore_ascii_case("host"))
        .count();
    if host_count != 1 || !is_loopback_authority(&call.host) {
        return call.reply("421 Misdirected Request", &[], "text/plain", b"421");
    }
    let file = find(root, &call.target);
    call.file(file.as_deref())
}

/// Eine Anfrage mit den wenigen Kopfzeilen, die hier zählen.
pub(crate) struct Call {
    pub stream: TcpStream,
    pub rest: BufReader<io::Take<TcpStream>>,
    pub method: String,
    pub target: String,
    pub host: String,
    pub cookie: String,
    range: String,
    /// Alle Kopfzeilen in ihrer Reihenfolge.
    pub headers: Vec<(String, String)>,
}

impl Call {
    pub fn read(stream: TcpStream) -> io::Result<Self> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut rest = BufReader::new(stream.try_clone()?.take(MAX_HEAD));
        let mut first = String::new();
        rest.read_line(&mut first)?;
        let mut parts = first.split_whitespace().map(str::to_string);
        let mut call = Self {
            stream,
            method: parts.next().unwrap_or_default(),
            target: parts.next().unwrap_or_default(),
            host: String::new(),
            cookie: String::new(),
            range: String::new(),
            headers: Vec::new(),
            rest,
        };
        loop {
            let mut line = String::new();
            if call.rest.read_line(&mut line)? == 0 || line.trim().is_empty() {
                return Ok(call);
            }
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim().to_string();
            call.headers.push((name.to_string(), value.clone()));
            match name.to_ascii_lowercase().as_str() {
                "host" => call.host = value,
                "cookie" => call.cookie = value,
                "range" => call.range = value,
                _ => {}
            }
        }
    }

    /// Antwortet mit einer Datei oder sagt, dass es sie nicht gibt.
    pub fn file(self, file: Option<&Path>) -> io::Result<()> {
        if !["GET", "HEAD"].contains(&self.method.as_str()) {
            return self.reply("405 Method Not Allowed", &[], "text/plain", b"405");
        }
        let Some(file) = file else {
            return self.reply("404 Not Found", &[], "text/plain", b"404");
        };
        let opened = fs::File::open(file)?;
        let meta = opened.metadata()?;
        if !meta.is_file() {
            return self.reply("404 Not Found", &[], "text/plain", b"404");
        }
        if meta.len() > MAX_FILE_BYTES {
            return self.reply("413 Payload Too Large", &[], "text/plain", b"413");
        }
        let mut body = Vec::new();
        opened
            .take(MAX_FILE_BYTES.saturating_add(1))
            .read_to_end(&mut body)?;
        if body.len() as u64 > MAX_FILE_BYTES {
            return self.reply("413 Payload Too Large", &[], "text/plain", b"413");
        }
        // Safari spielt Töne und Filme nur ab, wenn es sie in Stücken bekommt.
        match part(&self.range, body.len()) {
            Some((from, to)) => {
                let range = format!("bytes {from}-{to}/{}", body.len());
                let headers = [("Content-Range", range.as_str())];
                self.reply(
                    "206 Partial Content",
                    &headers,
                    mime(file),
                    &body[from..=to],
                )
            }
            None => self.reply("200 OK", &[("Accept-Ranges", "bytes")], mime(file), &body),
        }
    }

    pub fn reply(
        mut self,
        status: &str,
        headers: &[(&str, &str)],
        kind: &str,
        body: &[u8],
    ) -> io::Result<()> {
        let extra: String = headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}\r\n"))
            .collect();
        write!(
            self.stream,
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{extra}\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        if self.method != "HEAD" {
            self.stream.write_all(body)?;
        }
        self.finish()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Legt nach der Antwort auf.
    pub fn finish(mut self) -> io::Result<()> {
        // Erst auflegen, wenn die Gegenseite alles hat. Sonst bricht Windows die
        // Verbindung manchmal ab, und der Rest der Antwort geht verloren.
        self.stream.shutdown(Shutdown::Write)?;
        self.stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        io::copy(&mut self.rest, &mut io::sink())?;
        Ok(())
    }
}

/// Das verlangte Stück einer Datei, erstes und letztes Byte. Alles andere als ein
/// einzelnes gültiges Stück bekommt die ganze Datei.
fn part(range: &str, size: usize) -> Option<(usize, usize)> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (from, to) = match (from, to) {
        ("", count) => (size.saturating_sub(count.parse().ok()?), last),
        (from, "") => (from.parse().ok()?, last),
        (from, to) => (from.parse().ok()?, to.parse::<usize>().ok()?.min(last)),
    };
    (from <= to).then_some((from, to))
}

/// Die Datei zu einer Adresse, nie außerhalb von `root` und nie Verborgenes.
pub(crate) fn find(root: &Path, target: &str) -> Option<PathBuf> {
    // Der Ordner kann über einen Link erreicht werden, unter macOS etwa jeder temporäre.
    let root = root.canonicalize().ok()?;
    let path = decode(target.split(['?', '#']).next()?)?;
    let mut file = root.clone();
    for part in path.split('/').filter(|p| !p.is_empty()) {
        if part.contains(['\\', ':', '\0']) || part.starts_with('.') && part != ".well-known" {
            return None;
        }
        file.push(part);
    }
    if file.is_dir() {
        file.push("index.html");
    }
    let real = file.canonicalize().ok()?;
    let rel = real.strip_prefix(&root).ok()?;
    if rel.components().any(|c| {
        let name = c.as_os_str().to_string_lossy();
        name.starts_with('.') && name != ".well-known"
    }) {
        return None;
    }
    real.is_file().then_some(real)
}

pub(crate) fn decode(text: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = [bytes.next()?, bytes.next()?];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

fn mime(file: &Path) -> &'static str {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "txt" | "md" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask_with_host(server: &Server, line: &str, host: &str) -> String {
        let mut stream = TcpStream::connect(server.address).unwrap();
        write!(stream, "{line} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    fn ask(server: &Server, line: &str) -> String {
        ask_with_host(server, line, &format!("localhost:{}", server.port()))
    }

    #[test]
    fn stuecke_einer_datei() {
        for (range, expected) in [
            ("bytes=0-1", Some((0, 1))),
            ("bytes=2-", Some((2, 9))),
            ("bytes=-3", Some((7, 9))),
            ("bytes=5-99", Some((5, 9))),
            ("bytes=10-", None),
            ("bytes=3-1", None),
            ("bytes=0-1,4-5", None),
            ("bytes=-0", None),
            ("", None),
        ] {
            assert_eq!(part(range, 10), expected, "{range}");
        }
        assert_eq!(part("bytes=0-0", 0), None);
    }

    #[test]
    fn prueft_loopback_host() {
        for good in [
            "localhost",
            "localhost:3000",
            "127.0.0.1:8080",
            "[::1]",
            "[::1]:8080",
            "app.localhost:9000",
        ] {
            assert!(is_loopback_authority(good), "{good}");
        }
        for bad in [
            "",
            "x",
            "evil.example",
            "localhost.evil.example",
            "localhost@evil.example",
            "127.0.0.1:notaport",
            "127.0.0.1:1:2",
        ] {
            assert!(!is_loopback_authority(bad), "{bad}");
        }
    }

    #[test]
    fn liefert_nur_die_seite_aus() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("seite");
        fs::create_dir_all(root.join("unter ordner")).unwrap();
        fs::create_dir_all(root.join(".well-known")).unwrap();
        fs::write(root.join("index.html"), "<p>Hallo").unwrap();
        fs::write(root.join("unter ordner/a.js"), "1").unwrap();
        fs::write(root.join(".env"), "geheim").unwrap();
        fs::write(root.join(".well-known/info.txt"), "ok").unwrap();
        fs::write(dir.path().join("fremd.txt"), "geheim").unwrap();
        let server = Server::start(&root).unwrap();
        let page = ask(&server, "GET /?a=1");
        assert!(page.starts_with("HTTP/1.1 200") && page.ends_with("<p>Hallo"));
        assert!(page.contains("text/html"));
        assert!(ask(&server, "GET /unter%20ordner/a.js").contains("text/javascript"));
        assert!(ask(&server, "GET /.well-known/info.txt").starts_with("HTTP/1.1 200"));
        assert!(!ask(&server, "HEAD /").contains("Hallo"));
        for bad_host in ["evil.example", "localhost.evil.example", ""] {
            let text = ask_with_host(&server, "GET /", bad_host);
            assert!(text.starts_with("HTTP/1.1 421"), "{bad_host}: {text}");
        }
        let mut dup = TcpStream::connect(server.address).unwrap();
        write!(
            dup,
            "GET / HTTP/1.1\r\nHost: localhost:{}\r\nHost: evil.example\r\n\r\n",
            server.port()
        )
        .unwrap();
        let mut dup_text = String::new();
        dup.read_to_string(&mut dup_text).unwrap();
        assert!(dup_text.starts_with("HTTP/1.1 421"), "{dup_text}");
        for bad in [
            "/.env",
            "/../fremd.txt",
            "/%2e%2e/fremd.txt",
            "/fehlt",
            "/%zz",
        ] {
            let text = ask(&server, &format!("GET {bad}"));
            assert!(text.starts_with("HTTP/1.1 404"), "{bad}: {text}");
        }
        let some = ask(&server, "GET / HTTP/1.1\r\nRange: bytes=3-4\r\nX: y");
        assert!(some.starts_with("HTTP/1.1 206") && some.ends_with("\r\n\r\nHa"));
        assert!(some.contains("Content-Range: bytes 3-4/8"));
        assert!(ask(&server, "POST /").starts_with("HTTP/1.1 405"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("fremd.txt"), root.join("link.txt"))
                .unwrap();
            assert!(ask(&server, "GET /link.txt").starts_with("HTTP/1.1 404"));
            std::os::unix::fs::symlink(root.join(".env"), root.join("env.txt")).unwrap();
            assert!(ask(&server, "GET /env.txt").starts_with("HTTP/1.1 404"));
            let linked = dir.path().join("verlinkt");
            std::os::unix::fs::symlink(&root, &linked).unwrap();
            assert!(find(&linked, "/").is_some());
            assert!(find(&linked, "/link.txt").is_none());
            assert!(find(&linked, "/env.txt").is_none());
        }
    }
}
