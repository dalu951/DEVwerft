//! Findet in der Ausgabe eines Dev-Servers die lokale Adresse, unter der er
//! erreichbar ist (z. B. `Local: http://localhost:5173/`).

use std::sync::LazyLock;

use regex::Regex;

static ANSI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)").unwrap()
});
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"https?://(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{2,5})(/[^\s'\x22)>\]]*)?",
    )
    .unwrap()
});
static PORT_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(listening|running|serving|started|available)\b[^\n]*?\bport\s*:?\s*(\d{2,5})\b",
    )
    .unwrap()
});

/// Sammelt Ausgabe zeilenweise und meldet die erste lokale Adresse.
#[derive(Debug, Default)]
pub struct PortWatcher {
    pending: String,
    found: Option<String>,
}

impl PortWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Nimmt ein Stück Ausgabe auf. Gibt die Adresse zurück, sobald sie zum
    /// ersten Mal erkannt wird.
    pub fn feed(&mut self, chunk: &str) -> Option<String> {
        if self.found.is_some() {
            return None;
        }
        self.pending.push_str(chunk);
        while let Some(end) = self.pending.find(['\n', '\r']) {
            let line: String = self.pending.drain(..=end).collect();
            if let Some(url) = scan(&line) {
                self.found = Some(url.clone());
                self.pending.clear();
                return Some(url);
            }
        }
        // Sehr lange Zeilen ohne Umbruch nicht endlos sammeln.
        if self.pending.len() > 8192 {
            let mut at = self.pending.len() - 1024;
            while !self.pending.is_char_boundary(at) {
                at += 1;
            }
            let keep = self.pending.split_off(at);
            self.pending = keep;
        }
        None
    }

    pub fn found(&self) -> Option<&str> {
        self.found.as_deref()
    }
}

fn scan(line: &str) -> Option<String> {
    let clean = ANSI.replace_all(line, "");
    if let Some(caps) = URL.captures(&clean) {
        let port = &caps[2];
        let path = caps.get(3).map(|m| m.as_str()).unwrap_or("/");
        return valid_port(port).then(|| format!("http://localhost:{port}{path}"));
    }
    let caps = PORT_TEXT.captures(&clean)?;
    let port = &caps[2];
    valid_port(port).then(|| format!("http://localhost:{port}/"))
}

fn valid_port(port: &str) -> bool {
    port.parse::<u16>().is_ok_and(|p| p >= 80)
}

/// Nur Adressen auf dem eigenen Rechner dürfen in Vorschau und Browser.
pub fn is_local_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let Some((name, port)) = host.rsplit_once(':') else {
        return false;
    };
    matches!(name, "localhost" | "127.0.0.1" | "[::1]") && port.parse::<u16>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_vite_address_with_colors() {
        let mut w = PortWatcher::new();
        assert_eq!(
            w.feed("\x1b[32m  VITE v8.0.0\x1b[39m  ready in 300 ms\n"),
            None
        );
        let url = w.feed(
            "  ➜  \x1b[1mLocal\x1b[22m:   \x1b[36mhttp://localhost:\x1b[1m5173\x1b[22m/\x1b[39m\n",
        );
        assert_eq!(url.as_deref(), Some("http://localhost:5173/"));
        assert_eq!(w.found(), Some("http://localhost:5173/"));
        // Danach meldet er nichts mehr.
        assert_eq!(w.feed("http://localhost:9999/\n"), None);
    }

    #[test]
    fn joins_lines_split_over_chunks() {
        let mut w = PortWatcher::new();
        assert_eq!(w.feed("Server läuft auf http://127.0.0"), None);
        assert_eq!(
            w.feed(".1:8080/app\r\n").as_deref(),
            Some("http://localhost:8080/app")
        );
    }

    #[test]
    fn understands_listening_on_port_and_any_address() {
        assert_eq!(
            scan("Listening on port 3000\n").as_deref(),
            Some("http://localhost:3000/")
        );
        assert_eq!(
            scan("ready - started server on 0.0.0.0:3000, url: http://0.0.0.0:3000\n").as_deref(),
            Some("http://localhost:3000/")
        );
        assert_eq!(
            scan("Serving HTTP on :: port 8000 (http://[::]:8000/) ...\n").as_deref(),
            Some("http://localhost:8000/")
        );
        assert_eq!(scan("Compiled 12 files\n"), None);
        assert_eq!(scan("http://localhost:1/\n"), None);
    }

    #[test]
    fn keeps_memory_small_without_newlines() {
        let mut w = PortWatcher::new();
        w.feed(&"x".repeat(20_000));
        assert!(w.pending.len() <= 8192);
    }

    #[test]
    fn keeps_utf8_boundary_on_long_multibyte_lines() {
        for (prefix, ch) in [("", "é"), ("a", "é"), ("a", "€"), ("a", "😀"), ("ab", "😀")] {
            let mut w = PortWatcher::new();
            let line = format!("{prefix}{}", ch.repeat(5_000));
            assert_eq!(w.feed(&line), None);
            assert!(w.pending.len() <= 1024);
            assert_eq!(
                w.feed("\nLocal: http://localhost:4321/\n").as_deref(),
                Some("http://localhost:4321/")
            );
        }
    }

    #[test]
    fn only_local_urls_are_allowed() {
        assert!(is_local_url("http://localhost:5173/"));
        assert!(is_local_url("http://127.0.0.1:8080/x?y=1"));
        assert!(!is_local_url("http://example.com:80/"));
        assert!(!is_local_url("http://localhost.evil.com:80/"));
        assert!(!is_local_url("file:///etc/passwd"));
        assert!(!is_local_url("http://localhost/"));
    }
}
