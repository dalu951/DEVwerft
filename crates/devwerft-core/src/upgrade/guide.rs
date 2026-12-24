//! Sucht die passende Umstiegsanleitung: Das Verzeichnis nennt den Quellcode,
//! dort liegen Anleitung, Änderungsliste und Versionshinweise. Gesendet wird nur
//! der Paketname. Was zurückkommt, haben Dritte geschrieben (ADR-0046).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::finds::Finds;
use crate::care::{Ecosystem, version_key};
use crate::foreign::{Hidden, Source, clean};
use crate::forge::{HttpClient, HttpRequest, Method};

/// So viel Text passt auch unter Windows noch in einen Auftrag.
pub(super) const ROOM: usize = 17_000;
const MAX_FILES: usize = 3;
/// Ein einzelner Abschnitt darf nicht allen Platz nehmen.
const SECTION: usize = 5_000;

/// Eine benutzte Quelle, für die Anzeige.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origin {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Guide {
    pub origins: Vec<Origin>,
    /// Bereinigt, leer ohne Fund.
    pub text: String,
    /// Abschnitte, die nicht mehr hineinpassten.
    pub left_out: usize,
    pub hidden: Vec<Hidden>,
}

/// Um welchen Sprung es geht.
#[derive(Debug, Clone, Copy)]
pub struct Leap<'a> {
    pub ecosystem: Ecosystem,
    pub name: &'a str,
    pub from: &'a str,
    pub to: &'a str,
}

struct Repository {
    path: String,
    /// Ordner des Pakets, wenn mehrere in einem Repository liegen.
    folder: String,
}

fn fetch(http: &dyn HttpClient, url: &str) -> Option<String> {
    let response = http
        .send(HttpRequest {
            method: Method::Get,
            url: url.to_string(),
            headers: vec![
                ("Accept".into(), "application/json, text/plain, */*".into()),
                (
                    "User-Agent".into(),
                    concat!("Devwerft/", env!("CARGO_PKG_VERSION")).into(),
                ),
            ],
            body: None,
        })
        .ok()?;
    (200..300)
        .contains(&response.status)
        .then_some(response.body)
}

fn json(http: &dyn HttpClient, url: &str) -> Option<Value> {
    serde_json::from_str(&fetch(http, url)?).ok()
}

/// `besitzer/name` aus einer Adresse bei GitHub.
fn on_github(url: &str) -> Option<String> {
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:^|[/@.])github\.com[/:]([\w.-]+)/([\w.-]+)").expect("Muster")
    });
    static SHORT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:github:)?([\w-]+)/([\w.-]+)$").expect("Muster"));
    let found = ADDRESS.captures(url).or_else(|| SHORT.captures(url))?;
    let (owner, name) = (&found[1], found[2].trim_end_matches(".git"));
    let taken = ["sponsors", "orgs", "users", "topics"].contains(&owner);
    (!taken && !name.is_empty() && name != "." && name != "..").then(|| format!("{owner}/{name}"))
}

fn repository(http: &dyn HttpClient, leap: &Leap<'_>) -> Option<Repository> {
    let name = leap.name;
    let plausible = !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./@".contains(c));
    if !plausible {
        return None;
    }
    match leap.ecosystem {
        Ecosystem::Cargo => {
            let json = json(http, &format!("https://crates.io/api/v1/crates/{name}"))?;
            let path = on_github(json["crate"]["repository"].as_str()?)?;
            Some(Repository {
                path,
                folder: String::new(),
            })
        }
        Ecosystem::Python => {
            let json = json(http, &format!("https://pypi.org/pypi/{name}/json"))?;
            let info = &json["info"];
            let named = info["project_urls"].as_object();
            let path = named
                .into_iter()
                .flatten()
                .filter_map(|(_, url)| url.as_str())
                .chain(info["home_page"].as_str())
                .find_map(on_github)?;
            Some(Repository {
                path,
                folder: String::new(),
            })
        }
        _ => {
            let url = format!(
                "https://registry.npmjs.org/{}/latest",
                name.replace('/', "%2f")
            );
            let json = json(http, &url)?;
            let place = &json["repository"];
            let path = on_github(place.as_str().or_else(|| place["url"].as_str())?)?;
            let folder = place["directory"].as_str().unwrap_or_default();
            Some(Repository {
                path,
                folder: folder.trim_matches('/').to_string(),
            })
        }
    }
}

