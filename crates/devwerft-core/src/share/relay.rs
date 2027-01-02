//! Reicht eine schon geprüfte Anfrage an das Produkt auf diesem Rechner weiter. Das
//! Produkt antwortet nur unter `localhost`, deshalb bekommt es Namen und Herkunft so,
//! als säße das Handy hier. Ob die Herkunft stimmt, ist vorher zu prüfen.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use crate::trial::serve::Call;

const MAX_HEAD: u64 = 64 * 1024;
const MAX_BODY: u64 = 16 * 1024 * 1024;
/// Gelten nur für eine Strecke oder werden hier neu gesetzt.
const OWN: [&str; 14] = [
    "host",
    "connection",
    "keep-alive",
    "proxy-connection",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "expect",
    "content-length",
    "referer",
    "origin",
    "cookie",
];

/// `own` ist das Cookie dieser Freigabe. Es geht das Produkt nichts an.
/// `track` trägt den Backend-Stream in `Gate::streams` ein, damit `close()` ihn kappt.
pub(super) fn relay<G>(
    mut call: Call,
    to: SocketAddr,
    own: &str,
    track: impl FnOnce(&TcpStream) -> io::Result<G>,
) -> io::Result<()> {
    if call.header("transfer-encoding").is_some() || !call.target.starts_with('/') {
        return call.reply("400 Bad Request", &[], "text/plain", b"400");
    }
    let length = match call.header("content-length").map(str::parse::<u64>) {
        None => 0,
        Some(Ok(length)) if length <= MAX_BODY => length,
        Some(Ok(_)) => return call.reply("413 Payload Too Large", &[], "text/plain", b"413"),
        Some(Err(_)) => return call.reply("400 Bad Request", &[], "text/plain", b"400"),
    };
    let Ok(mut product) = TcpStream::connect_timeout(&to, Duration::from_secs(5)) else {
        return call.reply("502 Bad Gateway", &[], "text/plain", b"502");
    };
    product.set_read_timeout(Some(Duration::from_secs(30)))?;
    product.set_write_timeout(Some(Duration::from_secs(30)))?;
    let _backend = track(&product)?;
    product.write_all(head(&call, to.port(), own, length).as_bytes())?;

    // Die Grenze galt nur dem Kopf. Was davon schon gelesen ist, zählt mit.
    let ready = call.rest.buffer().len() as u64;
    call.rest.get_mut().set_limit(length.saturating_sub(ready));
    let mut open = length;
    let mut buffer = [0u8; 16 * 1024];
    while open > 0 {
        let most = open.min(buffer.len() as u64) as usize;
        let n = call.rest.read(&mut buffer[..most])?;
        if n == 0 {
            // Das Handy ist weg oder ausgesperrt. Halbes darf nicht als Ganzes gelten.
            return Ok(());
        }
        if product.write_all(&buffer[..n]).is_err() {
            // Lehnt das Produkt mittendrin ab, zählt seine Antwort und nicht der Abbruch.
            break;
        }
        open -= n as u64;
    }
    call.rest.get_mut().set_limit(MAX_HEAD);

    let mut answer = BufReader::new(product);
    let mut start = Vec::new();
    loop {
        let mut line = Vec::new();
        answer
            .by_ref()
            .take(MAX_HEAD)
            .read_until(b'\n', &mut line)?;
        if line.is_empty() || start.len() as u64 > MAX_HEAD {
            return call.reply("502 Bad Gateway", &[], "text/plain", b"502");
        }
        let end = line == b"\r\n" || line == b"\n";
        start.extend(relative(line, to.port()));
        if end {
            break;
        }
    }
    call.stream.write_all(&start)?;
    io::copy(&mut answer, &mut call.stream)?;
    call.finish()
}

