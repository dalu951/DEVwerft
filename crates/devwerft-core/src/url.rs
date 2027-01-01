//! Gemeinsame, strenge URL- und Host-Prüfung für HTTP(S)-Verbindungen.
//!
//! Verhindert Userinfo-Bypasses (`http://127.0.0.1@evil.example`),
//! Präfix-Bypasses (`http://127.evil.com`), falsche IPv6-Prüfungen
//! (`http://[2001:db8::1]`) und versehentliche Klartext-Übertragungen.

use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UrlError {
    Empty,
    MissingScheme,
    InvalidHost,
    UserInfoNotAllowed,
    InvalidChars,
    QueryOrFragmentNotAllowed,
    InsecureScheme,
    UnsupportedScheme,
}

impl std::fmt::Display for UrlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("Die Adresse darf nicht leer sein."),
            Self::MissingScheme => f.write_str("Die Adresse braucht https:// am Anfang."),
            Self::InvalidHost => f.write_str("Die Adresse enthält keinen gültigen Server."),
            Self::UserInfoNotAllowed => {
                f.write_str("Zugangsdaten gehören nicht in die Adresse, sondern ins Schlüsselfeld.")
            }
            Self::InvalidChars => f.write_str("Die Adresse enthält ungültige Zeichen."),
            Self::QueryOrFragmentNotAllowed => {
                f.write_str("Die Adresse enthält ungültige Zeichen.")
            }
            Self::InsecureScheme => f.write_str("Nur https:// ist erlaubt (außer lokal)."),
            Self::UnsupportedScheme => f.write_str("Nur https:// und http:// sind erlaubt."),
        }
    }
}

impl std::error::Error for UrlError {}

/// Extrahiert den Hostnamen ohne Port (bei IPv6 ohne eckige Klammern).
pub fn host_of(authority: &str) -> &str {
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(stripped) = authority.strip_prefix('[') {
        return stripped.split(']').next().unwrap_or_default();
    }
    authority.split(':').next().unwrap_or_default()
}

/// Extrahiert Host (kleingeschrieben) aus einer URL mit `scheme://...`,
/// lehnt eingebettete Zugangsdaten (`@`) ab.
pub fn url_host_strict(url: &str) -> Option<String> {
    let (_, rest) = url.trim().split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        let (inside, after) = stripped.split_once(']')?;
        if !after.is_empty() && !after.starts_with(':') {
            return None;
        }
        inside
    } else {
        let mut parts = authority.split(':');
        let h = parts.next().unwrap_or_default();
        if let Some(port) = parts.next()
            && (port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()))
        {
            return None;
        }
        if parts.next().is_some() {
            return None;
        }
        h
    };
    if host.is_empty() {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

/// Prüft streng auf Loopback (`localhost`, `localhost.`, `*.localhost`,
/// `127.0.0.0/8`, `::1`, `::ffff:127.0.0.0/8`).
pub fn is_loopback_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return ip.is_loopback();
    }
    if let Ok(ip) = host.parse::<Ipv6Addr>() {
        return ip.is_loopback() || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback());
    }
    false
}

/// Eigener Rechner, private IPv4-Netze (RFC 1918), IPv6 ULA und `.local`.
/// Link-Local (`169.254.0.0/16`, `fe80::/10`) gilt bewusst nicht als lokal.
pub fn is_local_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    if host.ends_with('.') {
        return false;
    }
    if is_loopback_host(host) || host.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        return ip.is_private();
    }
    if let Ok(ip) = host.parse::<Ipv6Addr>() {
        if let Some(v4) = ip.to_ipv4_mapped() {
            return v4.is_private();
        }
        let first = ip.segments()[0];
        return (first & 0xfe00) == 0xfc00;
    }
    false
}

/// Prüft und normalisiert das Scheme einer HTTP(S)-Adresse.
///
/// - `allow_private_lan`: erlaubt `http://` auch für RFC1918/ULA/`.local`.
///   Bei `false` ist `http://` nur für Loopback erlaubt.
/// - `allow_query`: erlaubt `?` und `#` im Pfad/Suffix.
pub fn validate_http_url(
    input: &str,
    allow_private_lan: bool,
    allow_query: bool,
) -> Result<String, UrlError> {
    let url = input.trim().trim_end_matches('/');
    if url.is_empty() {
        return Err(UrlError::Empty);
    }
    let (scheme, rest) = url.split_once("://").ok_or(UrlError::MissingScheme)?;
    let scheme = scheme.to_ascii_lowercase();
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return Err(UrlError::InvalidHost);
    }
    if authority.contains('@') {
        return Err(UrlError::UserInfoNotAllowed);
    }
    if !allow_query && rest.contains(['?', '#']) {
        return Err(UrlError::QueryOrFragmentNotAllowed);
    }
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return Err(UrlError::InvalidChars);
    }
    let Some(host) = url_host_strict(&format!("{scheme}://{rest}")) else {
        return Err(UrlError::InvalidHost);
    };
    let local_ok = if allow_private_lan {
        is_local_host(&host)
    } else {
        is_loopback_host(&host)
    };
    match scheme.as_str() {
        "https" => {}
        "http" if local_ok => {}
        "http" => return Err(UrlError::InsecureScheme),
        _ => return Err(UrlError::UnsupportedScheme),
    }
    Ok(format!("{scheme}://{rest}"))
}

