//! Nachgebautes Ollama mit Verzeichnis und Download der Laufzeit. Gespräche
//! gehen an den nachgebauten Modell-Server weiter.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

#[derive(Default)]
pub struct State {
    pub version: String,
    pub models: Vec<String>,
    /// Größe, die das Verzeichnis nennt.
    pub size: u64,
    pub archive: Vec<u8>,
    /// So viele Byte liefert der nächste Download, dann bricht er ab.
    pub cut: Option<usize>,
    /// Der Download bleibt nach den ersten Byte stehen.
    pub stall: bool,
    /// Fehler, mit dem das Laden des Modells endet.
    pub pull_error: Option<String>,
    /// Alle Aufrufe als `METHODE /pfad`, beim Download mit dem Bereich.
    pub calls: Vec<String>,
    pub created: Vec<Value>,
}

pub struct OllamaServer {
    pub port: u16,
    pub address: String,
    pub state: Arc<Mutex<State>>,
}

impl OllamaServer {
    /// `chat`: Adresse des Modell-Servers.
    pub fn start(chat: &str, state: State) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(state));
        let (shared, chat) = (Arc::clone(&state), chat.replace("http://", ""));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (shared, chat) = (Arc::clone(&shared), chat.clone());
                std::thread::spawn(move || {
                    let _ = serve(stream, &shared, &chat);
                });
            }
        });
        Self {
            port,
            address: format!("http://127.0.0.1:{port}"),
            state,
        }
    }

    pub fn calls(&self, path: &str) -> usize {
        let state = self.state.lock().unwrap();
        state.calls.iter().filter(|c| c.contains(path)).count()
    }
}

fn serve(mut out: TcpStream, state: &Mutex<State>, chat: &str) -> std::io::Result<()> {
    let mut reader = BufReader::new(out.try_clone()?);
    let mut head = String::new();
    let (mut length, mut from) = (0, 0);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let lower = line.trim().to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        if let Some(value) = lower.strip_prefix("range: bytes=") {
            from = value.trim_end_matches('-').parse().unwrap_or(0);
        }
        head.push_str(&line);
        if lower.is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let mut words = head.split_whitespace();
    let (method, path) = (
        words.next().unwrap_or_default().to_string(),
        words.next().unwrap_or_default().to_string(),
    );
    let order: Value = serde_json::from_slice(&body).unwrap_or_default();
    if path.starts_with("/v1/") {
        let mut inner = TcpStream::connect(chat)?;
        inner.write_all(head.as_bytes())?;
        inner.write_all(&body)?;
        std::io::copy(&mut inner, &mut out)?;
        return Ok(());
    }

    let mut state = state.lock().unwrap();
    state.calls.push(format!("{method} {path} ab {from}"));
    let name = order["model"].as_str().unwrap_or_default().to_string();
    let lines = |lines: &[Value]| {
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    let (status, text) = match path.as_str() {
        "/api/version" => (200, json!({ "version": state.version }).to_string()),
        "/api/tags" => {
            let models: Vec<_> = state.models.iter().map(|m| json!({ "name": m })).collect();
            (200, json!({ "models": models }).to_string())
        }
        "/api/ps" => (
            200,
            json!({ "models": [{ "name": state.models.last(), "context_length": 65_536 }] })
                .to_string(),
        ),
        "/api/pull" => match state.pull_error.take() {
            Some(error) => (
                200,
                lines(&[json!({ "status": "pulling" }), json!({ "error": error })]),
            ),
            None => {
                state.models.push(name);
                (
                    200,
                    lines(&[
                        json!({ "status": "pulling manifest" }),
                        json!({ "digest": "a", "total": 60, "completed": 30 }),
                        json!({ "digest": "b", "total": 40, "completed": 40 }),
                        json!({ "digest": "a", "total": 60, "completed": 60 }),
                        json!({ "status": "verifying sha256 digest" }),
                        json!({ "status": "success" }),
                    ]),
                )
            }
        },
        "/api/create" => {
            state.models.push(name);
            state.created.push(order);
            (200, lines(&[json!({ "status": "success" })]))
        }
        "/api/delete" => {
            state.models.retain(|m| *m != name);
            (200, String::new())
        }
        "/laufzeit.tgz" => {
            let archive = state.archive.clone();
            let cut = state.cut.take();
            let stall = state.stall;
            drop(state);
            if from >= archive.len() {
                return write!(
                    out,
                    "HTTP/1.1 416 Zu weit\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
            }
            let rest = &archive[from..];
            let end = archive.len() - 1;
            write!(
                out,
                "HTTP/1.1 206 Teil\r\nContent-Range: bytes {from}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                archive.len(),
                rest.len()
            )?;
            if stall {
                out.write_all(&rest[..10])?;
                std::thread::sleep(Duration::from_secs(30));
            }
            return out.write_all(&rest[..cut.unwrap_or(rest.len())]);
        }
        path if path.contains("/manifests/") => (
            200,
            json!({ "layers": [{ "size": state.size - 1 }, { "size": 1 }] }).to_string(),
        ),
        _ => (404, "{}".into()),
    };
    write!(
        out,
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
}