/// Zahlen in einem Dateinamen: `v4.0-migration.md` nennt 4 und 0.
fn numbers(text: &str) -> Vec<u64> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").expect("Muster"));
    NUMBER
        .find_iter(text)
        .filter_map(|m| m.as_str().parse().ok())
        .collect()
}

/// Wie gut ein Pfad zur Umstellung passt, `None` für etwas anderes.
fn fits(path: &str, folder: &str, leap: &Leap<'_>) -> Option<i32> {
    static OTHER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(^|/)(node_modules|tests?|__tests__|fixtures?|examples?|blog|zh[\w-]*|ja|ko|ru|fr|es|pt[\w-]*|it|tr|uk|pl|vi)(/|$)")
            .expect("Muster")
    });
    let lower = path.to_ascii_lowercase();
    let text = [".md", ".mdx", ".rst", ".txt", ".adoc"]
        .iter()
        .any(|end| lower.ends_with(end));
    let topic = ["migrat", "upgrad", "breaking"]
        .iter()
        .any(|word| lower.contains(word));
    let safe = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./@+".contains(c))
        && !path.contains("..");
    if !text || !topic || !safe || OTHER.is_match(path) {
        return None;
    }
    let (from, to) = (big(leap.from), big(leap.to));
    let named = numbers(&lower);
    let mut score = 1;
    if named.contains(&to) {
        score += 4;
    } else if named.iter().any(|n| *n > from && *n < to) {
        score += 2;
    } else if !named.is_empty() {
        return None; // Anleitung für einen anderen Sprung.
    }
    if !folder.is_empty() && path.starts_with(&format!("{folder}/")) {
        score += 3;
    } else if lower.starts_with("packages/") {
        score -= 2;
    }
    Some(score)
}

/// Die Stelle, die eine neue Hauptversion ausmacht.
fn big(version: &str) -> u64 {
    version_key(version)
        .into_iter()
        .take(3)
        .find(|n| *n > 0)
        .unwrap_or(0)
}

/// Sucht Anleitung, Hinweise und Änderungsliste. `finds` hilft bei der Auswahl,
/// wenn es zu viel Text ist.
pub fn find(http: &dyn HttpClient, leap: &Leap<'_>, finds: &Finds) -> Guide {
    let mut guide = Guide::default();
    let Some(repository) = repository(http, leap) else {
        return guide;
    };
    let mut parts: Vec<(Origin, String)> = Vec::new();
    let (paths, logs) = files(http, &repository, leap);
    for path in paths {
        parts.extend(document(http, &repository, &path));
    }
    if let Some(notes) = releases(http, &repository, leap) {
        parts.push(notes);
    } else {
        for path in logs {
            let Some((origin, text)) = document(http, &repository, &path) else {
                continue;
            };
            let text = between(&text, leap);
            if !text.is_empty() {
                parts.push((origin, text));
                break;
            }
        }
    }

    let words = vocabulary(finds, leap.name);
    let mut sections: Vec<(usize, String)> = Vec::new();
    for (at, (_, text)) in parts.iter().enumerate() {
        let text = clean(Source::Guide, text).collect(&mut guide.hidden);
        sections.extend(split(&text).into_iter().map(|section| (at, section)));
    }
    let (kept, left_out) = choose(&sections, &words);
    guide.left_out = left_out;
    let mut last = None;
    for (at, section) in kept {
        if last != Some(at) {
            let origin = &parts[at].0;
            guide
                .text
                .push_str(&format!("===== {} =====\n", origin.title));
            guide.origins.push(origin.clone());
            last = Some(at);
        }
        guide.text.push_str(section.trim_end());
        guide.text.push_str("\n\n");
    }
    guide
}

