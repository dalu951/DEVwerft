//! Ein kleiner Webserver, der einen Ordner ausliefert, wie bei einem Anbieter.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct Web {
    address: SocketAddr,
    /// Anfragen, die nicht nur lesen.
    pub writes: Arc<Mutex<Vec<String>>>,
}

impl Web {
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }
}

/// Dateien mit „gesperrt“ im Namen gibt der Server nicht heraus.
pub fn serve(root: &Path) -> Web {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let web = Web {
        address: listener.local_addr().unwrap(),
        writes: Arc::default(),
    };
    let (root, writes) = (root.to_path_buf(), Arc::clone(&web.writes));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (root, writes) = (root.clone(), Arc::clone(&writes));
            std::thread::spawn(move || answer(stream, root, &writes));
        }
    });
    web
}

fn answer(mut stream: TcpStream, root: PathBuf, writes: &Mutex<Vec<String>>) {
    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
    let Some(Ok(first)) = lines.next() else {
        return;
    };
    // Bis zur Leerzeile lesen, sonst bricht die Antwort ab.
    for line in lines.map_while(Result::ok) {
        if line.is_empty() {
            break;
        }
    }
    let mut words = first.split(' ');
    let method = words.next().unwrap_or_default();
    let path = words.next().unwrap_or_default().split('?').next().unwrap();
    if method != "GET" && method != "HEAD" {
        writes.lock().unwrap().push(first.clone());
    }
    let path = path.trim_start_matches('/');
    let path = &if path.is_empty() || path.ends_with('/') {
        format!("{path}index.html")
    } else {
        path.to_string()
    };
    let (status, body) = match std::fs::read(root.join(path)) {
        _ if path.contains("gesperrt") => ("403 Forbidden", Vec::new()),
        Ok(body) => ("200 OK", body),
        Err(_) => ("404 Not Found", Vec::new()),
    };
    let kind = match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        _ => "application/octet-stream",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
}
