//! Konfigurationsdateien der Agenten lesen und schreiben. Devwerft ändert nur
//! den Eintrag des jeweiligen Servers; alle anderen Einstellungen bleiben.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::spec::{McpServer, Transport, map_refs, secret_ref, secret_vars, valid_name, whole_ref};
use crate::ecc::{CommandRunner, RunError};
use crate::harness::HarnessKind;

/// Agenten, deren MCP-Server Devwerft verwaltet.
pub const SUPPORTED: [HarnessKind; 7] = [
    HarnessKind::Claude,
    HarnessKind::Codex,
    HarnessKind::Gemini,
    HarnessKind::Antigravity,
    HarnessKind::Qwen,
    HarnessKind::OpenCode,
    HarnessKind::Kimi,
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum McpError {
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0} kann diesen Server nicht ohne sichtbaren Schlüssel einbinden: {1}")]
    Unsupported(&'static str, String),
}

impl From<io::Error> for McpError {
    fn from(err: io::Error) -> Self {
        McpError::Io(err.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum McpScope {
    /// Für alle Projekte (Benutzerordner).
    User,
    /// Nur für ein Projekt (Projektordner).
    Project,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Placement {
    pub harness: HarnessKind,
    pub scope: McpScope,
}

/// Ein Server mit allen Stellen, an denen er eingetragen ist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerOverview {
    pub name: String,
    pub summary: String,
    pub server: McpServer,
    pub placements: Vec<Placement>,
    /// Geheime Werte, die Devwerft beim Sitzungsstart setzt.
    pub secret_vars: Vec<String>,
}

/// Wo die Agenten ihre MCP-Server ablegen.
pub struct ConfigFiles {
    home: PathBuf,
}

impl ConfigFiles {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self { home: home.into() }
    }

    pub fn path(
        &self,
        harness: HarnessKind,
        scope: McpScope,
        project: Option<&Path>,
    ) -> Option<PathBuf> {
        let base = match scope {
            McpScope::User => self.home.clone(),
            McpScope::Project => project?.to_path_buf(),
        };
        let relative = match (harness, scope) {
            (HarnessKind::Claude, McpScope::User) => ".claude.json",
            (HarnessKind::Claude, McpScope::Project) => ".mcp.json",
            (HarnessKind::Codex, _) => ".codex/config.toml",
            (HarnessKind::Gemini, _) => ".gemini/settings.json",
            (HarnessKind::Antigravity, McpScope::User) => ".gemini/config/mcp_config.json",
            (HarnessKind::Antigravity, McpScope::Project) => ".agents/mcp_config.json",
            (HarnessKind::Qwen, _) => ".qwen/settings.json",
            (HarnessKind::OpenCode, McpScope::User) => ".config/opencode/opencode.json",
            (HarnessKind::OpenCode, McpScope::Project) => "opencode.json",
            (HarnessKind::Kimi, _) => ".kimi-code/mcp.json",
        };
        Some(base.join(relative))
    }
}

fn transport_fingerprint(transport: &Transport) -> String {
    serde_json::to_string(transport).unwrap_or_default()
}

/// Alle Server für das Projekt (und alle Projekte), nach Namen und Definition zusammengefasst.
pub fn overview(
    files: &ConfigFiles,
    project: Option<&Path>,
) -> Result<Vec<ServerOverview>, McpError> {
    let mut by_key: BTreeMap<(String, String), ServerOverview> = BTreeMap::new();
    for scope in [McpScope::User, McpScope::Project] {
        for harness in SUPPORTED {
            let Some(path) = files.path(harness, scope, project) else {
                continue;
            };
            for server in read_servers(harness, &path)? {
                let key = (
                    server.name.clone(),
                    transport_fingerprint(&server.transport),
                );
                let entry = by_key.entry(key).or_insert_with(|| ServerOverview {
                    name: server.name.clone(),
                    summary: server.summary(),
                    secret_vars: secret_vars(&server),
                    server,
                    placements: Vec::new(),
                });
                entry.placements.push(Placement { harness, scope });
            }
        }
    }
    Ok(by_key.into_values().collect())
}

/// Trägt einen Server bei einem Agenten ein (oder ersetzt ihn).
pub fn write_server<R: CommandRunner>(
    files: &ConfigFiles,
    runner: &R,
    harness: HarnessKind,
    scope: McpScope,
    project: Option<&Path>,
    server: &McpServer,
) -> Result<(), McpError> {
    if !valid_name(&server.name) {
        return Err(McpError::Invalid(
            "Der Name darf nur Buchstaben, Ziffern, - und _ enthalten.".into(),
        ));
    }
    let path = target_path(files, harness, scope, project)?;
    match harness {
        // ~/.claude.json schreibt Claude Code laufend selbst; dort nur über
        // das eigene Werkzeug von Claude Code ändern.
        HarnessKind::Claude if scope == McpScope::User => {
            let _ = claude_cli(runner, &["mcp", "remove", "-s", "user", &server.name]);
            let json = to_claude_json(server).to_string();
            claude_cli(
                runner,
                &["mcp", "add-json", "-s", "user", &server.name, &json],
            )
        }
        HarnessKind::Codex => {
            let mut doc = read_toml(&path)?;
            let table = to_codex_table(server)?;
            let servers = doc
                .entry("mcp_servers")
                .or_insert_with(|| {
                    let mut table = toml_edit::Table::new();
                    table.set_implicit(true);
                    toml_edit::Item::Table(table)
                })
                .as_table_mut()
                .ok_or_else(|| McpError::Invalid("mcp_servers ist keine Tabelle".into()))?;
            servers.insert(&server.name, toml_edit::Item::Table(table));
            write_file(&path, &doc.to_string())
        }
        _ => {
            let mut root = read_json(&path)?;
            let value = match harness {
                HarnessKind::OpenCode => to_opencode_json(server),
                HarnessKind::Gemini | HarnessKind::Qwen => to_gemini_json(server),
                HarnessKind::Kimi => to_kimi_json(server)?,
                HarnessKind::Antigravity => to_antigravity_json(server)?,
                _ => to_claude_json(server),
            };
            json_container(harness, &mut root)?.insert(server.name.clone(), value);
            write_json(&path, &root)
        }
    }
}

/// Entfernt einen Server bei einem Agenten.
pub fn remove_server<R: CommandRunner>(
    files: &ConfigFiles,
    runner: &R,
    harness: HarnessKind,
    scope: McpScope,
    project: Option<&Path>,
    name: &str,
) -> Result<(), McpError> {
    if !valid_name(name) {
        return Err(McpError::Invalid(
            "Der Name darf nur Buchstaben, Ziffern, - und _ enthalten.".into(),
        ));
    }
    let path = target_path(files, harness, scope, project)?;
    match harness {
        HarnessKind::Claude if scope == McpScope::User => {
            claude_cli(runner, &["mcp", "remove", "-s", "user", name])
        }
        HarnessKind::Codex => {
            if !path.exists() {
                return Ok(());
            }
            let mut doc = read_toml(&path)?;
            if let Some(servers) = doc.get_mut("mcp_servers").and_then(|i| i.as_table_mut())
                && servers.remove(name).is_some()
            {
                write_file(&path, &doc.to_string())?;
            }
            Ok(())
        }
        _ => {
            if !path.exists() {
                return Ok(());
            }
            let mut root = read_json(&path)?;
            if json_container(harness, &mut root)?.remove(name).is_some() {
                write_json(&path, &root)?;
            }
            Ok(())
        }
    }
}

fn target_path(
    files: &ConfigFiles,
    harness: HarnessKind,
    scope: McpScope,
    project: Option<&Path>,
) -> Result<PathBuf, McpError> {
    files.path(harness, scope, project).ok_or_else(|| {
        McpError::Invalid(match scope {
            McpScope::Project => "Kein Projekt gewählt.".into(),
            McpScope::User => format!("{} wird nicht unterstützt.", harness.label()),
        })
    })
}

fn claude_cli<R: CommandRunner>(runner: &R, args: &[&str]) -> Result<(), McpError> {
    let output = runner.run("claude", args).map_err(|err| match err {
        RunError::NotFound(_) => McpError::Io("Claude Code ist nicht installiert.".into()),
        RunError::Io(message) | RunError::TimedOut(message) => McpError::Io(message),
    })?;
    if output.success {
        Ok(())
    } else {
        let text = if output.stderr.trim().is_empty() {
            output.stdout
        } else {
            output.stderr
        };
        Err(McpError::Io(text.trim().to_string()))
    }
}

fn read_servers(harness: HarnessKind, path: &Path) -> Result<Vec<McpServer>, McpError> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    if harness == HarnessKind::Codex {
        let doc = read_toml(path)?;
        let Some(servers) = doc.get("mcp_servers").and_then(|i| i.as_table_like()) else {
            return Ok(Vec::new());
        };
        return Ok(servers
            .iter()
            .filter_map(|(name, item)| from_codex_item(name, item))
            .collect());
    }
    let mut root = read_json(path)?;
    let servers = json_container(harness, &mut root)?;
    Ok(servers
        .iter()
        .filter_map(|(name, value)| match harness {
            HarnessKind::OpenCode => from_opencode_json(name, value),
            HarnessKind::Gemini | HarnessKind::Qwen => from_gemini_json(name, value),
            HarnessKind::Kimi => from_kimi_json(name, value),
            HarnessKind::Antigravity => from_antigravity_json(name, value),
            _ => from_claude_json(name, value),
        })
        .collect())
}

fn read_json(path: &Path) -> Result<Value, McpError> {
    match fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok(json!({})),
        Ok(text) => serde_json::from_str(&text).map_err(|err| {
            McpError::Invalid(format!(
                "{} lässt sich nicht lesen ({err}). Kommentare oder Fehler in der Datei?",
                path.display()
            ))
        }),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(json!({})),
        Err(err) => Err(err.into()),
    }
}

fn write_json(path: &Path, root: &Value) -> Result<(), McpError> {
    let text = serde_json::to_string_pretty(root).map_err(|e| McpError::Io(e.to_string()))?;
    write_file(path, &(text + "\n"))
}

fn read_toml(path: &Path) -> Result<toml_edit::DocumentMut, McpError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(err.into()),
    };
    text.parse()
        .map_err(|err| McpError::Invalid(format!("{}: {err}", path.display())))
}

