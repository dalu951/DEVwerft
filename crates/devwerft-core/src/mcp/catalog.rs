//! Katalog empfohlener MCP-Server aus ECC (`mcp-configs/mcp-servers.json`).
//! Platzhalter wie `YOUR_GITHUB_PAT_HERE` werden zu Feldern, die der Nutzer
//! ausfüllt; geheime Felder landen im Schlüsselbund.

use std::collections::BTreeMap;
use std::path::Path;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use super::config::McpError;
use super::spec::{McpServer, Transport, header_var, secret_ref};

/// Wo ein Feld im Server steht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "in", content = "key", rename_all = "kebab-case")]
pub enum FieldPlace {
    Env(String),
    Header(String),
    Arg(usize),
    Url,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogField {
    /// Eindeutig im Eintrag, z. B. `env:GITHUB_PERSONAL_ACCESS_TOKEN`.
    pub id: String,
    pub label: String,
    pub secret: bool,
    pub place: FieldPlace,
    /// Der Platzhalter im Wert, der ersetzt wird.
    #[serde(skip)]
    placeholder: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogEntry {
    pub id: String,
    pub description: String,
    /// Von DEVwerft selbst mitgebracht (steht vor den Einträgen aus ECC).
    pub builtin: bool,
    pub server: McpServer,
    pub fields: Vec<CatalogField>,
}

fn placeholder_pattern() -> Regex {
    Regex::new(r"YOUR_[A-Z0-9_]+|/path/to/your/[^\s]*|/absolute/path/[^\s]*").expect("Muster")
}

fn looks_secret(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["TOKEN", "KEY", "SECRET", "PAT", "PASSWORD", "AUTH"]
        .iter()
        .any(|part| upper.contains(part))
}

/// Lesbarer Name aus `YOUR_GITHUB_PAT_HERE` oder einem Schlüssel.
fn label_for(placeholder: &str, key: &str) -> String {
    if placeholder.starts_with('/') {
        return "Pfad".into();
    }
    let core = placeholder
        .trim_start_matches("YOUR_")
        .trim_end_matches("_HERE");
    let source = if core.is_empty() { key } else { core };
    source
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| match part {
            "PAT" | "URL" | "API" | "ID" | "PII" => part.to_string(),
            "GITHUB" => "GitHub".into(),
            "LUDMANAGER" => "Ludmanager".into(),
            _ => {
                let lower = part.to_lowercase();
                let mut chars = lower.chars();
                chars
                    .next()
                    .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Einträge, die DEVwerft selbst mitbringt, im Katalogformat von ECC.
const BUILTIN: &str = r#"{
  "mcpServers": {
    "ludmanager": {
      "type": "http",
      "url": "https://ludmanager.de/api/proxy/mcp",
      "headers": { "Authorization": "Bearer YOUR_LUDMANAGER_API_KEY_HERE" },
      "description": "Ludmanager: dein Second Brain. Wissen suchen, Fragen stellen und Notizen vorschlagen. Den API-Schlüssel (lm_live_…) gibt es im Ludmanager-Konto."
    }
  }
}"#;

/// Die mitgebrachten Einträge (z. B. Ludmanager).
pub fn builtin_catalog() -> Vec<CatalogEntry> {
    parse_catalog(BUILTIN)
        .expect("eingebauter Katalog ist gültig")
        .into_iter()
        .map(|entry| CatalogEntry {
            builtin: true,
            ..entry
        })
        .collect()
}

/// Liest den Katalog aus dem installierten ECC-Paket.
pub fn load_catalog(package_root: &Path) -> Result<Vec<CatalogEntry>, McpError> {
    let file = package_root.join("mcp-configs/mcp-servers.json");
    let text = std::fs::read_to_string(&file).map_err(|err| McpError::Io(err.to_string()))?;
    parse_catalog(&text)
}

pub fn parse_catalog(text: &str) -> Result<Vec<CatalogEntry>, McpError> {
    let root: Value =
        serde_json::from_str(text).map_err(|err| McpError::Invalid(err.to_string()))?;
    let servers = root
        .get("mcpServers")
        .and_then(Value::as_object)
        .ok_or_else(|| McpError::Invalid("Katalog ohne mcpServers".into()))?;
    let pattern = placeholder_pattern();
    let mut entries = Vec::new();
    for (id, value) in servers {
        let Some(server) = super::config::from_claude_json(id, value) else {
            continue;
        };
        // Server, die erst gebaut werden müssen (fester Pfad zum Programm),
        // lassen sich nicht ausfüllen.
        if let Transport::Stdio { command, args, .. } = &server.transport
            && std::iter::once(command)
                .chain(args)
                .any(|part| part.contains("/absolute/path/"))
        {
            continue;
        }
        let mut fields = Vec::new();
        let mut add = |place: FieldPlace, key: &str, value: &str, id: String| {
            if let Some(found) = pattern.find(value) {
                let secret = match &place {
                    FieldPlace::Env(k) | FieldPlace::Header(k) => looks_secret(k),
                    _ => false,
                };
                fields.push(CatalogField {
                    id,
                    label: label_for(found.as_str(), key),
                    secret,
                    place,
                    placeholder: found.as_str().to_string(),
                });
            }
        };
        match &server.transport {
            Transport::Stdio { args, env, .. } => {
                for (index, arg) in args.iter().enumerate() {
                    add(FieldPlace::Arg(index), "", arg, format!("arg:{index}"));
                }
                for (key, value) in env {
                    add(
                        FieldPlace::Env(key.clone()),
                        key,
                        value,
                        format!("env:{key}"),
                    );
                }
            }
            Transport::Http { url, headers } => {
                add(FieldPlace::Url, "URL", url, "url".into());
                for (key, value) in headers {
                    add(
                        FieldPlace::Header(key.clone()),
                        key,
                        value,
                        format!("header:{key}"),
                    );
                }
            }
        }
        entries.push(CatalogEntry {
            builtin: false,
            id: id.clone(),
            description: value
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            server,
            fields,
        });
    }
    Ok(entries)
}

impl CatalogEntry {
    /// Füllt die Felder aus. Ergebnis: der Server (geheime Werte nur als
    /// Verweis) und die geheimen Werte je Variable für den Schlüsselbund.
    pub fn fill(
        &self,
        name: &str,
        values: &BTreeMap<String, String>,
    ) -> Result<(McpServer, Vec<(String, String)>), McpError> {
        let mut server = self.server.clone();
        server.name = name.to_string();
        let mut secrets = Vec::new();
        for field in &self.fields {
            let value = values
                .get(&field.id)
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
                .ok_or_else(|| McpError::Invalid(format!("Bitte „{}“ ausfüllen.", field.label)))?;
            let replacement = if field.secret {
                let var = match &field.place {
                    FieldPlace::Env(key) => key.clone(),
                    FieldPlace::Header(key) => header_var(name, key),
                    _ => unreachable!("nur Umgebung und Header sind geheim"),
                };
                secrets.push((var.clone(), value.to_string()));
                secret_ref(&var)
            } else {
                value.to_string()
            };
            let target = match (&mut server.transport, &field.place) {
                (Transport::Stdio { env, .. }, FieldPlace::Env(key)) => env.get_mut(key),
                (Transport::Stdio { args, .. }, FieldPlace::Arg(index)) => args.get_mut(*index),
                (Transport::Http { headers, .. }, FieldPlace::Header(key)) => headers.get_mut(key),
                (Transport::Http { url, .. }, FieldPlace::Url) => Some(url),
                _ => None,
            };
            if let Some(target) = target {
                *target = target.replace(&field.placeholder, &replacement);
            }
        }
        Ok((server, secrets))
    }
}