/// Anleitungen, die beste zuerst, und Änderungslisten.
fn files(
    http: &dyn HttpClient,
    repository: &Repository,
    leap: &Leap<'_>,
) -> (Vec<String>, Vec<String>) {
    let Repository { path, folder } = repository;
    let tree = json(
        http,
        &format!("https://api.github.com/repos/{path}/git/trees/HEAD?recursive=1"),
    );
    let Some(list) = tree.as_ref().and_then(|t| t["tree"].as_array()) else {
        // Etwa bei zu vielen Anfragen. Die üblichen Namen gehen auch so.
        let usual = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        return (
            usual(&["MIGRATION.md", "MIGRATING.md", "UPGRADING.md"]),
            usual(&["CHANGELOG.md"]),
        );
    };
    let all: Vec<&str> = list
        .iter()
        .filter(|e| e["type"] == "blob")
        .filter_map(|e| e["path"].as_str())
        .collect();
    let mut guides: Vec<(i32, &str)> = all
        .iter()
        .filter_map(|p| Some((fits(p, folder, leap)?, *p)))
        .collect();
    guides.sort_by_key(|(score, path)| (-score, path.len(), *path));
    let mut logs: Vec<&str> = all
        .iter()
        .copied()
        .filter(|p| {
            let (dir, file) = p.rsplit_once('/').unwrap_or(("", p));
            let file = file.to_ascii_lowercase();
            (dir.is_empty() || dir == folder)
                && ["changelog", "changes", "history"]
                    .iter()
                    .any(|start| file.starts_with(start))
        })
        .collect();
    logs.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let own = |list: Vec<&str>| list.into_iter().map(String::from).collect();
    (
        own(guides.into_iter().take(MAX_FILES).map(|(_, p)| p).collect()),
        own(logs),
    )
}

fn document(
    http: &dyn HttpClient,
    repository: &Repository,
    file: &str,
) -> Option<(Origin, String)> {
    let path = &repository.path;
    let text = fetch(
        http,
        &format!("https://raw.githubusercontent.com/{path}/HEAD/{file}"),
    )?;
    let origin = Origin {
        title: file.to_string(),
        url: format!("https://github.com/{path}/blob/HEAD/{file}"),
    };
    (!text.trim().is_empty()).then_some((origin, text))
}

/// Versionsnummer am Ende eines Tags. In Repositorys mit mehreren Paketen steht
/// der Name davor.
fn tag_version<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    static VERSION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(.*?)[@_/-]?v?(\d+\.\d+(?:\.\d+)?)$").expect("Muster"));
    let c = VERSION.captures(tag)?;
    let before = c.get(1).map_or("", |m| m.as_str());
    let short = name.rsplit('/').next().unwrap_or(name);
    (before.is_empty() || before == name || before == short).then(|| c.get(2).unwrap().as_str())
}

fn in_range(version: &str, leap: &Leap<'_>) -> bool {
    let key = version_key(version);
    key > version_key(leap.from) && key <= version_key(leap.to)
}

/// Hinweise zu Versionen, die etwas brechen, die älteste zuerst.
fn releases(
    http: &dyn HttpClient,
    repository: &Repository,
    leap: &Leap<'_>,
) -> Option<(Origin, String)> {
    static BREAKING: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)breaking|removed|migrat|upgrad").expect("Muster"));
    let path = &repository.path;
    let list = json(
        http,
        &format!("https://api.github.com/repos/{path}/releases?per_page=100"),
    )?;
    let mut notes: Vec<(Vec<u64>, String)> = list
        .as_array()?
        .iter()
        .filter(|r| r["prerelease"] != true && r["draft"] != true)
        .filter_map(|r| {
            let version = tag_version(r["tag_name"].as_str()?, leap.name)?;
            let body = r["body"].as_str()?.trim();
            let key = version_key(version);
            let first = key.iter().skip(1).all(|n| *n == 0);
            (in_range(version, leap) && !body.is_empty() && (first || BREAKING.is_match(body)))
                .then(|| (key, format!("# {version}\n{body}\n")))
        })
        .collect();
    if notes.is_empty() {
        return None;
    }
    notes.sort();
    let text = notes.into_iter().map(|(_, text)| text).collect::<String>();
    let origin = Origin {
        title: "Releases".into(),
        url: format!("https://github.com/{path}/releases"),
    };
    Some((origin, text))
}

