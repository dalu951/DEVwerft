//! Bereinigt Fehlermeldungen für Protokoll und Bericht. Im Zweifel fällt zu
//! viel weg: Eine fehlende Einzelheit lässt sich nachfragen, ein Schlüssel in
//! einem öffentlichen Issue nicht zurückholen.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::care::mask_secrets;

const MAX_CHARS: usize = 300;
const TEXT: &str = "‹Text›";
const PATH: &str = "‹Pfad›";
const SECRET: &str = "‹Schlüssel›";
const ADDRESS: &str = "‹Adresse›";
const NAME: &str = "‹Name›";

/// Feste Wendungen von Rust, die in Anführungszeichen stehen und nichts verraten.
const HARMLESS: [(&str, &str); 6] = [
    ("`Result::unwrap()`", "Result::unwrap()"),
    ("`Result::unwrap_err()`", "Result::unwrap_err()"),
    ("`Option::unwrap()`", "Option::unwrap()"),
    ("`Err`", "Err"),
    ("`Ok`", "Ok"),
    ("`None`", "None"),
];

const QUOTES: [char; 12] = ['"', '\'', '`', '„', '“', '”', '‚', '‘', '’', '»', '«', '‹'];

static ADDRESSES: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)\b[a-z][a-z0-9+.-]*://\S+|\S+@\S+|\b(?:\d{1,3}\.){3}\d{1,3}\b"));
static IPV6_CANDIDATE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\[([0-9A-Fa-f:.]{2,45})(?:%[A-Za-z0-9_.-]+)?\](?::\d{1,5})?|([0-9A-Fa-f:.]*:[0-9A-Fa-f:.]*:[0-9A-Fa-f:.]*)(?:%[A-Za-z0-9_.-]+)?",
    )
});
static EXTRA_SECRET: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bsk-sp-[A-Za-z0-9_\-]{10,}\b"));
static NAMED_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)\b(?:(bearer|basic|authorization)\b[\s:=]+|([a-z0-9_-]*(?:password|passwd|passwort|kennwort|secret|token|api[_-]?key|cookie))\s*[:=]\s*)\S.*",
    )
});
static LONG_WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"[A-Za-z0-9_+=.~-]{20,}"));
static OS_ERROR: LazyLock<Regex> = LazyLock::new(|| pattern(r"\(os error -?\d+\)"));

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("gültiges Muster")
}

/// Kennt zusätzlich die Namen, an denen man diesen Rechner erkennt.
#[derive(Debug, Default)]
pub struct Cleaner {
    names: Vec<Regex>,
}

impl Cleaner {
    pub fn new(names: &[&str]) -> Self {
        let names = names
            .iter()
            .map(|n| n.trim())
            .filter(|n| n.chars().count() > 1)
            .filter_map(|n| Regex::new(&format!(r"(?i)\b{}\b", regex::escape(n))).ok())
            .collect();
        Self { names }
    }

    pub fn for_this_computer() -> Self {
        let var = |name| std::env::var(name).unwrap_or_default();
        let home = [var("HOME"), var("USERPROFILE")];
        let mut names: Vec<String> = home
            .iter()
            .filter_map(|h| Path::new(h).file_name()?.to_str().map(str::to_string))
            .collect();
        names.extend(["USER", "USERNAME", "LOGNAME", "COMPUTERNAME", "HOSTNAME"].map(var));
        if let Some(host) = os_hostname() {
            names.extend(hostname_parts(&host));
        }
        Self::new(&names.iter().map(String::as_str).collect::<Vec<_>>())
    }

    pub fn clean(&self, text: &str) -> String {
        let mut text = text.to_string();
        for (quoted, plain) in HARMLESS {
            text = text.replace(quoted, plain);
        }
        // Vor allem anderen, denn Zitate können über mehrere Zeilen gehen.
        text = drop_quoted(&text);
        text = text.lines().next().unwrap_or_default().to_string();
        text = mask_secrets(&text, SECRET);
        text = EXTRA_SECRET.replace_all(&text, SECRET).into_owned();
        text = NAMED_SECRET
            .replace_all(&text, format!("$1$2 {SECRET}"))
            .into_owned();
        // Vor ADDRESSES, damit IPv4-abgebildete IPv6-Adressen (`::ffff:10.0.0.1`)
        // vollständig als eine Adresse erkannt werden.
        text = redact_ipv6(&text);
        text = ADDRESSES.replace_all(&text, ADDRESS).into_owned();
        text = drop_path(&text);
        text = LONG_WORD
            .replace_all(&text, |found: &regex::Captures| {
                let word = &found[0];
                if word.contains(|c: char| c.is_ascii_digit()) {
                    SECRET.to_string()
                } else {
                    word.to_string()
                }
            })
            .into_owned();
        for name in &self.names {
            text = name.replace_all(&text, NAME).into_owned();
        }
        let short: String = text.chars().take(MAX_CHARS).collect();
        if short.len() < text.len() {
            short + "…"
        } else {
            short
        }
    }
}