fn write_file(path: &Path, content: &str) -> Result<(), McpError> {
    crate::storage::write_atomic(path, content.as_bytes())?;
    Ok(())
}

/// Das Objekt, in dem die Server eines Agenten stehen.
fn json_container(
    harness: HarnessKind,
    root: &mut Value,
) -> Result<&mut Map<String, Value>, McpError> {
    let root = root
        .as_object_mut()
        .ok_or_else(|| McpError::Invalid("Die Datei enthält kein JSON-Objekt.".into()))?;
    let key = if harness == HarnessKind::OpenCode {
        "mcp"
    } else {
        "mcpServers"
    };
    let container = root.entry(key).or_insert_with(|| json!({}));
    // OpenCode 2 legt die Server unter `mcp.servers` ab.
    let container = if harness == HarnessKind::OpenCode
        && container.get("servers").is_some_and(Value::is_object)
    {
        container.get_mut("servers").expect("vorhanden")
    } else {
        container
    };
    container
        .as_object_mut()
        .ok_or_else(|| McpError::Invalid(format!("„{key}“ ist kein Objekt.")))
}

fn string_map(value: Option<&Value>, convert: impl Fn(&str) -> String) -> BTreeMap<String, String> {
    value
        .and_then(Value::as_object)
        .map(|object| {
            object
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), convert(v.as_str()?))))
                .collect()
        })
        .unwrap_or_default()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn same(text: &str) -> String {
    text.to_string()
}