/// Prüft einen Link, den der Browser des Nutzers öffnen soll. Der entscheidet
/// selbst, was er von `http://` hält.
pub fn validate_link(input: &str) -> Result<&str, UrlError> {
    let url = input.trim();
    if url.is_empty() {
        return Err(UrlError::Empty);
    }
    let (scheme, _) = url.split_once("://").ok_or(UrlError::MissingScheme)?;
    if !["http", "https"].contains(&scheme.to_ascii_lowercase().as_str()) {
        return Err(UrlError::UnsupportedScheme);
    }
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return Err(UrlError::InvalidChars);
    }
    url_host_strict(url).ok_or(UrlError::InvalidHost)?;
    Ok(url)
}

/// Schema, Host (kleingeschrieben, bei IPv6 ohne Klammern) und Port einer
/// HTTP(S)-Adresse ohne Zugangsdaten. Standardports (80/443) werden ergänzt.
pub fn url_origin(url: &str) -> Option<(String, String, u16)> {
    let url = url.trim();
    if url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let (inside, after) = stripped.split_once(']')?;
        let port = match after {
            "" => default_port,
            p => {
                let digits = p.strip_prefix(':')?;
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                digits.parse::<u16>().ok()?
            }
        };
        (inside, port)
    } else {
        let mut parts = authority.split(':');
        let h = parts.next().unwrap_or_default();
        let port = match parts.next() {
            None => default_port,
            Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
                p.parse::<u16>().ok()?
            }
            Some(_) => return None,
        };
        if parts.next().is_some() {
            return None;
        }
        (h, port)
    };
    if host.is_empty() || port == 0 {
        return None;
    }
    Some((scheme, host.to_ascii_lowercase(), port))
}

/// Ob zwei HTTP(S)-Adressen in Schema, Host und Port (inkl. Standardport) übereinstimmen.
pub fn same_origin(a: &str, b: &str) -> bool {
    url_origin(a).is_some_and(|origin| Some(origin) == url_origin(b))
}