fn redact_ipv6(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for cap in IPV6_CANDIDATE.captures_iter(text) {
        let whole = cap.get(0).expect("Treffer");
        let (candidate, after_pos) = if let Some(inner) = cap.get(1) {
            (inner.as_str(), whole.end())
        } else {
            let raw = cap.get(2).expect("Gruppe").as_str();
            let trimmed = raw.trim_end_matches(['.', ':']);
            let trailing = raw.len() - trimmed.len();
            (trimmed, whole.end() - trailing)
        };
        let before = text[..whole.start()].chars().next_back();
        let after = text[after_pos..].chars().next();
        let bounded = !before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            && !after.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        if bounded && candidate != "::" && candidate.parse::<std::net::Ipv6Addr>().is_ok() {
            out.push_str(&text[last..whole.start()]);
            out.push_str(ADDRESS);
            last = after_pos;
        }
    }
    out.push_str(&text[last..]);
    out
}

fn hostname_parts(host: &str) -> Vec<String> {
    const GENERIC: [&str; 2] = ["localhost", "localhost.localdomain"];
    let host = host.trim().trim_end_matches('.');
    let keep =
        |s: &str| s.chars().count() >= 3 && !GENERIC.contains(&s.to_ascii_lowercase().as_str());
    let mut parts = Vec::new();
    if keep(host) {
        parts.push(host.to_string());
    }
    if let Some((short, _)) = host.split_once('.')
        && keep(short)
    {
        parts.push(short.to_string());
    }
    parts
}

