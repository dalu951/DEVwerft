//! Liefert einen Ordner mit einer fertigen Seite aus, nur an diesen Rechner
//! und nur lesend. So verhält sie sich wie online und nicht wie eine Datei.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MAX_HEAD: u64 = 64 * 1024;

pub(super) struct Server {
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
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let root = root.clone();
                std::thread::spawn(move || {
                    let _ = answer(stream, &root);
                });
            }
        });
        Ok(Self { address, stop })
    }

    pub fn url(&self) -> String {
        format!("http://localhost:{}/", self.address.port())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Weckt den wartenden Faden, damit er endet.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
    }
}

fn answer(mut stream: TcpStream, root: &Path) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?.take(MAX_HEAD));
    let mut first = String::new();
    reader.read_line(&mut first)?;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
    }
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let target = parts.next().unwrap_or_default();
    let (status, kind, body) = match (method, find(root, target)) {
        ("GET" | "HEAD", Some(file)) => ("200 OK", mime(&file), fs::read(file)?),
        ("GET" | "HEAD", None) => ("404 Not Found", "text/plain", b"404".to_vec()),
        _ => ("405 Method Not Allowed", "text/plain", b"405".to_vec()),
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    if method != "HEAD" {
        stream.write_all(&body)?;
    }
    // Erst auflegen, wenn die Gegenseite alles hat. Sonst bricht Windows die
    // Verbindung manchmal ab, und der Rest der Antwort geht verloren.
    stream.shutdown(Shutdown::Write)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    io::copy(&mut reader, &mut io::sink())?;
    Ok(())
}

/// Die Datei zu einer Adresse, nie außerhalb von `root` und nie Verborgenes.
fn find(root: &Path, target: &str) -> Option<PathBuf> {
    let path = decode(target.split(['?', '#']).next()?)?;
    let mut file = root.to_path_buf();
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
    (real.starts_with(root) && real.is_file()).then_some(real)
}

fn decode(text: &str) -> Option<String> {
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

    fn ask(server: &Server, line: &str) -> String {
        let mut stream = TcpStream::connect(server.address).unwrap();
        write!(stream, "{line} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        text
    }

    #[test]
    fn liefert_nur_die_seite_aus() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("seite");
        fs::create_dir_all(root.join("unter ordner")).unwrap();
        fs::write(root.join("index.html"), "<p>Hallo").unwrap();
        fs::write(root.join("unter ordner/a.js"), "1").unwrap();
        fs::write(root.join(".env"), "geheim").unwrap();
        fs::write(dir.path().join("fremd.txt"), "geheim").unwrap();
        let server = Server::start(&root).unwrap();
        let page = ask(&server, "GET /?a=1");
        assert!(page.starts_with("HTTP/1.1 200") && page.ends_with("<p>Hallo"));
        assert!(page.contains("text/html"));
        assert!(ask(&server, "GET /unter%20ordner/a.js").contains("text/javascript"));
        assert!(!ask(&server, "HEAD /").contains("Hallo"));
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
        assert!(ask(&server, "POST /").starts_with("HTTP/1.1 405"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("fremd.txt"), root.join("link.txt"))
                .unwrap();
            assert!(ask(&server, "GET /link.txt").starts_with("HTTP/1.1 404"));
        }
    }
}
