//! Sicherheits-Scan: bekannte Schwachstellen in Abhängigkeiten (OSV-Datenbank)
//! und versehentlich eingecheckte Zugangsdaten. An osv.dev gehen nur Paketnamen
//! und Versionen, nie Code.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::lockfiles::LockedPackage;
use crate::forge::{ForgeError, HttpClient, HttpRequest, Method};
use crate::git::{GitError, Repo};

const OSV_API: &str = "https://api.osv.dev/v1";
const BATCH: usize = 500;
/// Obergrenze für Detailabfragen, damit riesige Lockfiles den Scan nicht lähmen.
const MAX_DETAILS: usize = 200;
/// So viele Seiten einer Antwort werden höchstens geholt.
const MAX_PAGES: usize = 20;
const MAX_FILE_SIZE: u64 = 1024 * 1024;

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

/// Kennungen aller Einträge der OSV-Datenbank zu diesen Paketen: Paket-Index und
/// Kennung.
fn database_hits<H: HttpClient + ?Sized>(
    packages: &[LockedPackage],
    http: &H,
) -> Result<Vec<(usize, String)>, ForgeError> {
    let mut hits: Vec<(usize, String)> = Vec::new();
    for (chunk_no, chunk) in packages.chunks(BATCH).enumerate() {
        // Offene Anfragen: Paket-Index und Seite. OSV teilt lange Antworten auf,
        // die Treffer können dann ganz auf der nächsten Seite stehen.
        let mut open: Vec<(usize, Option<String>)> = (0..chunk.len()).map(|i| (i, None)).collect();
        for _ in 0..MAX_PAGES {
            if open.is_empty() {
                break;
            }
            let queries: Vec<_> = open
                .iter()
                .map(|(i, page)| {
                    let p = &chunk[*i];
                    let mut query = json!({
                        "package": {"name": p.name, "ecosystem": p.ecosystem},
                        "version": p.version,
                    });
                    if let Some(page) = page {
                        query["page_token"] = json!(page);
                    }
                    query
                })
                .collect();
            let body = json!({ "queries": queries }).to_string();
            let response: BatchResponse = post(http, &format!("{OSV_API}/querybatch"), body)?;
            if response.results.len() != open.len() {
                return Err(ForgeError::InvalidResponse(format!(
                    "{} Antworten auf {} Anfragen",
                    response.results.len(),
                    open.len()
                )));
            }
            let mut next = Vec::new();
            for ((i, _), result) in open.into_iter().zip(response.results) {
                for vuln in result.vulns {
                    hits.push((chunk_no * BATCH + i, vuln.id));
                }
                if let Some(page) = result.next_page_token.filter(|p| !p.is_empty()) {
                    next.push((i, Some(page)));
                }
            }
            open = next;
        }
        if !open.is_empty() {
            return Err(ForgeError::InvalidResponse(
                "Die Datenbank liefert kein Ende der Trefferliste".into(),
            ));
        }
    }
    Ok(hits)
}

/// Pakete, die als Schadsoftware gemeldet sind: Paket-Index und Kennung.
pub(super) fn find_malware<H: HttpClient + ?Sized>(
    packages: &[LockedPackage],
    http: &H,
) -> Result<Vec<(usize, String)>, ForgeError> {
    let mut hits = database_hits(packages, http)?;
    hits.retain(|(_, id)| id.starts_with("MAL-"));
    Ok(hits)
}

/// Fragt die OSV-Datenbank nach bekannten Schwachstellen.
pub fn find_vulnerabilities<H: HttpClient + ?Sized>(
    packages: &[LockedPackage],
    http: &H,
) -> Result<Vec<Vulnerability>, ForgeError> {
    let hits = database_hits(packages, http)?;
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

/// Ersetzt alles, was nach Zugangsdaten aussieht, restlos durch `mark`.
pub fn mask_secrets(text: &str, mark: &str) -> String {
    RULES.iter().fold(text.to_string(), |text, rule| {
        rule.pattern.replace_all(&text, mark).into_owned()
    })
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

#[derive(Deserialize)]
struct BatchResponse {
    #[serde(default)]
    results: Vec<BatchResult>,
}

#[derive(Deserialize)]
struct BatchResult {
    #[serde(default)]
    vulns: Vec<VulnRef>,
    #[serde(default)]
    next_page_token: Option<String>,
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
pub(super) fn version_key(version: &str) -> Vec<u64> {
    version
        .trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn get<T: serde::de::DeserializeOwned, H: HttpClient + ?Sized>(
    http: &H,
    url: &str,
) -> Result<T, ForgeError> {
    request(http, Method::Get, url, None)
}

fn post<T: serde::de::DeserializeOwned, H: HttpClient + ?Sized>(
    http: &H,
    url: &str,
    body: String,
) -> Result<T, ForgeError> {
    request(http, Method::Post, url, Some(body))
}

pub(super) fn request<T: serde::de::DeserializeOwned, H: HttpClient + ?Sized>(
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