/// Gibt den Teil von `url` hinter der Origin zurück, wenn `url` dieselbe Origin
/// wie `origin` hat. Verhindert Präfix-Bypasses wie `http://localhost:30000`
/// oder `http://localhost:3000.evil.example`.
pub fn strip_origin<'a>(url: &'a str, origin: &str) -> Option<&'a str> {
    if !same_origin(url, origin) {
        return None;
    }
    let url = url.trim();
    let (_, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(&rest[end..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_fuehren_nur_ins_netz() {
        for good in [
            "https://example.org/a?b=c#d",
            "http://example.org",
            "http://localhost:3000/",
        ] {
            assert_eq!(validate_link(good), Ok(good));
        }
        for (bad, why) in [
            ("", UrlError::Empty),
            ("example.org", UrlError::MissingScheme),
            ("file:///etc/passwd", UrlError::UnsupportedScheme),
            ("https://a.example\\b", UrlError::InvalidChars),
            ("https://bank.example@evil.example/", UrlError::InvalidHost),
        ] {
            assert_eq!(validate_link(bad), Err(why), "{bad}");
        }
    }

    #[test]
    fn lehnt_bypasses_und_klartext_ab() {
        assert_eq!(
            validate_http_url("http://127.0.0.1@evil.example/mcp", false, true),
            Err(UrlError::UserInfoNotAllowed)
        );
        assert_eq!(
            validate_http_url("https://user:pass@evil.example/mcp", false, true),
            Err(UrlError::UserInfoNotAllowed)
        );
        assert_eq!(
            validate_http_url("http://127.evil.com/mcp", false, true),
            Err(UrlError::InsecureScheme)
        );
        assert_eq!(
            validate_http_url("http://[2001:db8::1]/mcp", false, true),
            Err(UrlError::InsecureScheme)
        );
        assert_eq!(
            validate_http_url("http://example.com/api", false, true),
            Err(UrlError::InsecureScheme)
        );
        assert_eq!(
            validate_http_url("http://192.168.1.5/api", false, true),
            Err(UrlError::InsecureScheme)
        );
        assert_eq!(
            validate_http_url("ftp://example.com/file", false, true),
            Err(UrlError::UnsupportedScheme)
        );
        assert_eq!(
            validate_http_url("https://example.com/a?b=1", true, false),
            Err(UrlError::QueryOrFragmentNotAllowed)
        );
    }

    #[test]
    fn erlaubt_gueltige_https_und_loopback_adressen() {
        assert_eq!(
            validate_http_url("HTTPS://ludmanager.de/api/proxy/mcp/", false, true).unwrap(),
            "https://ludmanager.de/api/proxy/mcp"
        );
        assert!(validate_http_url("http://127.0.0.1:3000/mcp", false, true).is_ok());
        assert!(validate_http_url("http://localhost:8080/mcp", false, true).is_ok());
        assert!(validate_http_url("http://[::1]:8080/mcp", false, true).is_ok());
        assert!(validate_http_url("http://192.168.1.10:11434/v1", true, false).is_ok());
        assert!(validate_http_url("http://box.local:11434/v1", true, false).is_ok());
    }

    #[test]
    fn prueft_url_host_strikt() {
        assert_eq!(
            url_host_strict("https://GitHub.com:443/org/repo.git"),
            Some("github.com".into())
        );
        assert_eq!(url_host_strict("http://[::1]:3000/a/b"), Some("::1".into()));
        assert_eq!(url_host_strict("https://user@github.com/a/b"), None);
        assert_eq!(url_host_strict("https://github.com:abc/a/b"), None);
        assert_eq!(url_host_strict("https://[::1]evil/a/b"), None);
    }

    #[test]
    fn prueft_origin_und_verhindert_praefix_bypasses() {
        assert!(same_origin(
            "HTTPS://Api.Example.org:443/v2",
            "https://api.example.org/v1"
        ));
        assert!(same_origin(
            "http://localhost:80/api",
            "http://localhost/index.html"
        ));
        assert!(same_origin("http://[::1]:3000/a", "http://[::1]:3000/b"));
        for (url, origin) in [
            ("http://localhost:30000/a", "http://localhost:3000"),
            (
                "http://localhost:3000.evil.example/a",
                "http://localhost:3000",
            ),
            (
                "http://localhost:3000@evil.example/a",
                "http://localhost:3000",
            ),
            ("https://localhost:3000/a", "http://localhost:3000"),
            ("http://127.0.0.1:3000/a", "http://localhost:3000"),
            ("http://localhost:3000/a", ""),
            ("file:///etc/passwd", "http://localhost:3000"),
        ] {
            assert!(!same_origin(url, origin), "{url} vs {origin}");
            assert_eq!(strip_origin(url, origin), None, "{url} vs {origin}");
        }
        assert_eq!(
            strip_origin("http://localhost:3000/api?x=1", "http://localhost:3000"),
            Some("/api?x=1")
        );
        assert_eq!(
            strip_origin("http://localhost:3000?x=1", "http://localhost:3000"),
            Some("?x=1")
        );
        assert_eq!(
            strip_origin("http://localhost:3000#h", "http://localhost:3000"),
            Some("#h")
        );
        assert_eq!(
            strip_origin("http://localhost:3000", "http://localhost:3000"),
            Some("")
        );
    }

    #[test]
    fn link_local_ist_nicht_lokal_aber_mapped_loopback_und_punkt_schon() {
        for loopback in [
            "localhost",
            "localhost.",
            "LOCALHOST.",
            "sub.localhost",
            "sub.localhost.",
            "127.0.0.1",
            "127.255.255.254",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:7f00:1",
            "0:0:0:0:0:ffff:127.0.0.1",
        ] {
            assert!(is_loopback_host(loopback), "loopback: {loopback}");
            assert!(is_local_host(loopback), "local: {loopback}");
        }
        for local in [
            "192.168.1.5",
            "10.0.0.1",
            "::ffff:192.168.1.5",
            "fc00::1",
            "fd12:3456::1",
            "box.local",
            "box.local.",
        ] {
            assert!(!is_loopback_host(local), "not loopback: {local}");
            assert!(is_local_host(local), "local: {local}");
        }
        for remote in [
            "localhost..",
            "localhost.evil.example",
            "169.254.0.1",
            "169.254.169.254",
            "::ffff:169.254.169.254",
            "fe80::1",
            "febf::1",
            "8.8.8.8",
            "example.com",
        ] {
            assert!(!is_loopback_host(remote), "not loopback: {remote}");
            assert!(!is_local_host(remote), "not local: {remote}");
        }
        assert_eq!(
            validate_http_url("http://169.254.169.254/latest/meta-data", true, false),
            Err(UrlError::InsecureScheme)
        );
        assert_eq!(
            validate_http_url("http://[fe80::1]/api", true, false),
            Err(UrlError::InsecureScheme)
        );
        assert!(validate_http_url("http://[::ffff:127.0.0.1]:8080/mcp", false, true).is_ok());
        assert!(validate_http_url("http://localhost.:8080/mcp", false, true).is_ok());
    }
}