#[cfg(unix)]
fn os_hostname() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` ist gültig und beschreibbar mit genau `buf.len()` Bytes.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    std::str::from_utf8(&buf[..end])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(not(unix))]
fn os_hostname() -> Option<String> {
    None
}

/// Ersetzt alles vom ersten bis zum letzten Anführungszeichen. Zitate können
/// selbst welche enthalten, deshalb zählt nicht das nächste. Ohne Ende fällt der
/// Rest weg. Ein Apostroph im Wort („can't“) beginnt kein Zitat.
fn drop_quoted(text: &str) -> String {
    let mut before = ' ';
    let mut start = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let in_word = matches!(c, '\'' | '’')
            && before.is_alphanumeric()
            && chars.peek().is_some_and(|(_, next)| next.is_alphanumeric());
        if QUOTES.contains(&c) && !in_word {
            start = Some((at, c.len_utf8()));
            break;
        }
        before = c;
    }
    let Some((start, width)) = start else {
        return text.to_string();
    };
    let end = text[start + width..]
        .char_indices()
        .rfind(|(_, c)| QUOTES.contains(c))
        .map_or(text.len(), |(at, c)| start + width + at + c.len_utf8());
    format!("{}{TEXT}{}", &text[..start], &text[end..])
}

/// Ordnernamen können Leer- und Satzzeichen enthalten, ihr Ende ist nicht
/// erkennbar. Vom ersten Pfad an bleibt deshalb nur die Fehlernummer.
fn drop_path(text: &str) -> String {
    let Some(slash) = text.find(['/', '\\']) else {
        return text.to_string();
    };
    let start = text[..slash].rfind(' ').map_or(0, |at| at + 1);
    let code = OS_ERROR
        .find_iter(&text[slash..])
        .last()
        .map_or(String::new(), |m| format!(" {}", m.as_str()));
    format!("{}{PATH}{code}", &text[..start])
}

/// Kürzt die Fundstelle auf den Teil ohne Ordner des Rechners, der gebaut hat.
pub fn source(file: &str) -> String {
    let file = file.replace('\\', "/");
    if let Some((_, rest)) = file.split_once("/registry/src/") {
        return rest.split_once('/').map_or(rest, |(_, r)| r).to_string();
    }
    if let Some((_, rest)) = file.split_once("/library/") {
        return format!("library/{rest}");
    }
    let absolute = file.starts_with('/') || file.get(1..2) == Some(":");
    match file.rsplit_once('/') {
        Some((_, name)) if absolute => name.to_string(),
        _ => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        Cleaner::new(&["daniela", "werkbank"]).clean(text)
    }

    #[test]
    fn zitate_fallen_weg_auch_verschachtelt_und_mehrzeilig() {
        assert_eq!(
            clean(
                "byte index 3 is not a char boundary; it is inside 'ü' (bytes 2..4) of `Baue „Shop“\nmit `Kasse``"
            ),
            "byte index 3 is not a char boundary; it is inside ‹Text›"
        );
        assert_eq!(
            clean(
                r#"called `Result::unwrap()` on an `Err` value: Os { code: 2, kind: NotFound, message: "weg \"x\" da" }"#
            ),
            "called Result::unwrap() on an Err value: Os { code: 2, kind: NotFound, message: ‹Text› }"
        );
        assert_eq!(clean("offen \"geheime Idee"), "offen ‹Text›");
        assert_eq!(clean("Can't read it"), "Can't read it");
    }

    #[test]
    fn pfade_fallen_samt_allem_danach_weg() {
        for path in [
            "/home/daniela/Meine Idee: Shop/x.json",
            r"C:\Users\Daniela Muster\Idee (neu)\x.json",
            r"\\server\Freigabe\x",
            "~/Idee/x",
            "Meine/Idee.txt",
        ] {
            assert_eq!(
                clean(&format!("Kein Zugriff auf {path}: Verboten (os error 13)")),
                "Kein Zugriff auf ‹Pfad› (os error 13)"
            );
        }
    }

    #[test]
    fn schluessel_adressen_und_namen_fallen_weg() {
        for secret in [
            concat!("ghp_", "0123456789abcdefghijklmnopqrstuvwxyz"),
            "sk-ant-abcdefghijklmnopqrstuvwxyz",
            concat!("AKIA", "IOSFODNN7EXAMPLE"),
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2lnbmF0dXI",
        ] {
            assert_eq!(
                clean(&format!("abgelehnt {secret}")),
                "abgelehnt ‹Schlüssel›"
            );
        }
        assert_eq!(clean("Bearer kurz123"), "Bearer ‹Schlüssel›");
        assert_eq!(clean("passwort=ganz geheim"), "passwort ‹Schlüssel›");
        assert_eq!(
            clean("Das Token ist abgelaufen"),
            "Das Token ist abgelaufen"
        );
        assert_eq!(
            clean("https://u:p@git.firma.example nicht erreichbar"),
            "‹Adresse› nicht erreichbar"
        );
        assert_eq!(
            clean("von a@b.de an 10.0.0.7"),
            "von ‹Adresse› an ‹Adresse›"
        );
        assert_eq!(clean("Daniela auf WERKBANK"), "‹Name› auf ‹Name›");
    }

    #[test]
    fn lange_meldungen_werden_gekuerzt() {
        assert_eq!(clean(&"ä ".repeat(400)).chars().count(), MAX_CHARS + 1);
    }

    #[test]
    fn fundstellen_verraten_keine_ordner() {
        assert_eq!(source(r"src-tauri\src\lib.rs"), "src-tauri/src/lib.rs");
        assert_eq!(
            source("/home/x/.cargo/registry/src/index.crates.io-1/tao-0.3/src/a.rs"),
            "tao-0.3/src/a.rs"
        );
        assert_eq!(
            source("/rustc/abc/library/core/src/a.rs"),
            "library/core/src/a.rs"
        );
        assert_eq!(source("/home/x/projekt/a.rs"), "a.rs");
        assert_eq!(source("C:/Users/x/a.rs"), "a.rs");
    }

    #[test]
    fn ipv6_cookie_zusammengesetzte_geheimnisse_und_sk_sp_fallen_weg() {
        assert_eq!(
            clean("abgelehnt sk-sp-0123456789abcdef"),
            "abgelehnt ‹Schlüssel›"
        );
        assert_eq!(
            clean("client_secret=ganzgeheim"),
            "client_secret ‹Schlüssel›"
        );
        assert_eq!(clean("refresh_token: abcdef"), "refresh_token ‹Schlüssel›");
        assert_eq!(clean("Cookie: session=abc"), "Cookie ‹Schlüssel›");
        assert_eq!(clean("Set-Cookie: sid=xyz"), "Set-Cookie ‹Schlüssel›");
        assert_eq!(
            clean("Fehler bei 2001:db8::1 fehlgeschlagen"),
            "Fehler bei ‹Adresse› fehlgeschlagen"
        );
        assert_eq!(
            clean("Fehler bei [2001:db8::1]:8080."),
            "Fehler bei ‹Adresse›."
        );
        assert_eq!(
            clean("von fe80::1%eth0 abgelehnt"),
            "von ‹Adresse› abgelehnt"
        );
        assert_eq!(
            clean("von ::ffff:10.0.0.1 abgelehnt"),
            "von ‹Adresse› abgelehnt"
        );
        assert_eq!(clean("zu ::1 abgelehnt"), "zu ‹Adresse› abgelehnt");
        // Rust-Pfade und Uhrzeiten bleiben lesbar.
        assert_eq!(
            clean("std::io::Error um 12:34:56"),
            "std::io::Error um 12:34:56"
        );
        assert_eq!(clean("foo::bar"), "foo::bar");
    }

    #[test]
    fn rechnername_filtert_allgemeines_und_teilt_domain() {
        assert!(hostname_parts("localhost").is_empty());
        assert!(hostname_parts("localhost.localdomain").is_empty());
        assert!(hostname_parts("pc").is_empty());
        assert_eq!(
            hostname_parts("rechner.fritz.box."),
            vec!["rechner.fritz.box", "rechner"]
        );
    }
}
