//! Was die öffentlichen Paketverzeichnisse über ein Paket sagen: welche
//! Versionen es gibt und seit wann. Gesendet wird nur der Paketname.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::care::security::request;
use crate::forge::{ForgeError, HttpClient, HttpRequest, Method};

pub(super) type Http<'a> = &'a (dyn HttpClient + Sync);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Release {
    pub number: String,
    pub published: Option<DateTime<Utc>>,
    /// Vom Anbieter zurückgezogen, kommt als Ersatz nicht infrage.
    pub yanked: bool,
}

/// `None` macht aus „nicht gefunden“ einen Wert statt eines Fehlers.
fn found<T>(result: Result<T, ForgeError>) -> Result<Option<T>, ForgeError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(ForgeError::Api {
            status: 404 | 410, ..
        }) => Ok(None),
        Err(err) => Err(err),
    }
}

fn json<T: serde::de::DeserializeOwned>(
    http: Http<'_>,
    url: &str,
) -> Result<Option<T>, ForgeError> {
    found(request(http, Method::Get, url, None))
}

fn text(http: Http<'_>, url: &str, accept: &str) -> Result<Option<String>, ForgeError> {
    let response = http.send(HttpRequest {
        method: Method::Get,
        url: url.to_string(),
        headers: vec![
            ("Accept".into(), accept.into()),
            (
                "User-Agent".into(),
                concat!("Devwerft/", env!("CARGO_PKG_VERSION")).into(),
            ),
        ],
        body: None,
    })?;
    found(if (200..300).contains(&response.status) {
        Ok(response.body)
    } else {
        Err(ForgeError::Api {
            status: response.status,
            message: response.body.chars().take(200).collect(),
        })
    })
}

/// Nur Zeichen, die in Paketnamen vorkommen. Alles andere wäre eine
/// untergeschobene Adresse und gilt als nicht vorhanden.
fn plausible(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 300
        && !name.split('/').any(|part| matches!(part, "" | "." | ".."))
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./@~+!".contains(c))
}

/// Alle Versionen eines Pakets, `None`, wenn es das Paket nicht gibt. Bei Go
/// fehlen die Zeitpunkte, sie liefert [`go_date`]. Ist bei npm seit `cutoff`
/// nichts passiert, steht dort der Zeitpunkt der letzten Änderung.
pub(super) fn releases(
    http: Http<'_>,
    ecosystem: &str,
    name: &str,
    cutoff: DateTime<Utc>,
) -> Result<Option<Vec<Release>>, ForgeError> {
    if !plausible(name) {
        return Ok(None);
    }
    match ecosystem {
        "npm" => npm(http, name, cutoff),
        "crates.io" => crates(http, name),
        "PyPI" => pypi(http, name),
        "Go" => go(http, name),
        "Packagist" => packagist(http, name),
        "RubyGems" => rubygems(http, name),
        other => Err(ForgeError::InvalidResponse(format!(
            "Kein Verzeichnis für {other} bekannt"
        ))),
    }
}

fn npm(
    http: Http<'_>,
    name: &str,
    cutoff: DateTime<Utc>,
) -> Result<Option<Vec<Release>>, ForgeError> {
    #[derive(Deserialize)]
    struct Short {
        modified: Option<DateTime<Utc>>,
        #[serde(default)]
        versions: BTreeMap<String, IgnoredAny>,
    }
    #[derive(Deserialize)]
    struct Full {
        #[serde(default)]
        time: BTreeMap<String, serde_json::Value>,
        #[serde(default)]
        versions: BTreeMap<String, IgnoredAny>,
    }
    let read = |err: serde_json::Error| ForgeError::InvalidResponse(err.to_string());
    let url = format!("https://registry.npmjs.org/{}", name.replace('/', "%2f"));
    // Die Kurzfassung nennt nur die letzte Änderung. Liegt sie vor der Frist,
    // erspart das die volle Fassung mit bis zu 40 MB.
    let Some(body) = text(http, &url, "application/vnd.npm.install-v1+json")? else {
        return Ok(None);
    };
    let short: Short = serde_json::from_str(&body).map_err(read)?;
    if let Some(modified) = short.modified.filter(|at| *at <= cutoff) {
        return Ok(Some(
            short
                .versions
                .into_keys()
                .map(|number| Release {
                    number,
                    published: Some(modified),
                    yanked: false,
                })
                .collect(),
        ));
    }
    let Some(body) = text(http, &url, "application/json")? else {
        return Ok(None);
    };
    let full: Full = serde_json::from_str(&body).map_err(read)?;
    Ok(Some(
        full.versions
            .into_keys()
            .map(|number| Release {
                published: full
                    .time
                    .get(&number)
                    .and_then(|at| at.as_str()?.parse().ok()),
                number,
                yanked: false,
            })
            .collect(),
    ))
}

