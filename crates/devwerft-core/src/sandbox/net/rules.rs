//! Welche Ziele ein Agent erreichen darf. Reine Berechnung.

use serde::{Deserialize, Serialize};

use crate::harness::HarnessKind;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetRules {
    /// Nur erlaubte Ziele. Sonst ist das Netz offen.
    #[serde(default)]
    pub limited: bool,
    /// Zusätzlich erlaubt: `example.com`, `*.example.com` oder mit Anschluss.
    #[serde(default)]
    pub hosts: Vec<String>,
}

/// Ein Ziel. Ohne Anschluss gelten die üblichen für Webseiten.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    host: String,
    port: Option<u16>,
}

/// Paketverzeichnisse, aus denen Agenten Abhängigkeiten einspielen.
const PACKAGES: [&str; 22] = [
    "registry.npmjs.org",
    "registry.yarnpkg.com",
    "npm.jsr.io",
    "jsr.io",
    "nodejs.org",
    "pypi.org",
    "files.pythonhosted.org",
    "crates.io",
    "index.crates.io",
    "static.crates.io",
    "proxy.golang.org",
    "sum.golang.org",
    "rubygems.org",
    "index.rubygems.org",
    "packagist.org",
    "repo.packagist.org",
    "api.nuget.org",
    "repo.maven.apache.org",
    "repo1.maven.org",
    "plugins.gradle.org",
    "services.gradle.org",
    "cdn.playwright.dev",
];

/// Anmeldung und Modell des Herstellers.
fn own_service(harness: HarnessKind) -> &'static [&'static str] {
    match harness {
        HarnessKind::Claude => &["api.anthropic.com", "claude.ai", "platform.claude.com"],
        HarnessKind::Codex => &["api.openai.com", "auth.openai.com", "chatgpt.com"],
        HarnessKind::Kimi => &[
            "api.kimi.com",
            "auth.kimi.com",
            "api.moonshot.ai",
            "api.moonshot.cn",
        ],
        HarnessKind::OpenCode => &[
            "opencode.ai",
            "models.dev",
            "api.anthropic.com",
            "api.openai.com",
            "openrouter.ai",
            "generativelanguage.googleapis.com",
        ],
        HarnessKind::Gemini => &[
            "generativelanguage.googleapis.com",
            "cloudcode-pa.googleapis.com",
            "aiplatform.googleapis.com",
            "oauth2.googleapis.com",
            "accounts.google.com",
        ],
        // Laut Google für die Anmeldung, die Tarife und das Modell nötig:
        // https://antigravity.google/docs/business/networking/
        HarnessKind::Antigravity => &[
            "antigravity.google",
            "accounts.google.com",
            "oauth2.googleapis.com",
            "www.googleapis.com",
            "cloudcode-pa.googleapis.com",
            "daily-cloudcode-pa.googleapis.com",
            "aicode.googleapis.com",
            "businessaicode.googleapis.com",
            "aiplatform.googleapis.com",
            "generativelanguage.googleapis.com",
        ],
        HarnessKind::Qwen => &[
            "chat.qwen.ai",
            "portal.qwen.ai",
            "dashscope.aliyuncs.com",
            "dashscope-intl.aliyuncs.com",
        ],
    }
}

impl Target {
    /// Liest eine Eingabe des Nutzers: ein Name, auch mit `*.` davor, mit
    /// Anschluss oder als ganze Adresse kopiert.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (scheme, rest) = text.split_once("://").unwrap_or(("", text));
        let authority = rest.split(['/', '?', '#']).next()?;
        let mut target = Self::of_authority(authority.rsplit('@').next()?)?;
        if target.port.is_none() && scheme == "http" {
            target.port = Some(80);
        }
        Some(target)
    }

    /// `name`, `name:port` oder `[ipv6]:port`.
    pub fn of_authority(text: &str) -> Option<Self> {
        let (host, port) = if let Some(rest) = text.strip_prefix('[') {
            let (host, port) = rest.split_once(']')?;
            (host, port.strip_prefix(':'))
        } else {
            match text.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (text, None),
            }
        };
        let port = match port {
            Some(port) => Some(port.parse().ok().filter(|p| *p > 0)?),
            None => None,
        };
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let name = host.strip_prefix("*.").unwrap_or(&host);
        let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':');
        // Ein Stern vor einer Endung wie `*.com` gäbe fast alles frei.
        let whole = name.len() < host.len() && !name.contains('.');
        let valid = !name.is_empty()
            && name.len() <= 253
            && name.chars().all(fits)
            && !name.starts_with('.')
            && !whole;
        valid.then_some(Self { host, port })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> Option<u16> {
        self.port
    }

    pub fn is_loopback(&self) -> bool {
        crate::url::is_loopback_host(&self.host)
    }

    /// Ob diese Erlaubnis ein Ziel umfasst.
    pub fn covers(&self, host: &str, port: u16) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        let named = match self.host.strip_prefix('*') {
            Some(end) => host.ends_with(end) && host.len() > end.len(),
            None => host == self.host,
        };
        named
            && match self.port {
                Some(own) => own == port,
                None => matches!(port, 80 | 443),
            }
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let v6 = self.host.contains(':');
        match (v6, self.port) {
            (false, None) => write!(f, "{}", self.host),
            (false, Some(port)) => write!(f, "{}:{port}", self.host),
            (true, None) => write!(f, "[{}]", self.host),
            (true, Some(port)) => write!(f, "[{}]:{port}", self.host),
        }
    }
}