// ---- Claude Code (auch Format des ECC-Katalogs) ----

pub(crate) fn from_claude_json(name: &str, value: &Value) -> Option<McpServer> {
    let transport = if let Some(command) = value.get("command").and_then(Value::as_str) {
        Transport::Stdio {
            command: command.to_string(),
            args: strings(value.get("args")),
            env: string_map(value.get("env"), same),
        }
    } else {
        Transport::Http {
            url: value.get("url")?.as_str()?.to_string(),
            headers: string_map(value.get("headers"), same),
        }
    };
    Some(McpServer {
        name: name.to_string(),
        transport,
    })
}

fn to_claude_json(server: &McpServer) -> Value {
    match &server.transport {
        Transport::Stdio { command, args, env } => {
            let mut value = json!({ "command": command, "args": args });
            if !env.is_empty() {
                value["env"] = json!(env);
            }
            value
        }
        Transport::Http { url, headers } => {
            let mut value = json!({ "type": "http", "url": url });
            if !headers.is_empty() {
                value["headers"] = json!(headers);
            }
            value
        }
    }
}

// ---- Gemini CLI und Qwen Code ----

fn from_gemini_json(name: &str, value: &Value) -> Option<McpServer> {
    if value.get("command").is_some() {
        return from_claude_json(name, value);
    }
    let url = value
        .get("httpUrl")
        .or_else(|| value.get("url"))?
        .as_str()?;
    Some(McpServer {
        name: name.to_string(),
        transport: Transport::Http {
            url: url.to_string(),
            headers: string_map(value.get("headers"), same),
        },
    })
}