fn crates(http: Http<'_>, name: &str) -> Result<Option<Vec<Release>>, ForgeError> {
    #[derive(Deserialize)]
    struct Line {
        vers: String,
        #[serde(default)]
        yanked: bool,
        pubtime: Option<DateTime<Utc>>,
    }
    if !name.is_ascii() || name.contains('/') {
        return Ok(None);
    }
    let name = name.to_ascii_lowercase();
    let path = match name.len() {
        1 | 2 => format!("{}/{name}", name.len()),
        3 => format!("3/{}/{name}", &name[..1]),
        _ => format!("{}/{}/{name}", &name[..2], &name[2..4]),
    };
    let url = format!("https://index.crates.io/{path}");
    let Some(body) = text(http, &url, "text/plain")? else {
        return Ok(None);
    };
    body.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str::<Line>(line)
                .map(|line| Release {
                    number: line.vers,
                    published: line.pubtime,
                    yanked: line.yanked,
                })
                .map_err(|err| ForgeError::InvalidResponse(err.to_string()))
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

fn pypi(http: Http<'_>, name: &str) -> Result<Option<Vec<Release>>, ForgeError> {
    #[derive(Deserialize)]
    struct Project {
        #[serde(default)]
        releases: BTreeMap<String, Vec<File>>,
    }
    #[derive(Deserialize)]
    struct File {
        upload_time_iso_8601: Option<DateTime<Utc>>,
        #[serde(default)]
        yanked: bool,
    }
    let url = format!("https://pypi.org/pypi/{name}/json");
    Ok(json::<Project>(http, &url)?.map(|project| {
        project
            .releases
            .into_iter()
            // Ohne Dateien lässt sich eine Version nicht installieren.
            .filter(|(_, files)| !files.is_empty())
            .map(|(number, files)| Release {
                number,
                // Eine später nachgereichte Datei ist so neu wie sie selbst.
                published: files.iter().filter_map(|f| f.upload_time_iso_8601).max(),
                yanked: files.iter().all(|f| f.yanked),
            })
            .collect()
    }))
}

/// Großbuchstaben schreibt der Go-Proxy als `!` mit Kleinbuchstabe.
fn go_path(name: &str) -> String {
    name.chars().fold(String::new(), |mut out, c| {
        if c.is_ascii_uppercase() {
            out.push('!');
        }
        out.push(c.to_ascii_lowercase());
        out
    })
}

fn go(http: Http<'_>, name: &str) -> Result<Option<Vec<Release>>, ForgeError> {
    let url = format!("https://proxy.golang.org/{}/@v/list", go_path(name));
    Ok(text(http, &url, "text/plain")?.map(|body| {
        body.lines()
            .map(|line| Release {
                number: line.trim().trim_start_matches('v').to_string(),
                published: None,
                yanked: false,
            })
            .collect()
    }))
}

/// Zeitpunkt einer Go-Version, `None`, wenn es sie nicht gibt.
pub(super) fn go_date(
    http: Http<'_>,
    name: &str,
    version: &str,
) -> Result<Option<DateTime<Utc>>, ForgeError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Info {
        time: DateTime<Utc>,
    }
    if !plausible(name) || !plausible(version) {
        return Ok(None);
    }
    let url = format!(
        "https://proxy.golang.org/{}/@v/v{}.info",
        go_path(name),
        go_path(version)
    );
    Ok(json::<Info>(http, &url)?.map(|info| info.time))
}

fn packagist(http: Http<'_>, name: &str) -> Result<Option<Vec<Release>>, ForgeError> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        packages: BTreeMap<String, Vec<Entry>>,
    }
    #[derive(Deserialize)]
    struct Entry {
        version: String,
        time: Option<DateTime<Utc>>,
    }
    let name = name.to_lowercase();
    let url = format!("https://repo.packagist.org/p2/{name}.json");
    Ok(json::<Answer>(http, &url)?.map(|mut answer| {
        let mut last = None;
        answer
            .packages
            .remove(&name)
            .unwrap_or_default()
            .into_iter()
            .map(|entry| {
                // Das Verzeichnis lässt weg, was sich gegenüber dem Eintrag
                // davor nicht geändert hat.
                last = entry.time.or(last);
                Release {
                    number: entry.version.trim_start_matches('v').to_string(),
                    published: last,
                    yanked: false,
                }
            })
            .collect()
    }))
}

fn rubygems(http: Http<'_>, name: &str) -> Result<Option<Vec<Release>>, ForgeError> {
    #[derive(Deserialize)]
    struct Entry {
        number: String,
        created_at: Option<DateTime<Utc>>,
    }
    let url = format!("https://rubygems.org/api/v1/versions/{name}.json");
    Ok(json::<Vec<Entry>>(http, &url)?.map(|list| {
        // Je Plattform ein Eintrag, der jüngste zählt.
        let mut newest: BTreeMap<String, Option<DateTime<Utc>>> = BTreeMap::new();
        for entry in list {
            let at = newest.entry(entry.number).or_default();
            *at = (*at).max(entry.created_at);
        }
        newest
            .into_iter()
            .map(|(number, published)| Release {
                number,
                published,
                yanked: false,
            })
            .collect()
    }))
}