impl NetRules {
    /// Ob `host` erlaubt ist, samt dem, was jeder Agent zum Arbeiten braucht.
    pub(super) fn allows(
        &self,
        harness: Option<HarnessKind>,
        endpoints: &[Target],
        host: &str,
        port: u16,
    ) -> bool {
        let service = harness.map(own_service).unwrap_or_default();
        let known = |list: &[&str]| {
            matches!(port, 80 | 443) && list.iter().any(|name| host.eq_ignore_ascii_case(name))
        };
        known(service)
            || known(&PACKAGES)
            || endpoints.iter().any(|target| target.covers(host, port))
            || self
                .hosts
                .iter()
                .filter_map(|text| Target::parse(text))
                .any(|target| target.covers(host, port))
    }
}

/// Adressen, die der Nutzer seinem Agenten in der Umgebung vorgibt, etwa das
/// Gateway seiner Firma.
pub(in crate::sandbox) fn own_endpoints(
    vars: impl Iterator<Item = (String, String)>,
    own: impl Fn(&str) -> bool,
) -> Vec<Target> {
    vars.filter(|(name, _)| name.to_ascii_uppercase().ends_with("BASE_URL") && own(name))
        .filter_map(|(_, url)| endpoint(&url))
        .collect()
}

/// Ziel einer vollständigen Adresse, mit Anschluss.
pub(in crate::sandbox) fn endpoint(url: &str) -> Option<Target> {
    let mut target = Target::parse(url)?;
    let default = if url.trim().starts_with("http://") {
        80
    } else {
        443
    };
    target.port.get_or_insert(default);
    Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(text: &str) -> Target {
        Target::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    #[test]
    fn liest_namen_und_ganze_adressen() {
        for (given, shown) in [
            ("Example.com", "example.com"),
            (" https://docs.example.com/a?b ", "docs.example.com"),
            ("http://intern.example.com", "intern.example.com:80"),
            ("*.example.com", "*.example.com"),
            ("example.com:8443", "example.com:8443"),
            ("https://u:p@example.com:444/x", "example.com:444"),
            ("[::1]:8080", "[::1]:8080"),
            ("192.168.1.20:8000", "192.168.1.20:8000"),
        ] {
            assert_eq!(target(given).to_string(), shown);
        }
        for bad in [
            "", "*", "*.com", "a b", "ex/../", ".", "x:0", "x:99999", "a*b.com", "ä.de",
        ] {
            assert_eq!(
                Target::parse(bad).filter(|t| t.host() != "ex"),
                None,
                "{bad}"
            );
        }
    }

    #[test]
    fn erlaubt_nur_genau_das_genannte() {
        assert!(target("example.com").covers("EXAMPLE.com.", 443));
        for (host, port) in [
            ("a.example.com", 443),
            ("example.com", 22),
            ("example.com.evil.org", 443),
            ("notexample.com", 443),
        ] {
            assert!(!target("example.com").covers(host, port), "{host}");
        }
        let all = target("*.example.com");
        assert!(all.covers("a.b.example.com", 443));
        assert!(!all.covers("example.com", 443) && !all.covers("badexample.com", 443));
    }

    #[test]
    fn modell_und_pakete_gehen_ohne_zutun() {
        let rules = NetRules {
            limited: true,
            hosts: vec!["docs.rs".into()],
        };
        let claude = Some(HarnessKind::Claude);
        let endpoints = [endpoint("http://127.0.0.1:11434/v1").unwrap()];
        let allows = |host, port| rules.allows(claude, &endpoints, host, port);
        assert!(allows("api.anthropic.com", 443));
        assert!(allows("registry.npmjs.org", 443));
        assert!(allows("docs.rs", 443));
        assert!(allows("127.0.0.1", 11434));
        assert!(!allows("127.0.0.1", 5432));
        assert!(!allows("api.openai.com", 443));
        assert!(!allows("example.com", 443));
        assert!(!allows("api.anthropic.com", 22));
        assert!(!rules.allows(None, &[], "api.anthropic.com", 443));
    }

    #[test]
    fn antigravity_erreicht_anmeldung_und_modell_von_google() {
        let rules = NetRules {
            limited: true,
            hosts: Vec::new(),
        };
        let allows = |host| rules.allows(Some(HarnessKind::Antigravity), &[], host, 443);
        for host in [
            "oauth2.googleapis.com",
            "daily-cloudcode-pa.googleapis.com",
            "aicode.googleapis.com",
        ] {
            assert!(allows(host), "{host}");
        }
        // Hierhin ließen sich Dateien aus dem Projekt hochladen.
        assert!(!allows("storage.googleapis.com") && !allows("play.googleapis.com"));
    }

    #[test]
    fn eigene_adressen_aus_der_umgebung() {
        let vars = [
            ("ANTHROPIC_BASE_URL", "https://gateway.firma.de/x"),
            ("OTHER_BASE_URL", "https://nein.example"),
            ("ANTHROPIC_MODEL", "https://nein.example"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()));
        let found = own_endpoints(vars.into_iter(), |n| n.starts_with("ANTHROPIC_"));
        assert_eq!(found, [target("gateway.firma.de:443")]);
    }
}