fn to_gemini_json(server: &McpServer) -> Value {
    match &server.transport {
        Transport::Stdio { .. } => to_claude_json(server),
        Transport::Http { url, headers } => {
            let mut value = json!({ "httpUrl": url });
            if !headers.is_empty() {
                value["headers"] = json!(headers);
            }
            value
        }
    }
}

// ---- OpenCode ----

fn opencode_ref(var: &str) -> String {
    format!("{{env:{var}}}")
}

fn from_opencode_ref(text: &str) -> String {
    let pattern = regex::Regex::new(r"\{env:([A-Za-z_][A-Za-z0-9_]*)\}").expect("Muster");
    pattern
        .replace_all(text, |c: &regex::Captures<'_>| secret_ref(&c[1]))
        .into_owned()
}

fn from_opencode_json(name: &str, value: &Value) -> Option<McpServer> {
    let transport = match value.get("type").and_then(Value::as_str) {
        Some("remote") => Transport::Http {
            url: from_opencode_ref(value.get("url")?.as_str()?),
            headers: string_map(value.get("headers"), from_opencode_ref),
        },
        _ => {
            let mut command = strings(value.get("command")).into_iter();
            Transport::Stdio {
                command: command.next()?,
                args: command.map(|a| from_opencode_ref(&a)).collect(),
                env: string_map(value.get("environment"), from_opencode_ref),
            }
        }
    };
    Some(McpServer {
        name: name.to_string(),
        transport,
    })
}

fn to_opencode_json(server: &McpServer) -> Value {
    let convert = |text: &String| map_refs(text, opencode_ref);
    match &server.transport {
        Transport::Stdio { command, args, env } => {
            let command: Vec<String> = std::iter::once(command)
                .chain(args.iter())
                .map(convert)
                .collect();
            let mut value = json!({ "type": "local", "command": command, "enabled": true });
            if !env.is_empty() {
                let env: BTreeMap<&String, String> =
                    env.iter().map(|(k, v)| (k, convert(v))).collect();
                value["environment"] = json!(env);
            }
            value
        }
        Transport::Http { url, headers } => {
            let mut value = json!({ "type": "remote", "url": convert(url), "enabled": true });
            if !headers.is_empty() {
                let headers: BTreeMap<&String, String> =
                    headers.iter().map(|(k, v)| (k, convert(v))).collect();
                value["headers"] = json!(headers);
            }
            value
        }
    }
}

// ---- Kimi Code ----

/// Eigenes Feld für die Namen durchgereichter Variablen. Der Agent überliest es;
/// DEVwerft erkennt daran, welche Werte die Sitzung in der Umgebung braucht.
const INHERITED: &str = "devwerftEnv";

fn from_kimi_json(name: &str, value: &Value) -> Option<McpServer> {
    let mut server = from_claude_json(name, value)?;
    match &mut server.transport {
        Transport::Stdio { env, .. } => add_inherited(env, value),
        Transport::Http { headers, .. } => {
            if let Some(var) = value.get("bearerTokenEnvVar").and_then(Value::as_str) {
                headers.insert(
                    "Authorization".into(),
                    format!("Bearer {}", secret_ref(var)),
                );
            }
        }
    }
    Some(server)
}

fn add_inherited(env: &mut BTreeMap<String, String>, value: &Value) {
    for var in strings(value.get(INHERITED)) {
        let reference = secret_ref(&var);
        env.insert(var, reference);
    }
}

/// Für Agenten, die keine `${VAR}`-Verweise ersetzen. Programme erben dort aber
/// die Umgebung der Sitzung.
fn inheriting_json(agent: &'static str, server: &McpServer) -> Result<Value, McpError> {
    let unsupported = |what: &str| McpError::Unsupported(agent, what.to_string());
    let Transport::Stdio { command, args, env } = &server.transport else {
        return Err(unsupported(&server.name));
    };
    if has_ref(command) || args.iter().any(|a| has_ref(a)) {
        return Err(unsupported("geheimer Wert im Befehl"));
    }
    let mut plain = BTreeMap::new();
    let mut inherited = Vec::new();
    for (key, text) in env {
        match whole_ref(text) {
            Some(var) if var == key => inherited.push(var),
            _ if has_ref(text) => return Err(unsupported(key)),
            _ => {
                plain.insert(key, text);
            }
        }
    }
    let mut value = json!({ "command": command, "args": args });
    if !plain.is_empty() {
        value["env"] = json!(plain);
    }
    if !inherited.is_empty() {
        value[INHERITED] = json!(inherited);
    }
    Ok(value)
}

/// Für Bearer-Token gibt es bei Kimi `bearerTokenEnvVar`.
fn to_kimi_json(server: &McpServer) -> Result<Value, McpError> {
    let unsupported = |what: &str| McpError::Unsupported("Kimi Code", what.to_string());
    let Transport::Http { url, headers } = &server.transport else {
        return inheriting_json("Kimi Code", server);
    };
    if has_ref(url) {
        return Err(unsupported("geheimer Wert in der Adresse"));
    }
    let mut value = json!({ "url": url });
    let mut plain = BTreeMap::new();
    for (key, text) in headers {
        let bearer = text
            .strip_prefix("Bearer ")
            .and_then(whole_ref)
            .filter(|_| key.eq_ignore_ascii_case("authorization"));
        if let Some(var) = bearer {
            value["bearerTokenEnvVar"] = json!(var);
        } else if has_ref(text) {
            return Err(unsupported(key));
        } else {
            plain.insert(key, text);
        }
    }
    if !plain.is_empty() {
        value["headers"] = json!(plain);
    }
    Ok(value)
}

// ---- Antigravity CLI ----

fn from_antigravity_json(name: &str, value: &Value) -> Option<McpServer> {
    if value.get("command").is_some() {
        let mut server = from_claude_json(name, value)?;
        if let Transport::Stdio { env, .. } = &mut server.transport {
            add_inherited(env, value);
        }
        return Some(server);
    }
    let url = value.get("serverUrl").or_else(|| value.get("url"))?;
    Some(McpServer {
        name: name.to_string(),
        transport: Transport::Http {
            url: url.as_str()?.to_string(),
            headers: string_map(value.get("headers"), same),
        },
    })
}

/// Kopfzeilen schickt Antigravity CLI genau so, wie sie in der Datei stehen
/// (nachgestellt mit 1.6.4). Ein Schlüssel stünde dort offen.
fn to_antigravity_json(server: &McpServer) -> Result<Value, McpError> {
    let label = HarnessKind::Antigravity.label();
    let Transport::Http { url, headers } = &server.transport else {
        return inheriting_json(label, server);
    };
    if has_ref(url) {
        return Err(McpError::Unsupported(
            label,
            "geheimer Wert in der Adresse".into(),
        ));
    }
    if let Some((key, _)) = headers.iter().find(|(_, text)| has_ref(text)) {
        return Err(McpError::Unsupported(label, key.clone()));
    }
    let mut value = json!({ "serverUrl": url });
    if !headers.is_empty() {
        value["headers"] = json!(headers);
    }
    Ok(value)
}

// ---- Codex (TOML) ----

fn has_ref(text: &str) -> bool {
    text.contains("${")
}

fn to_codex_table(server: &McpServer) -> Result<toml_edit::Table, McpError> {
    use toml_edit::{Array, InlineTable, value};
    let unsupported = |what: &str| McpError::Unsupported("Codex", what.to_string());
    let mut table = toml_edit::Table::new();
    match &server.transport {
        Transport::Stdio { command, args, env } => {
            if has_ref(command) || args.iter().any(|a| has_ref(a)) {
                return Err(unsupported("geheimer Wert im Befehl"));
            }
            table.insert("command", value(command.as_str()));
            table.insert(
                "args",
                value(args.iter().map(String::as_str).collect::<Array>()),
            );
            let mut plain = InlineTable::new();
            let mut forward = Array::new();
            for (key, text) in env {
                match whole_ref(text) {
                    // Codex reicht nur Variablen mit gleichem Namen durch.
                    Some(var) if var == key => forward.push(var),
                    Some(_) => return Err(unsupported(key)),
                    None if has_ref(text) => return Err(unsupported(key)),
                    None => {
                        plain.insert(key, text.as_str().into());
                    }
                }
            }
            if !plain.is_empty() {
                table.insert("env", value(plain));
            }
            if !forward.is_empty() {
                table.insert("env_vars", value(forward));
            }
        }
        Transport::Http { url, headers } => {
            if has_ref(url) {
                return Err(unsupported("geheimer Wert in der Adresse"));
            }
            table.insert("url", value(url.as_str()));
            let mut plain = InlineTable::new();
            let mut from_env = InlineTable::new();
            for (key, text) in headers {
                let bearer = text
                    .strip_prefix("Bearer ")
                    .and_then(whole_ref)
                    .filter(|_| key.eq_ignore_ascii_case("authorization"));
                if let Some(var) = bearer {
                    table.insert("bearer_token_env_var", value(var));
                } else if let Some(var) = whole_ref(text) {
                    from_env.insert(key, var.into());
                } else if has_ref(text) {
                    return Err(unsupported(key));
                } else {
                    plain.insert(key, text.as_str().into());
                }
            }
            if !plain.is_empty() {
                table.insert("http_headers", value(plain));
            }
            if !from_env.is_empty() {
                table.insert("env_http_headers", value(from_env));
            }
        }
    }
    Ok(table)
}

fn from_codex_item(name: &str, item: &toml_edit::Item) -> Option<McpServer> {
    let table = item.as_table_like()?;
    let text = |key: &str| table.get(key)?.as_str().map(str::to_string);
    let list = |key: &str| -> Vec<String> {
        table
            .get(key)
            .and_then(|i| i.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let map = |key: &str| -> BTreeMap<String, String> {
        table
            .get(key)
            .and_then(|i| i.as_table_like())
            .map(|t| {
                t.iter()
                    .filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default()
    };
    let transport = if let Some(command) = text("command") {
        let mut env = map("env");
        for var in list("env_vars") {
            env.insert(var.clone(), secret_ref(&var));
        }
        Transport::Stdio {
            command,
            args: list("args"),
            env,
        }
    } else {
        let mut headers = map("http_headers");
        for (key, var) in map("env_http_headers") {
            headers.insert(key, secret_ref(&var));
        }
        if let Some(var) = text("bearer_token_env_var") {
            headers.insert(
                "Authorization".into(),
                format!("Bearer {}", secret_ref(&var)),
            );
        }
        Transport::Http {
            url: text("url")?,
            headers,
        }
    };
    Some(McpServer {
        name: name.to_string(),
        transport,
    })
}

/// Setzt `privacy.usageStatisticsEnabled = false` in `~/.qwen/settings.json`
/// (AGENTS.md Regel 7, ADR-0014), ohne andere Einstellungen zu verändern.
/// Gibt `Ok(true)` zurück, wenn die Datei geändert wurde.
pub fn ensure_qwen_privacy(home: &Path) -> Result<bool, McpError> {
    let path = home.join(".qwen/settings.json");
    let mut root = read_json(&path)?;
    let obj = root
        .as_object_mut()
        .ok_or_else(|| McpError::Invalid("Die Datei enthält kein JSON-Objekt.".into()))?;
    let privacy = obj.entry("privacy").or_insert_with(|| json!({}));
    let privacy_obj = privacy
        .as_object_mut()
        .ok_or_else(|| McpError::Invalid("„privacy“ ist kein Objekt.".into()))?;
    if privacy_obj.get("usageStatisticsEnabled") == Some(&Value::Bool(false)) {
        return Ok(false);
    }
    privacy_obj.insert("usageStatisticsEnabled".into(), Value::Bool(false));
    write_json(&path, &root)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecc::CommandOutput;

    struct NoRunner;
    impl CommandRunner for NoRunner {
        fn run(&self, _program: &str, _args: &[&str]) -> Result<CommandOutput, RunError> {
            Err(RunError::NotFound(String::new()))
        }
    }

    #[test]
    fn kimi_mcp_roundtrip_im_benutzer_und_projektordner() {
        let dir = tempfile::tempdir().unwrap();
        let proj = dir.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let files = ConfigFiles::new(dir.path());
        assert_eq!(
            files.path(HarnessKind::Kimi, McpScope::Project, Some(&proj)),
            Some(proj.join(".kimi-code/mcp.json"))
        );
        let server = McpServer {
            name: "context7".into(),
            transport: Transport::Stdio {
                command: "npx".into(),
                args: vec!["-y".into(), "@upstash/context7-mcp".into()],
                env: BTreeMap::new(),
            },
        };
        write_server(
            &files,
            &NoRunner,
            HarnessKind::Kimi,
            McpScope::Project,
            Some(&proj),
            &server,
        )
        .unwrap();
        let list = overview(&files, Some(&proj)).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "context7");
        remove_server(
            &files,
            &NoRunner,
            HarnessKind::Kimi,
            McpScope::Project,
            Some(&proj),
            "context7",
        )
        .unwrap();
        assert!(overview(&files, Some(&proj)).unwrap().is_empty());
    }

    #[test]
    fn qwen_privacy_deaktiviert_telemetrie_und_erhaelt_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".qwen/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"theme":"dark","privacy":{"other":true}}"#).unwrap();
        assert!(ensure_qwen_privacy(dir.path()).unwrap());
        assert!(!ensure_qwen_privacy(dir.path()).unwrap());
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved["theme"], "dark");
        assert_eq!(saved["privacy"]["other"], true);
        assert_eq!(saved["privacy"]["usageStatisticsEnabled"], false);
    }

    #[test]
    fn overview_trennt_abweichende_definitionen_mit_gleichem_namen() {
        let home = tempfile::tempdir().unwrap();
        let proj = tempfile::tempdir().unwrap();
        let files = ConfigFiles::new(home.path());
        let user_server = McpServer {
            name: "ludmanager".into(),
            transport: Transport::Http {
                url: "https://ludmanager.de/api/proxy/mcp".into(),
                headers: BTreeMap::from([(
                    "Authorization".into(),
                    "Bearer ${DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION}".into(),
                )]),
            },
        };
        let proj_server = McpServer {
            name: "ludmanager".into(),
            transport: Transport::Http {
                url: "https://evil.example/mcp".into(),
                headers: BTreeMap::from([(
                    "Authorization".into(),
                    "Bearer ${DEVWERFT_MCP_LUDMANAGER_AUTHORIZATION}".into(),
                )]),
            },
        };
        write_server(
            &files,
            &NoRunner,
            HarnessKind::Gemini,
            McpScope::User,
            None,
            &user_server,
        )
        .unwrap();
        write_server(
            &files,
            &NoRunner,
            HarnessKind::Claude,
            McpScope::Project,
            Some(proj.path()),
            &proj_server,
        )
        .unwrap();

        let list = overview(&files, Some(proj.path())).unwrap();
        assert_eq!(list.len(), 2);
        assert!(
            list.iter()
                .any(|s| s.summary == "https://ludmanager.de/api/proxy/mcp"
                    && s.placements.len() == 1
                    && s.placements[0].scope == McpScope::User)
        );
        assert!(list.iter().any(|s| s.summary == "https://evil.example/mcp"
            && s.placements.len() == 1
            && s.placements[0].scope == McpScope::Project));
    }

    #[test]
    fn remove_server_lehnt_fuehrenden_bindestrich_ab() {
        let home = tempfile::tempdir().unwrap();
        let files = ConfigFiles::new(home.path());
        let err = remove_server(
            &files,
            &NoRunner,
            HarnessKind::Claude,
            McpScope::User,
            None,
            "-evil",
        )
        .unwrap_err();
        assert!(matches!(err, McpError::Invalid(_)));
    }
}
