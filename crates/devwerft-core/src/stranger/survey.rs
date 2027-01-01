//! Was im gesicherten Stand über Daten und Zugänge steht.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use regex::Regex;

use super::rules::{FILES, Level, Rules};
use super::{Audience, Doubt, Exposure, Place, Report};
use crate::url::{is_loopback_host, url_host_strict, validate_http_url};

/// Ab so vielen verschiedenen Mailadressen sieht eine Datei nach Personen aus.
const MANY_PEOPLE: usize = 3;
const MAX_ROUTES: usize = 40;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("gültiges Muster")
}

static JWT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\beyJ[A-Za-z0-9_-]+\.(eyJ[A-Za-z0-9_-]+)\.[A-Za-z0-9_-]+"));
static PUBLISHABLE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\bsb_publishable_[A-Za-z0-9_-]{10,}"));
static SECRET: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bsb_secret_[A-Za-z0-9_-]{10,}"));
static HOSTED: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"https://[a-z0-9-]+\.supabase\.(?:co|in|red)\b"));
static LOCAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"http://(?:127\.0\.0\.1|localhost):\d+"));
/// Adresse und Schlüssel stehen nebeneinander, etwa in `createClient(a, b)`.
static PAIR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"["'`](https?://[^"'`\s]+)["'`][^"'`]{0,40}["'`](?:eyJ[A-Za-z0-9_-]+\.|sb_publishable_)"#,
    )
});
static FROM: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"([\w$]*)\s*\.from\(\s*["'`]([A-Za-z_]\w*)["'`]\s*\)"#));
static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"[A-Za-z0-9._%+-]+@([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,})")
});
/// So nennen gebräuchliche Bausteine Adressen, die etwas ausgeben. Die Aufrufe
/// aus der Seite sehen genauso aus.
static ROUTES: LazyLock<[Regex; 4]> = LazyLock::new(|| {
    [
        pattern(r#"\.(?:get|GET|route)\(\s*["'`](/[^"'`\s]*)["'`]"#),
        pattern(r#"\bfetch\(\s*["'`](/[^"'`\s$?#]*)"#),
        pattern(r#"HandleFunc\(\s*["`](?:GET )?(/[^"`\s]*)["`]"#),
        pattern(r#"(?:url|path|pathname)\s*===?\s*["'`](/[^"'`\s]*)["'`]"#),
    ]
});
/// Jede Adresse samt Methode, auf dem Server und beim Aufruf aus der Seite.
static CALLS: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [
        pattern(r#"\.(get|post|put|patch|delete)\(\s*["'`](/[^"'`\s]*)["'`]"#),
        pattern(r#"["'`](GET|POST|PUT|PATCH|DELETE)["'`]\s*,\s*["'`](/[^"'`\s]*)["'`]"#),
    ]
});
static INSERTED: LazyLock<Regex> = LazyLock::new(|| pattern(r"\$\{[^}]*\}"));
static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"["'`](/[\w/-]*?(?:(register|registrieren|sign-?up)|(login|sign-?in|anmelden)))["'`]"#,
    )
});
/// Ein Abruf dieser Adressen könnte etwas verändern.
static RISKY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)logout|sign-?out|abmelden|delete|remove|l(?:ö|oe)sch|reset|clear|restart|shutdown",
    )
});

/// Dienste, bei denen die Seite ebenfalls direkt mit der Datenbank spricht.
const OTHERS: [(&str, &str); 7] = [
    ("firebase", "Firebase"),
    ("pocketbase", "PocketBase"),
    ("appwrite", "Appwrite"),
    ("convex", "Convex"),
    ("@instantdb/core", "InstantDB"),
    ("@instantdb/react", "InstantDB"),
    ("@nhost/nhost-js", "Nhost"),
];

/// Dieselben Dienste, wenn sie ohne Paketverwaltung geladen werden.
static LOADED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"https://[^"'\s]+/(firebase|pocketbase|appwrite|convex)(?:js)?[@/]"#)
});

/// Zugang, den jeder Besucher mit der Seite bekommt.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Backend {
    pub url: String,
    pub key: String,
}

/// Der Schlüssel ist öffentlich, gehört aber trotzdem in kein Protokoll.
impl std::fmt::Debug for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Backend").field("url", &self.url).finish()
    }
}

/// Eigener Server: was er ausgibt und wo man ein Konto bekommt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Server {
    pub routes: Vec<String>,
    /// Methode und Adresse, Platzhalter als `:name`. Für die Probe in der
    /// Wegwerf-Datenbank, dort darf alles gefragt werden.
    pub calls: Vec<(String, String)>,
    pub register: Option<String>,
    pub login: Option<String>,
}

/// Ergebnis des Lesens. `report` ist schon ohne Nachsehen gültig.
#[derive(Debug, Clone, Default)]
pub struct Survey {
    pub report: Report,
    pub(super) backend: Option<Backend>,
    /// Tabellen und Sichten, nach denen gefragt werden kann.
    pub(super) tables: Vec<String>,
    pub(super) server: Option<Server>,
}

impl Survey {
    /// Ein früheres Ergebnis ohne das Wissen, wo sich nachsehen ließe.
    pub(crate) fn known(report: Report) -> Self {
        Self {
            report,
            ..Self::default()
        }
    }

    /// Gibt es Adressen zum Anmelden oder Registrieren?
    pub fn has_accounts(&self) -> bool {
        self.server
            .as_ref()
            .is_some_and(|s| s.login.is_some() || s.register.is_some())
    }

    /// Muss für ein vollständiges Bild das Produkt laufen?
    pub fn wants_server(&self) -> bool {
        self.server.is_some()
    }
}

fn role(jwt_payload: &str) -> Option<String> {
    let bytes = URL_SAFE_NO_PAD.decode(jwt_payload).ok()?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    json["role"].as_str().map(str::to_string)
}

/// Steht hier ein Schlüssel, der alle Regeln der Datenbank umgeht?
pub(crate) fn master_key(text: &str) -> bool {
    SECRET.is_match(text)
        || JWT
            .captures_iter(text)
            .any(|c| role(&c[1]).as_deref() == Some("service_role"))
}

fn public_key(text: &str) -> Option<String> {
    PUBLISHABLE
        .find(text)
        .map(|m| m.as_str().to_string())
        .or_else(|| {
            JWT.captures_iter(text)
                .find(|c| role(&c[1]).as_deref() == Some("anon"))
                .map(|c| c[0].to_string())
        })
}

fn backend<'a>(texts: impl Iterator<Item = &'a str> + Clone) -> (bool, Option<Backend>) {
    let key = texts.clone().find_map(public_key);
    let find = |p: &'static Regex| {
        texts.clone().find_map(|t| {
            p.captures(t)
                .map(|c| c.get(1).or(c.get(0)).map_or("", |m| m.as_str()))
        })
    };
    let hosted = find(&HOSTED);
    let used = key.is_some() || hosted.is_some();
    let access = key.and_then(|key| {
        let url = find(&PAIR).or(hosted).or_else(|| find(&LOCAL))?;
        let url = validate_http_url(url, false, false).ok()?;
        Some(Backend { url, key })
    });
    (used, access)
}

/// `files` sind alle Dateien des Stands in `dir`, `site` die Texte der fertigen
/// Seite, `needs_server` sagt, ob sie einen eigenen Server anspricht.
pub fn survey(dir: &Path, files: &[&str], site: &[(&str, String)], needs_server: bool) -> Survey {
    let read = |path: &str| -> Option<String> {
        let file = dir.join(path);
        // Verlinkungen könnten aus dem Projekt hinausführen.
        let meta = std::fs::symlink_metadata(&file).ok()?;
        (meta.is_file() && meta.len() <= 2 * 1024 * 1024)
            .then(|| std::fs::read_to_string(&file).ok())?
    };
    let mut exposures: Vec<Exposure> = site.iter().filter_map(|(p, t)| personal(p, t)).collect();
    let mut doubts = BTreeSet::new();

    let packages: serde_json::Value = read("package.json")
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let depends = |name: &str| packages["dependencies"].get(name).is_some();
    let texts = || site.iter().map(|(_, text)| text.as_str());
    let sources: Vec<String> = files
        .iter()
        .filter(|p| code(p))
        .filter_map(|p| read(p))
        .collect();

    let (used, access) = backend(texts());
    let sql = sql_files(files);
    let supabase =
        used || depends("@supabase/supabase-js") || sql.iter().any(|p| p.starts_with("supabase/"));
    let mut tables = Vec::new();
    if supabase {
        let sql: Vec<String> = sql.into_iter().filter_map(read).collect();
        let rules = Rules::read(sql.iter().map(String::as_str));
        let known: BTreeMap<&str, _> = rules.access().collect();
        for (name, access) in &known {
            let uploads = *name == FILES;
            // Andere Bereiche gibt die Schnittstelle nicht heraus.
            if name.contains('.') && !uploads {
                continue;
            }
            if !uploads {
                tables.push(name.to_string());
            }
            let audience = match access.read.max(access.change) {
                Level::Nobody => continue,
                Level::Members => Audience::Members,
                Level::Everyone => Audience::Everyone,
            };
            exposures.push(Exposure {
                place: if uploads {
                    Place::Uploads
                } else {
                    Place::Table
                },
                name: name.to_string(),
                audience,
                change: access.change != Level::Nobody,
                seen: false,
                fields: Vec::new(),
            });
        }
        let asked: BTreeSet<&str> = texts()
            .chain(sources.iter().map(String::as_str))
            .flat_map(asked_tables)
            .filter(|name| !known.contains_key(name))
            .collect();
        for name in asked {
            tables.push(name.to_string());
            doubts.insert(Doubt::Table {
                name: name.to_string(),
            });
        }
        if tables.is_empty() {
            doubts.insert(Doubt::Rules);
        }
    }
    let loaded: BTreeSet<&str> = texts()
        .flat_map(|t| LOADED.captures_iter(t).filter_map(|c| c.get(1)))
        .map(|m| m.as_str())
        .collect();
    let others: BTreeSet<&str> = OTHERS
        .iter()
        .filter(|(package, _)| depends(package) || loaded.contains(package))
        .map(|(_, name)| *name)
        .collect();
    doubts.extend(others.iter().map(|name| Doubt::Service {
        name: name.to_string(),
    }));

    let server = needs_server
        .then(|| server(texts().chain(sources.iter().map(String::as_str))))
        .filter(|s| !s.routes.is_empty());
    if server.is_some() {
        doubts.insert(Doubt::Server);
    }

    exposures.sort_by(|a, b| (a.audience, a.place, &a.name).cmp(&(b.audience, b.place, &b.name)));
    let remote = access.as_ref().and_then(|b| url_host_strict(&b.url));
    Survey {
        report: Report {
            shared: supabase || !others.is_empty() || server.is_some(),
            checked: tables.len(),
            remote: remote.filter(|host| !is_loopback_host(host)),
            exposures,
            doubts: doubts.into_iter().collect(),
            ..Report::default()
        },
        backend: access,
        tables,
        server,
    }
}

/// Geordnete Änderungen der Datenbank, ersatzweise alles, was SQL ist.
fn sql_files<'a>(files: &[&'a str]) -> Vec<&'a str> {
    let mut sql: Vec<&str> = files
        .iter()
        .copied()
        .filter(|p| p.ends_with(".sql"))
        .collect();
    sql.sort_unstable();
    let ordered: Vec<&str> = sql
        .iter()
        .copied()
        .filter(|p| p.starts_with("supabase/migrations/"))
        .collect();
    if ordered.is_empty() { sql } else { ordered }
}

fn code(path: &str) -> bool {
    let test = ["test", "spec", "node_modules/", "e2e/"];
    let kinds = [
        ".js", ".mjs", ".cjs", ".ts", ".jsx", ".tsx", ".svelte", ".vue", ".py", ".rs", ".go",
    ];
    kinds.iter().any(|k| path.ends_with(k)) && !test.iter().any(|t| path.contains(t))
}

fn asked_tables(text: &str) -> impl Iterator<Item = &str> {
    FROM.captures_iter(text).filter_map(|c| {
        let owner = c.get(1).map_or("", |m| m.as_str());
        (!["Array", "Buffer", "storage"].contains(&owner) && !owner.ends_with("Array"))
            .then(|| c.get(2).map(|m| m.as_str()))?
    })
}

fn server<'a>(texts: impl Iterator<Item = &'a str>) -> Server {
    let mut found = Server::default();
    let mut routes = BTreeSet::new();
    let mut calls = BTreeSet::new();
    for text in texts {
        for c in ROUTES.iter().flat_map(|p| p.captures_iter(text)) {
            let path = c[1].trim_end_matches('/');
            let last = path.rsplit('/').next().unwrap_or_default();
            // Platzhalter bräuchten eine echte Kennung, Dateien sind keine Daten.
            let fixed = !path.is_empty()
                && !path.starts_with("//")
                && path
                    .chars()
                    .all(|c| c.is_alphanumeric() || "/-_.~".contains(c))
                && !last.contains('.');
            if fixed && !RISKY.is_match(path) && !ENTRY.is_match(&format!("\"{path}\"")) {
                routes.insert(path.to_string());
            }
        }
        for c in CALLS.iter().flat_map(|p| p.captures_iter(text)) {
            let path = INSERTED.replace_all(&c[2], ":id").into_owned();
            let entry = ENTRY.is_match(&format!("\"{path}\""));
            if !entry && !path.starts_with("//") && !path.contains(['?', '*', '#']) {
                calls.insert((c[1].to_uppercase(), path));
            }
        }
        for c in ENTRY.captures_iter(text) {
            let slot = if c.get(2).is_some() {
                &mut found.register
            } else {
                &mut found.login
            };
            // Unter `/api` antwortet der Server, sonst oft nur ein Formular.
            if slot
                .as_ref()
                .is_none_or(|old| !old.contains("api") && c[1].contains("api"))
            {
                *slot = Some(c[1].to_string());
            }
        }
    }
    found.calls = calls.into_iter().take(MAX_ROUTES * 2).collect();
    found.routes = routes.into_iter().take(MAX_ROUTES).collect();
    found
}

/// Eine Datendatei mit Angaben über mehrere Menschen.
fn personal(path: &str, text: &str) -> Option<Exposure> {
    let data = [".json", ".csv", ".tsv", ".txt", ".xml", ".sql", ".ndjson"];
    let lower = path.to_ascii_lowercase();
    if !data.iter().any(|e| lower.ends_with(e)) {
        return None;
    }
    let people: BTreeSet<String> = EMAIL
        .captures_iter(text)
        .filter(|c| !c[1].to_ascii_lowercase().starts_with("example."))
        .map(|c| c[0].to_ascii_lowercase())
        .take(500)
        .collect();
    (people.len() >= MANY_PEOPLE).then(|| Exposure {
        place: Place::File,
        name: path.to_string(),
        audience: Audience::Everyone,
        change: false,
        seen: true,
        fields: Vec::new(),
    })
}