fn head(call: &Call, port: u16, own: &str, length: u64) -> String {
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n",
        call.method, call.target
    );
    for (name, value) in &call.headers {
        if !OWN.contains(&name.to_ascii_lowercase().as_str()) {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if call.header("origin").is_some() {
        head.push_str(&format!("Origin: http://localhost:{port}\r\n"));
    }
    let cookies: Vec<&str> = call
        .cookie
        .split(';')
        .map(str::trim)
        .filter(|c| !c.is_empty() && *c != own)
        .collect();
    if !cookies.is_empty() {
        head.push_str(&format!("Cookie: {}\r\n", cookies.join("; ")));
    }
    if length > 0 || call.header("content-length").is_some() {
        head.push_str(&format!("Content-Length: {length}\r\n"));
    }
    head + "\r\n"
}

/// Leitet das Produkt auf sich selbst um, fände das Handy `localhost` nicht.
fn relative(line: Vec<u8>, port: u16) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(&line) else {
        return line;
    };
    let Some((name, value)) = text.split_once(':') else {
        return line;
    };
    if !name.eq_ignore_ascii_case("location") {
        return line;
    }
    let value = value.trim();
    [
        format!("http://localhost:{port}"),
        format!("http://127.0.0.1:{port}"),
    ]
    .iter()
    .find_map(|own| value.strip_prefix(own.as_str()))
    .filter(|rest| rest.is_empty() || rest.starts_with(['/', '?']))
    .map(|rest| {
        let slash = if rest.starts_with('/') { "" } else { "/" };
        format!("Location: {slash}{rest}\r\n").into_bytes()
    })
    .unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umleitungen_bleiben_am_handy_erreichbar() {
        let of = |text: &str| {
            String::from_utf8(relative(format!("{text}\r\n").into_bytes(), 3000)).unwrap()
        };
        assert_eq!(of("location: http://localhost:3000/a"), "Location: /a\r\n");
        assert_eq!(of("Location: http://127.0.0.1:3000"), "Location: /\r\n");
        for same in [
            "Location: /a",
            "Location: http://localhost:30001/a",
            "Location: https://example.org/",
            "X: http://localhost:3000/a",
        ] {
            assert_eq!(of(same), format!("{same}\r\n"));
        }
    }

    #[test]
    fn lehnt_zu_grosse_anfragen_mit_413_ab() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (server, _) = listener.accept().unwrap();
        write!(
            client,
            "POST /upload HTTP/1.1\r\nHost: localhost:{port}\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        )
        .unwrap();
        let target: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let worker = std::thread::spawn(move || {
            let call = Call::read(server).unwrap();
            let mut tracked = false;
            relay(call, target, "own=1", |_| {
                tracked = true;
                Ok(())
            })
            .unwrap();
            tracked
        });
        let mut response = String::new();
        client.read_to_string(&mut response).unwrap();
        drop(client);
        assert!(!worker.join().unwrap());
        assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    }

    #[test]
    fn setzt_read_timeout_und_erlaubt_kappen_des_backends() {
        let backend_listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let backend_addr = backend_listener.local_addr().unwrap();
        let backend_thread = std::thread::spawn(move || {
            let (mut stream, _) = backend_listener.accept().unwrap();
            let mut buf = [0u8; 256];
            let _ = stream.read(&mut buf);
            // Hält die Verbindung offen, bis das Relay sie kappt.
            std::thread::sleep(Duration::from_secs(2));
        });

        let front_listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let front_port = front_listener.local_addr().unwrap().port();
        let mut client = TcpStream::connect(("127.0.0.1", front_port)).unwrap();
        let (server, _) = front_listener.accept().unwrap();
        write!(
            client,
            "GET / HTTP/1.1\r\nHost: localhost:{front_port}\r\n\r\n"
        )
        .unwrap();
        let worker = std::thread::spawn(move || {
            let call = Call::read(server).unwrap();
            let mut timeouts = (None, None);
            relay(call, backend_addr, "own=1", |backend| {
                timeouts = (backend.read_timeout()?, backend.write_timeout()?);
                let copy = backend.try_clone()?;
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    let _ = copy.shutdown(std::net::Shutdown::Both);
                });
                Ok(())
            })
            .unwrap();
            timeouts
        });
        let mut response = Vec::new();
        let _ = client.read_to_end(&mut response);
        drop(client);
        let timeouts = worker.join().unwrap();
        assert_eq!(timeouts.0, Some(Duration::from_secs(30)));
        assert_eq!(timeouts.1, Some(Duration::from_secs(30)));
        let _ = backend_thread.join();
    }
}