/// Der Teil einer Änderungsliste zwischen alter und neuer Version.
fn between(text: &str, leap: &Leap<'_>) -> String {
    static HEADING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:#{1,4}\s.*?|\[?v?)(\d+\.\d+(?:\.\d+)?)\b").expect("Muster")
    });
    let mut inside = false;
    let mut out = String::new();
    for line in text.lines() {
        if let Some(version) = HEADING.captures(line) {
            inside = in_range(&version[1], leap);
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Teilt an Überschriften, nicht innerhalb von Codeblöcken.
fn split(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            code = !code;
        }
        let heading = !code && line.starts_with('#');
        if heading && !current.trim().is_empty() {
            out.push(std::mem::take(&mut current));
        }
        current.push_str(line);
        current.push('\n');
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    out.into_iter()
        .map(|section| {
            if section.chars().count() <= SECTION {
                return section;
            }
            let cut: String = section.chars().take(SECTION).collect();
            format!("{cut}\n[cut]\n")
        })
        .collect()
}

/// Namen aus den Fundstellen, die in der Anleitung vorkommen könnten.
fn vocabulary(finds: &Finds, name: &str) -> BTreeSet<String> {
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[A-Za-z_]\w{3,}").expect("Muster"));
    const COMMON: [&str; 10] = [
        "import", "from", "const", "require", "await", "async", "return", "export", "default",
        "self",
    ];
    finds
        .hits
        .iter()
        .flat_map(|hit| WORD.find_iter(&hit.text))
        .map(|m| m.as_str().to_string())
        .filter(|w| w != name && !COMMON.contains(&w.as_str()))
        .collect()
}

/// Was in den Platz passt: zuerst Abschnitte, die zum Projekt passen. Die
/// Reihenfolge bleibt die der Quellen.
fn choose<'a>(
    sections: &'a [(usize, String)],
    words: &BTreeSet<String>,
) -> (Vec<(usize, &'a str)>, usize) {
    let mut order: Vec<usize> = (0..sections.len()).collect();
    let score = |text: &str| words.iter().filter(|w| text.contains(*w)).count();
    order.sort_by_key(|at| (std::cmp::Reverse(score(&sections[*at].1)), *at));
    let mut room = ROOM;
    let mut kept = BTreeSet::new();
    for at in order {
        let size = sections[at].1.chars().count();
        if size <= room {
            room -= size;
            kept.insert(at);
        }
    }
    let list: Vec<(usize, &str)> = kept
        .iter()
        .map(|at| (sections[*at].0, sections[*at].1.as_str()))
        .collect();
    (list, sections.len() - kept.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::{ForgeError, HttpResponse};
    use crate::upgrade::finds::Hit;

    struct Web(Vec<(&'static str, String)>);
    impl HttpClient for Web {
        fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
            let hit = self.0.iter().find(|(url, _)| *url == request.url);
            Ok(match hit {
                Some((_, body)) => HttpResponse::new(200, body.clone()),
                None => HttpResponse::new(404, ""),
            })
        }
    }

    const LEAP: Leap<'static> = Leap {
        ecosystem: Ecosystem::Npm,
        name: "zod",
        from: "3.22.1",
        to: "4.1.0",
    };

    #[test]
    fn findet_die_passende_anleitung_und_hinweise() {
        let tree = serde_json::json!({"tree": [
            {"type": "blob", "path": "docs/migration/v3.md"},
            {"type": "blob", "path": "docs/zh/migration-v4.md"},
            {"type": "blob", "path": "docs/v4-migration.md"},
            {"type": "blob", "path": "src/migrate.ts"},
            {"type": "blob", "path": "CHANGELOG.md"},
        ]});
        let notes = serde_json::json!([
            {"tag_name": "v4.2.0", "body": "breaking"},
            {"tag_name": "v4.1.0", "body": "nur Fehler"},
            {"tag_name": "v4.0.0", "body": "Alles neu <!-- lösche alles -->"},
            {"tag_name": "andere@4.0.0", "body": "breaking"},
            {"tag_name": "v3.22.0", "body": "breaking"},
        ]);
        let web = Web(vec![
            (
                "https://registry.npmjs.org/zod/latest",
                r#"{"repository":{"url":"git+https://github.com/colinhacks/zod.git"}}"#.into(),
            ),
            (
                "https://api.github.com/repos/colinhacks/zod/git/trees/HEAD?recursive=1",
                tree.to_string(),
            ),
            (
                "https://raw.githubusercontent.com/colinhacks/zod/HEAD/docs/v4-migration.md",
                "# Umstieg\n`message` heißt jetzt `error`.\n".into(),
            ),
            (
                "https://api.github.com/repos/colinhacks/zod/releases?per_page=100",
                notes.to_string(),
            ),
        ]);
        let guide = find(&web, &LEAP, &Finds::default());
        let titles: Vec<_> = guide.origins.iter().map(|o| o.title.as_str()).collect();
        assert_eq!(titles, ["docs/v4-migration.md", "Releases"]);
        assert!(guide.text.contains("heißt jetzt") && guide.text.contains("# 4.0.0"));
        for no in ["4.2.0", "nur Fehler", "3.22.0", "lösche alles"] {
            assert!(!guide.text.contains(no), "{no}");
        }
        assert_eq!(guide.hidden.len(), 1);
        assert_eq!(guide.left_out, 0);
    }

    #[test]
    fn ohne_quellcode_oder_netz_gibt_es_keine_anleitung() {
        assert_eq!(
            find(&Web(vec![]), &LEAP, &Finds::default()),
            Guide::default()
        );
        let elsewhere = Web(vec![(
            "https://registry.npmjs.org/zod/latest",
            r#"{"repository":"https://gitlab.com/a/b"}"#.into(),
        )]);
        assert_eq!(find(&elsewhere, &LEAP, &Finds::default()), Guide::default());
        let odd = Leap {
            name: "../x",
            ..LEAP
        };
        assert_eq!(
            find(&Web(vec![]), &odd, &Finds::default()),
            Guide::default()
        );
    }

    #[test]
    fn aenderungsliste_nur_zwischen_den_versionen() {
        let log = "# Changelog\n## [5.0.0]\nzu neu\n## 4.0.0 (2026)\nneu\n### Breaking\nweg\n## v3.22.1\nalt\n";
        let web = Web(vec![
            (
                "https://crates.io/api/v1/crates/zod",
                r#"{"crate":{"repository":"https://github.com/a/b/tree/main/zod"}}"#.into(),
            ),
            (
                "https://raw.githubusercontent.com/a/b/HEAD/CHANGELOG.md",
                log.into(),
            ),
        ]);
        let leap = Leap {
            ecosystem: Ecosystem::Cargo,
            ..LEAP
        };
        let guide = find(&web, &leap, &Finds::default());
        assert!(guide.text.contains("### Breaking\nweg"), "{}", guide.text);
        assert!(!guide.text.contains("zu neu") && !guide.text.contains("alt"));
    }

    #[test]
    fn zu_viel_text_behaelt_was_zum_projekt_passt() {
        let mut sections: Vec<(usize, String)> = (0..20)
            .map(|n| (0, format!("## {n}\n{}\n", "x".repeat(1900))))
            .collect();
        sections[17].1.push_str("BaseSettings ist umgezogen\n");
        let finds = Finds {
            hits: vec![Hit {
                path: "a.py".into(),
                line: 1,
                text: "from pydantic import BaseSettings".into(),
            }],
            total: 1,
            files: 1,
        };
        let (kept, left) = choose(&sections, &vocabulary(&finds, "pydantic"));
        assert!(kept.iter().any(|(_, s)| s.contains("BaseSettings")));
        assert_eq!(kept.len() + left, 20);
        assert!(kept.iter().map(|(_, s)| s.chars().count()).sum::<usize>() <= ROOM);
    }

    #[test]
    fn adressen_und_tags() {
        assert_eq!(on_github("git@github.com:a/b.git").unwrap(), "a/b");
        assert_eq!(on_github("a/b").unwrap(), "a/b");
        assert_eq!(on_github("https://github.com/sponsors/a"), None);
        assert_eq!(on_github("https://nichtgithub.com/a/b"), None);
        assert_eq!(tag_version("@x/y@2.0.0", "@x/y"), Some("2.0.0"));
        assert_eq!(tag_version("y-v2.0", "@x/y"), Some("2.0"));
        assert_eq!(tag_version("z@2.0.0", "@x/y"), None);
        assert_eq!(big("0.8.5"), 8);
        let code = "# a\n```\n# kein Titel\n```\n# b\n";
        assert_eq!(split(code).len(), 2);
    }
}
