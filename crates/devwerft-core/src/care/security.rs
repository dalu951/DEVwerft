//! Sicherheits-Scan: bekannte Schwachstellen in Abhängigkeiten (OSV-Datenbank)
//! und versehentlich eingecheckte Zugangsdaten. An osv.dev gehen nur Paketnamen
//! und Versionen, nie Code.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::ecosystem::{Ecosystem, Project};
use crate::forge::{ForgeError, HttpClient, HttpRequest, Method};
use crate::git::{GitError, Repo};

const OSV_API: &str = "https://api.osv.dev/v1";
const BATCH: usize = 500;
/// Obergrenze für Detailabfragen, damit riesige Lockfiles den Scan nicht lähmen.
const MAX_DETAILS: usize = 200;
const MAX_FILE_SIZE: u64 = 1024 * 1024;

/// Ein Paket aus einer Sperrdatei.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct LockedPackage {
    /// Ökosystem-Name wie bei OSV: `crates.io`, `npm`, `Go`, `PyPI`.
    pub ecosystem: String,
    pub name: String,
    pub version: String,
    /// Sperrdatei relativ zur Wurzel.
    pub file: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Severity {
    Critical,
    High,
    Moderate,
    Low,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vulnerability {
    pub id: String,
    pub aliases: Vec<String>,
    pub summary: String,
    pub severity: Severity,
    pub package: String,
    pub version: String,
    pub file: String,
    /// Kleinste Version, die das Problem behebt, falls bekannt.
    pub fixed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretFinding {
    pub file: String,
    pub line: usize,
    pub rule: String,
    /// Fundstelle mit unkenntlich gemachtem Geheimnis.
    pub preview: String,
}

/// Liest die Pakete aller Sperrdateien der erkannten Projekte.
pub fn locked_packages(root: &Path, projects: &[Project]) -> Vec<LockedPackage> {
    let mut out = BTreeSet::new();
    for project in projects {
        let dir = root.join(&project.dir);
        let rel = |file: &str| {
            if project.dir.is_empty() {
                file.to_string()
            } else {
                format!("{}/{file}", project.dir)
            }
        };
        let read = |file: &str| fs::read_to_string(dir.join(file)).ok();
        match project.ecosystem {
            Ecosystem::Cargo => {
                if let Some(text) = read("Cargo.lock") {
                    out.extend(parse_cargo_lock(&text, &rel("Cargo.lock")));
                }
            }
            Ecosystem::Npm => {
                if let Some(text) = read("package-lock.json") {
                    out.extend(parse_package_lock(&text, &rel("package-lock.json")));
                }
            }
            Ecosystem::Go => {
                if let Some(text) = read("go.mod") {
                    out.extend(parse_go_mod(&text, &rel("go.mod")));
                }
            }
            Ecosystem::Python => {
                if let Some(text) = read("requirements.txt") {
                    out.extend(parse_requirements(&text, &rel("requirements.txt")));
                }
            }
            _ => {}
        }
    }
    out.into_iter().collect()
}

/// Fragt die OSV-Datenbank nach bekannten Schwachstellen.
pub fn find_vulnerabilities<H: HttpClient>(
    packages: &[LockedPackage],
    http: &H,
) -> Result<Vec<Vulnerability>, ForgeError> {
    // Paket-Index → IDs der Schwachstellen
    let mut hits: Vec<(usize, String)> = Vec::new();
    for (chunk_no, chunk) in packages.chunks(BATCH).enumerate() {
        let queries: Vec<_> = chunk
            .iter()
            .map(|p| json!({"package": {"name": p.name, "ecosystem": p.ecosystem}, "version": p.version}))
            .collect();
        let body = json!({ "queries": queries }).to_string();
        let response: BatchResponse = post(http, &format!("{OSV_API}/querybatch"), body)?;
        for (i, result) in response.results.into_iter().enumerate() {
            for vuln in result.vulns {
                hits.push((chunk_no * BATCH + i, vuln.id));
            }
        }
    }

    let ids: BTreeSet<&String> = hits.iter().map(|(_, id)| id).collect();
    let mut details: BTreeMap<String, OsvVuln> = BTreeMap::new();
    for id in ids.into_iter().take(MAX_DETAILS) {
        let vuln: OsvVuln = get(http, &format!("{OSV_API}/vulns/{id}"))?;
        details.insert(id.clone(), vuln);
    }

    let mut list: Vec<Vulnerability> = hits
        .into_iter()
        .map(|(index, id)| {
            let package = &packages[index];
            let detail = details.get(&id);
            Vulnerability {
                summary: detail
                    .and_then(|d| d.summary.clone().or_else(|| d.details.clone()))
                    .map(|s| s.lines().next().unwrap_or_default().to_string())
                    .unwrap_or_default(),
                aliases: detail.map(|d| d.aliases.clone()).unwrap_or_default(),
                severity: detail.map(OsvVuln::severity).unwrap_or(Severity::Unknown),
                fixed: detail.and_then(|d| d.fixed_for(&package.name, &package.version)),
                id,
                package: package.name.clone(),
                version: package.version.clone(),
                file: package.file.clone(),
            }
        })
        .collect();
    list.sort_by(|a, b| (a.severity, &a.package, &a.id).cmp(&(b.severity, &b.package, &b.id)));
    Ok(list)
}

/// Durchsucht alle versionierten Dateien nach typischen Zugangsdaten.
pub fn find_secrets(repo: &Repo) -> Result<Vec<SecretFinding>, GitError> {
    let root = repo.info()?.root;
    let mut findings = Vec::new();
    for file in repo.tracked_files()? {
        let path = root.join(&file);
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_FILE_SIZE {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue; // Binärdatei
        };
        findings.extend(scan_text(&file, &text));
    }
    Ok(findings)
}

struct Rule {
    name: &'static str,
    pattern: Regex,
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let rule = |name, pattern: &str| Rule {
        name,
        pattern: Regex::new(pattern).expect("gültiges Muster"),
    };
    vec![
        rule(
            "Privater Schlüssel",
            r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY(?: BLOCK)?-----",
        ),
        rule("AWS-Zugangsschlüssel", r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
        rule(
            "GitHub-Token",
            r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{60,})\b",
        ),
        rule("GitLab-Token", r"\bglpat-[A-Za-z0-9_\-]{20,}\b"),
        rule("Slack-Token", r"\bxox[abposr]-[A-Za-z0-9-]{10,}\b"),
        rule("Stripe-Schlüssel", r"\b[sr]k_live_[A-Za-z0-9]{20,}\b"),
        rule("Google-API-Schlüssel", r"\bAIza[0-9A-Za-z_\-]{35}\b"),
        rule("Anthropic-Schlüssel", r"\bsk-ant-[A-Za-z0-9_\-]{20,}\b"),
        rule("OpenAI-Schlüssel", r"\bsk-(?:proj-)?[A-Za-z0-9_\-]{32,}\b"),
        rule("npm-Token", r"\bnpm_[A-Za-z0-9]{36}\b"),
        rule(
            "Zugangsdaten im Klartext",
            r#"(?i)\b(?:password|passwd|passwort|secret|api_?key|access_?token)\b\s*[:=]\s*["']([^"'\s$<{]{8,})["']"#,
        ),
    ]
});

/// Durchsucht den Text einer Datei. Wird auch vom geführten Ablauf genutzt.
pub fn scan_text(file: &str, text: &str) -> Vec<SecretFinding> {
    let mut out = Vec::new();
    for (no, line) in text.lines().enumerate() {
        if line.len() > 2000 || line.contains("devwerft:ignore") {
            continue;
        }
        for rule in RULES.iter() {
            // Bei Regeln mit Gruppe ist nur der Wert geheim, nicht der Schlüsselname.
            if let Some(m) = rule
                .pattern
                .captures(line)
                .and_then(|c| c.get(1).or_else(|| c.get(0)))
            {
                out.push(SecretFinding {
                    file: file.to_string(),
                    line: no + 1,
                    rule: rule.name.to_string(),
                    preview: redact(line, m.start(), m.end()),
                });
                break;
            }
        }
    }
    out
}

/// Zeigt höchstens die ersten vier Zeichen des Treffers.
fn redact(line: &str, start: usize, end: usize) -> String {
    let secret = &line[start..end];
    let shown: String = secret.chars().take(4).collect();
    let line = format!("{}{shown}••••••{}", &line[..start], &line[end..]);
    let trimmed = line.trim();
    if trimmed.chars().count() > 120 {
        format!("{}…", trimmed.chars().take(120).collect::<String>())
    } else {
        trimmed.to_string()
    }
}

fn parse_cargo_lock(text: &str, file: &str) -> Vec<LockedPackage> {
    let mut out = Vec::new();
    for block in text.split("[[package]]").skip(1) {
        let field = |key: &str| {
            block.lines().find_map(|l| {
                let (k, v) = l.split_once('=')?;
                (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
            })
        };
        // Nur Pakete aus einer Registry, nicht die eigenen Workspace-Crates.
        let from_registry = field("source").is_some_and(|s| s.starts_with("registry+"));
        if let (true, Some(name), Some(version)) = (from_registry, field("name"), field("version"))
        {
            out.push(LockedPackage {
                ecosystem: "crates.io".into(),
                name,
                version,
                file: file.into(),
            });
        }
    }
    out
}

fn parse_package_lock(text: &str, file: &str) -> Vec<LockedPackage> {
    #[derive(Deserialize)]
    struct Lock {
        #[serde(default)]
        packages: BTreeMap<String, Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        version: Option<String>,
        #[serde(default)]
        link: bool,
    }
    let Ok(lock) = serde_json::from_str::<Lock>(text) else {
        return Vec::new();
    };
    lock.packages
        .into_iter()
        .filter(|(path, entry)| !path.is_empty() && !entry.link)
        .filter_map(|(path, entry)| {
            let name = path.rsplit_once("node_modules/")?.1.to_string();
            Some(LockedPackage {
                ecosystem: "npm".into(),
                name,
                version: entry.version?,
                file: file.into(),
            })
        })
        .collect()
}

fn parse_go_mod(text: &str, file: &str) -> Vec<LockedPackage> {
    let mut out = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or_default().trim();
        let spec = if line.starts_with("require (") {
            in_block = true;
            continue;
        } else if in_block && line == ")" {
            in_block = false;
            continue;
        } else if in_block {
            line
        } else if let Some(rest) = line.strip_prefix("require ") {
            rest
        } else {
            continue;
        };
        let mut parts = spec.split_whitespace();
        if let (Some(name), Some(version)) = (parts.next(), parts.next()) {
            out.push(LockedPackage {
                ecosystem: "Go".into(),
                name: name.into(),
                version: version.trim_start_matches('v').into(),
                file: file.into(),
            });
        }
    }
    out
}

fn parse_requirements(text: &str, file: &str) -> Vec<LockedPackage> {
    text.lines()
        .filter_map(|line| {
            let line = line.split('#').next()?.split(';').next()?.trim();
            let (name, version) = line.split_once("==")?;
            let name = name.split('[').next()?.trim();
            (!name.is_empty()).then(|| LockedPackage {
                ecosystem: "PyPI".into(),
                name: name.to_lowercase(),
                version: version.trim().into(),
                file: file.into(),
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct BatchResponse {
    #[serde(default)]
    results: Vec<BatchResult>,
}

#[derive(Deserialize)]
struct BatchResult {
    #[serde(default)]
    vulns: Vec<VulnRef>,
}

#[derive(Deserialize)]
struct VulnRef {
    id: String,
}

#[derive(Deserialize)]
struct OsvVuln {
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    details: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    database_specific: Option<serde_json::Value>,
    #[serde(default)]
    affected: Vec<OsvAffected>,
}

#[derive(Deserialize)]
struct OsvAffected {
    #[serde(default)]
    package: Option<OsvPackage>,
    #[serde(default)]
    ranges: Vec<OsvRange>,
}

#[derive(Deserialize)]
struct OsvPackage {
    name: String,
}

#[derive(Deserialize)]
struct OsvRange {
    #[serde(default)]
    events: Vec<serde_json::Value>,
}

impl OsvVuln {
    fn severity(&self) -> Severity {
        let label = self
            .database_specific
            .as_ref()
            .and_then(|d| d.get("severity"))
            .and_then(|s| s.as_str())
            .unwrap_or_default()
            .to_ascii_uppercase();
        match label.as_str() {
            "CRITICAL" => Severity::Critical,
            "HIGH" => Severity::High,
            "MODERATE" | "MEDIUM" => Severity::Moderate,
            "LOW" => Severity::Low,
            _ => Severity::Unknown,
        }
    }

    /// Kleinste behebende Version oberhalb der installierten.
    fn fixed_for(&self, package: &str, current: &str) -> Option<String> {
        self.affected
            .iter()
            .filter(|a| a.package.as_ref().is_none_or(|p| p.name == package))
            .flat_map(|a| &a.ranges)
            .flat_map(|r| &r.events)
            .filter_map(|e| e.get("fixed")?.as_str())
            .map(|v| v.trim_start_matches('v').to_string())
            .filter(|v| version_key(v) > version_key(current))
            .min_by(|a, b| version_key(a).cmp(&version_key(b)))
    }
}

/// Grober Versionsvergleich über die Zahlen vor einem Vorab-Kennzeichen.
fn version_key(version: &str) -> Vec<u64> {
    version
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn get<T: serde::de::DeserializeOwned, H: HttpClient>(
    http: &H,
    url: &str,
) -> Result<T, ForgeError> {
    request(http, Method::Get, url, None)
}

fn post<T: serde::de::DeserializeOwned, H: HttpClient>(
    http: &H,
    url: &str,
    body: String,
) -> Result<T, ForgeError> {
    request(http, Method::Post, url, Some(body))
}

fn request<T: serde::de::DeserializeOwned, H: HttpClient>(
    http: &H,
    method: Method,
    url: &str,
    body: Option<String>,
) -> Result<T, ForgeError> {
    let mut headers = vec![
        ("Accept".to_string(), "application/json".to_string()),
        (
            "User-Agent".to_string(),
            concat!("Devwerft/", env!("CARGO_PKG_VERSION")).to_string(),
        ),
    ];
    if body.is_some() {
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
    }
    let response = http.send(HttpRequest {
        method,
        url: url.to_string(),
        headers,
        body,
    })?;
    if !(200..300).contains(&response.status) {
        return Err(ForgeError::Api {
            status: response.status,
            message: response.body.chars().take(200).collect(),
        });
    }
    serde_json::from_str(&response.body).map_err(|e| ForgeError::InvalidResponse(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_lock_liest_nur_registry_pakete() {
        let text = r#"version = 4

[[package]]
name = "app"
version = "0.1.0"

[[package]]
name = "serde"
version = "1.0.200"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "abc"
"#;
        let list = parse_cargo_lock(text, "Cargo.lock");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "serde");
        assert_eq!(list[0].version, "1.0.200");
    }

    #[test]
    fn package_lock_liest_verschachtelte_pakete() {
        let text = r#"{"packages": {
            "": {"name": "shop"},
            "node_modules/lodash": {"version": "4.17.15"},
            "node_modules/a/node_modules/@scope/b": {"version": "1.0.0"},
            "node_modules/lokal": {"link": true}
        }}"#;
        let names: Vec<_> = parse_package_lock(text, "package-lock.json")
            .into_iter()
            .map(|p| format!("{}@{}", p.name, p.version))
            .collect();
        assert_eq!(names, vec!["@scope/b@1.0.0", "lodash@4.17.15"]);
    }

    #[test]
    fn go_mod_und_requirements() {
        let go = "module x\n\nrequire golang.org/x/net v0.1.0\nrequire (\n\tgithub.com/a/b v1.2.3 // indirect\n)\n";
        let list = parse_go_mod(go, "go.mod");
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].version, "1.2.3");

        let req = "Django[argon2]==4.2.0 ; python_version > '3'\nrequests>=2\n# kommentar\n";
        let list = parse_requirements(req, "requirements.txt");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "django");
    }

    #[test]
    fn geheimnisse_werden_gefunden_und_unkenntlich() {
        let text = format!(
            "let a = 1;\nconst token = \"ghp_{}\";\n-----BEGIN OPENSSH PRIVATE KEY-----\npassword = \"${{SECRET}}\"\n",
            "a".repeat(36)
        );
        let found = scan_text("src/main.rs", &text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].rule, "GitHub-Token");
        assert_eq!(found[0].line, 2);
        assert!(found[0].preview.contains("ghp_••••••"));
        assert!(!found[0].preview.contains("aaaa"));
        assert_eq!(found[1].rule, "Privater Schlüssel");
    }

    #[test]
    fn bei_klartext_bleibt_der_name_sichtbar() {
        let found = scan_text("app.toml", "api_key = \"abcdefghijkl\"\n");
        assert_eq!(found[0].rule, "Zugangsdaten im Klartext");
        assert_eq!(found[0].preview, "api_key = \"abcd••••••\"");
    }

    #[test]
    fn markierte_zeilen_werden_uebersprungen() {
        let text = "key = \"AKIAABCDEFGHIJKLMNOP\" # devwerft:ignore\n";
        assert!(scan_text("x", text).is_empty());
    }

    #[test]
    fn versionen_werden_numerisch_verglichen() {
        assert!(version_key("4.17.19") > version_key("4.17.15"));
        assert!(version_key("1.10.0") > version_key("1.9.9"));
        assert!(version_key("v2.0.0-beta") > version_key("1.0"));
    }
}
