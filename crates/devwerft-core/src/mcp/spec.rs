//! Neutrale Beschreibung eines MCP-Servers. Verweise auf geheime Werte stehen
//! als `${VAR}` darin; jede Zieldatei übersetzt sie in ihre eigene Schreibweise.

use std::collections::BTreeMap;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Transport {
    /// Lokal gestartetes Programm (stdio).
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    /// Entfernter Server über HTTP.
    Http {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    pub transport: Transport,
}

impl McpServer {
    /// Kurzbeschreibung für die Liste: Befehl oder Adresse.
    pub fn summary(&self) -> String {
        match &self.transport {
            Transport::Stdio { command, args, .. } => std::iter::once(command.as_str())
                .chain(args.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" "),
            Transport::Http { url, .. } => url.clone(),
        }
    }
}

/// Verweis auf eine Umgebungsvariable in neutraler Schreibweise.
pub fn secret_ref(var: &str) -> String {
    format!("${{{var}}}")
}

fn ref_pattern() -> Regex {
    Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}").expect("gültiges Muster")
}

/// Alle Variablen, auf die ein Server verweist.
pub fn secret_vars(server: &McpServer) -> Vec<String> {
    let pattern = ref_pattern();
    let values: Vec<&String> = match &server.transport {
        Transport::Stdio { command, args, env } => std::iter::once(command)
            .chain(args.iter())
            .chain(env.values())
            .collect(),
        Transport::Http { url, headers } => std::iter::once(url).chain(headers.values()).collect(),
    };
    let mut vars: Vec<String> = values
        .iter()
        .flat_map(|value| pattern.captures_iter(value).map(|c| c[1].to_string()))
        .collect();
    vars.sort();
    vars.dedup();
    vars
}

/// Ersetzt `${VAR}` durch `render(VAR)`.
pub(crate) fn map_refs(value: &str, render: impl Fn(&str) -> String) -> String {
    ref_pattern()
        .replace_all(value, |c: &regex::Captures<'_>| render(&c[1]))
        .into_owned()
}

/// Ist der Wert genau ein Verweis, die Variable.
pub(crate) fn whole_ref(value: &str) -> Option<&str> {
    let inner = value.strip_prefix("${")?.strip_suffix('}')?;
    (!inner.is_empty() && inner.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then_some(inner)
}

/// Variablenname für einen geheimen Header.
pub fn header_var(server: &str, header: &str) -> String {
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect()
    };
    format!("DEVWERFT_MCP_{}_{}", clean(server), clean(header))
}

/// Namen aus Buchstaben, Ziffern, `-` und `_` (wie die Agenten sie annehmen).
/// Ein führendes `-` ist verboten, damit der Name nie als Schalter gilt.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Prüft, ob ein vom Nutzer angegebener geheimer Umgebungsname sicher gesetzt werden darf.
pub fn is_safe_secret_env(name: &str) -> bool {
    if name.is_empty() || name.len() > 64 {
        return false;
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_uppercase() || first == '_')
        || !chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return false;
    }
    const BLOCKED_EXACT: &[&str] = &[
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "TMPDIR",
        "TEMP",
        "TMP",
        "IFS",
        "NODE_OPTIONS",
        "RUBYOPT",
        "PERL5OPT",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_BASE_URL",
        "OPENAI_API_KEY",
        "OPENAI_BASE_URL",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
    ];
    if BLOCKED_EXACT.contains(&name) {
        return false;
    }
    const BLOCKED_PREFIXES: &[&str] = &["LD_", "DYLD_", "PYTHON", "GIT_", "SSH_", "DEVWERFT_"];
    !BLOCKED_PREFIXES.iter().any(|p| name.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blockiert_gefaehrliche_secret_env_namen() {
        for bad in [
            "",
            "lower_case",
            "1ABC",
            "A-B",
            "PATH",
            "HOME",
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "DYLD_INSERT_LIBRARIES",
            "NODE_OPTIONS",
            "PYTHONPATH",
            "GIT_SSH_COMMAND",
            "ANTHROPIC_API_KEY",
            "DEVWERFT_GIT_TOKEN",
            "DEVWERFT_MCP_FOO_AUTHORIZATION",
        ] {
            assert!(!is_safe_secret_env(bad), "erwartet abgelehnt: {bad}");
        }
        assert!(is_safe_secret_env("MY_SERVICE_TOKEN"));
        assert!(is_safe_secret_env("NOTION_API_KEY"));
    }

    #[test]
    fn verbietet_fuehrenden_bindestrich_im_servernamen() {
        for bad in ["", "-evil", "--scope", "mit leerzeichen", "a/b", "a.b"] {
            assert!(!valid_name(bad), "erwartet abgelehnt: {bad}");
        }
        let too_long = "a".repeat(65);
        assert!(!valid_name(&too_long));
        for good in ["ludmanager", "my-server_1", "_internal", "A9"] {
            assert!(valid_name(good), "erwartet erlaubt: {good}");
        }
    }
}
