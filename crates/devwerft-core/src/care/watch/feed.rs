//! Abgleich mit der OSV-Datenbank: Welche Meldungen sind seit dem letzten Mal
//! neu oder geändert? OSV veröffentlicht je Ökosystem eine Liste
//! `modified_id.csv` (neueste zuerst). Davon wird nur der Anfang geladen
//! (HTTP-Range), bis eine bereits bekannte Zeit erreicht ist.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::forge::{ForgeError, HttpClient, HttpRequest, Method};

const FEED_BASE: &str = "https://osv-vulnerabilities.storage.googleapis.com";
/// Erster Abschnitt der Liste; reicht für einige hundert Meldungen.
const FIRST_CHUNK: usize = 64 * 1024;
/// Mehr wird nie geladen. Liegt der Stand weiter zurück, wird neu aufgesetzt
/// und jedes betroffene Projekt ohnehin vollständig geprüft.
const MAX_CHUNK: usize = 4 * 1024 * 1024;
/// So viele Meldungen bleiben für die Anzeige „zuletzt neu“ gespeichert.
pub const RECENT: usize = 200;

/// Eine neue oder geänderte Meldung der Datenbank.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advisory {
    pub id: String,
    pub ecosystem: String,
    /// Zeitpunkt der Änderung bei OSV (RFC 3339, UTC).
    pub modified: String,
}

/// Stand je Ökosystem.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EcosystemFeed {
    /// Neueste bekannte Änderung (RFC 3339). Leer bis zum ersten Abgleich.
    pub cursor: String,
    /// Letzter erfolgreicher Abgleich, Sekunden seit 1970.
    pub checked: i64,
    /// Neue oder geänderte Meldungen beim letzten Abgleich.
    pub last_new: usize,
    /// Mehr Änderungen als geladen werden (z. B. nach langer Pause).
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedState {
    pub ecosystems: BTreeMap<String, EcosystemFeed>,
    /// Zuletzt neue Meldungen, neueste zuerst, höchstens [`RECENT`].
    pub recent: Vec<Advisory>,
    /// Letzter Abgleich (auch wenn einzelne Ökosysteme scheiterten).
    pub updated: i64,
}

/// Ergebnis eines Abgleichs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FeedUpdate {
    /// Neue oder geänderte Meldungen, neueste zuerst.
    pub new: Vec<Advisory>,
    /// Ökosysteme, deren Stand sich geändert hat (auch beim ersten Abgleich).
    pub changed: BTreeSet<String>,
    /// Fehler je Ökosystem; die übrigen wurden trotzdem abgeglichen.
    pub errors: Vec<(String, String)>,
}

impl FeedState {
    pub fn cursor(&self, ecosystem: &str) -> &str {
        self.ecosystems
            .get(ecosystem)
            .map(|e| e.cursor.as_str())
            .unwrap_or_default()
    }

    /// Meldungen eines Ökosystems, die nach `after` geändert wurden.
    pub fn recent_since<'a>(
        &'a self,
        ecosystem: &'a str,
        after: &'a str,
    ) -> impl Iterator<Item = &'a Advisory> + 'a {
        let after = parse_time(after);
        self.recent
            .iter()
            .filter(move |a| a.ecosystem == ecosystem)
            .filter(move |a| match (parse_time(&a.modified), after) {
                (Some(t), Some(after)) => t > after,
                _ => true,
            })
    }
}

/// Gleicht die genannten Ökosysteme mit OSV ab. Beim ersten Abgleich eines
/// Ökosystems wird nur der Stand gemerkt, damit nicht der ganze Bestand als
/// „neu“ erscheint.
pub fn update_feed<H: HttpClient>(
    state: &mut FeedState,
    ecosystems: &BTreeSet<String>,
    http: &H,
    now: i64,
) -> FeedUpdate {
    let mut update = FeedUpdate::default();
    for ecosystem in ecosystems {
        let entry = state.ecosystems.entry(ecosystem.clone()).or_default();
        match fetch_since(http, ecosystem, &entry.cursor) {
            Ok(fetched) => {
                let first = entry.cursor.is_empty();
                if let Some(newest) = fetched.newest {
                    if newest != entry.cursor {
                        update.changed.insert(ecosystem.clone());
                    }
                    entry.cursor = newest;
                }
                entry.checked = now;
                entry.truncated = fetched.truncated;
                entry.last_new = if first { 0 } else { fetched.new.len() };
                if !first {
                    update.new.extend(fetched.new);
                }
            }
            Err(err) => update.errors.push((ecosystem.clone(), err.to_string())),
        }
    }
    update
        .new
        .sort_by_key(|a| std::cmp::Reverse(parse_time(&a.modified)));
    let mut recent = update.new.clone();
    // Eine erneut geänderte Meldung steht nur einmal in der Liste.
    let fresh: BTreeSet<(String, String)> = recent
        .iter()
        .map(|a| (a.ecosystem.clone(), a.id.clone()))
        .collect();
    recent.extend(
        state
            .recent
            .drain(..)
            .filter(|a| !fresh.contains(&(a.ecosystem.clone(), a.id.clone()))),
    );
    recent.truncate(RECENT);
    state.recent = recent;
    state.updated = now;
    update
}

struct Fetched {
    newest: Option<String>,
    new: Vec<Advisory>,
    truncated: bool,
}

fn fetch_since<H: HttpClient>(
    http: &H,
    ecosystem: &str,
    cursor: &str,
) -> Result<Fetched, ForgeError> {
    let url = format!("{FEED_BASE}/{}/modified_id.csv", encode(ecosystem));
    let since = parse_time(cursor);
    let mut chunk = FIRST_CHUNK;
    loop {
        let response = http.send(HttpRequest {
            method: Method::Get,
            url: url.clone(),
            headers: vec![
                ("Range".into(), format!("bytes=0-{}", chunk - 1)),
                (
                    "User-Agent".into(),
                    concat!("Devwerft/", env!("CARGO_PKG_VERSION")).into(),
                ),
            ],
            body: None,
        })?;
        let complete = match response.status {
            200 => true,
            206 => response.body.len() < chunk,
            // Leere Datei: Range nicht erfüllbar.
            416 => true,
            404 => return Err(ForgeError::NotFound),
            status => {
                return Err(ForgeError::Api {
                    status,
                    message: response.body.chars().take(200).collect(),
                });
            }
        };
        let mut lines: Vec<&str> = response.body.lines().collect();
        // Die letzte Zeile eines Abschnitts kann abgeschnitten sein.
        if !complete && !response.body.ends_with('\n') {
            lines.pop();
        }
        let mut newest = None;
        let mut new = Vec::new();
        let mut reached = false;
        for line in lines {
            let Some((time, id)) = line.trim().split_once(',') else {
                continue;
            };
            let Some(parsed) = parse_time(time) else {
                continue;
            };
            if newest.is_none() {
                newest = Some(time.to_string());
            }
            if since.is_some_and(|since| parsed <= since) {
                reached = true;
                break;
            }
            new.push(Advisory {
                id: id.to_string(),
                ecosystem: ecosystem.to_string(),
                modified: time.to_string(),
            });
        }
        // Erster Abgleich: nur die neueste Zeit zählt.
        if since.is_none() {
            return Ok(Fetched {
                newest,
                new: Vec::new(),
                truncated: false,
            });
        }
        if reached || complete || chunk >= MAX_CHUNK {
            return Ok(Fetched {
                newest: newest.or_else(|| Some(cursor.to_string())),
                truncated: !reached && !complete,
                new,
            });
        }
        chunk = (chunk * 4).min(MAX_CHUNK);
    }
}

fn parse_time(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Ökosystem-Namen sind kurz und bekannt; nur Leer- und Sonderzeichen kodieren.
fn encode(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '.' | '-' | '_' => c.to_string(),
            other => format!("%{:02X}", other as u32),
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::forge::HttpResponse;
    use std::cell::RefCell;

    /// Liefert je Ökosystem eine CSV und beachtet den Range-Header.
    #[derive(Default)]
    pub(crate) struct FakeFeed {
        pub files: BTreeMap<String, String>,
        pub requests: RefCell<Vec<(String, String)>>,
    }

    impl FakeFeed {
        pub(crate) fn with(ecosystem: &str, lines: &[(&str, &str)]) -> Self {
            let mut feed = Self::default();
            feed.set(ecosystem, lines);
            feed
        }

        pub(crate) fn set(&mut self, ecosystem: &str, lines: &[(&str, &str)]) {
            let text: String = lines.iter().map(|(t, id)| format!("{t},{id}\n")).collect();
            self.files.insert(ecosystem.to_string(), text);
        }
    }

    impl HttpClient for FakeFeed {
        fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
            let range = request
                .headers
                .iter()
                .find(|(k, _)| k == "Range")
                .map(|(_, v)| v.clone())
                .unwrap_or_default();
            self.requests
                .borrow_mut()
                .push((request.url.clone(), range.clone()));
            let ecosystem = request
                .url
                .trim_start_matches(FEED_BASE)
                .trim_start_matches('/')
                .trim_end_matches("/modified_id.csv")
                .replace("%20", " ");
            let Some(text) = self.files.get(&ecosystem) else {
                return Ok(HttpResponse {
                    status: 404,
                    body: String::new(),
                });
            };
            let end: usize = range
                .trim_start_matches("bytes=0-")
                .parse::<usize>()
                .map(|e| e + 1)
                .unwrap_or(text.len());
            if end >= text.len() {
                return Ok(HttpResponse {
                    status: 200,
                    body: text.clone(),
                });
            }
            Ok(HttpResponse {
                status: 206,
                body: text[..end].to_string(),
            })
        }
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn erster_abgleich_merkt_nur_den_stand() {
        let http = FakeFeed::with(
            "crates.io",
            &[
                ("2026-12-18T23:11:22.25517893Z", "RUSTSEC-2026-0637"),
                ("2026-12-18T22:52:29Z", "RUSTSEC-2026-0350"),
            ],
        );
        let mut state = FeedState::default();
        let update = update_feed(&mut state, &set(&["crates.io"]), &http, 100);
        assert!(update.new.is_empty());
        assert!(update.changed.contains("crates.io"));
        assert_eq!(state.cursor("crates.io"), "2026-12-18T23:11:22.25517893Z");
        assert_eq!(state.ecosystems["crates.io"].checked, 100);
        assert_eq!(state.updated, 100);
    }

    #[test]
    fn danach_nur_neue_meldungen() {
        let mut http = FakeFeed::with("npm", &[("2026-12-18T10:00:00Z", "GHSA-alt")]);
        let mut state = FeedState::default();
        update_feed(&mut state, &set(&["npm"]), &http, 1);
        http.set(
            "npm",
            &[
                ("2026-12-19T01:15:04.450542202Z", "GHSA-neu2"),
                ("2026-12-19T01:15:04.45Z", "GHSA-neu1"),
                ("2026-12-18T10:00:00Z", "GHSA-alt"),
            ],
        );
        let update = update_feed(&mut state, &set(&["npm"]), &http, 2);
        let ids: Vec<_> = update.new.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["GHSA-neu2", "GHSA-neu1"]);
        assert_eq!(state.ecosystems["npm"].last_new, 2);
        assert_eq!(state.recent.len(), 2);
        // Nichts Neues: Stand bleibt, nichts geändert.
        let again = update_feed(&mut state, &set(&["npm"]), &http, 3);
        assert!(again.new.is_empty() && again.changed.is_empty());
        assert_eq!(state.recent.len(), 2);
    }

    #[test]
    fn grosse_listen_werden_schrittweise_geladen() {
        let old = "2026-01-01T00:00:00Z";
        let mut http = FakeFeed::with("PyPI", &[(old, "PYSEC-alt")]);
        let mut state = FeedState::default();
        update_feed(&mut state, &set(&["PyPI"]), &http, 1);
        let mut lines: Vec<(String, String)> = (0..3000)
            .map(|i| {
                let t = 86_399 - i;
                (
                    format!(
                        "2026-12-19T{:02}:{:02}:{:02}Z",
                        t / 3600,
                        (t / 60) % 60,
                        t % 60
                    ),
                    format!("PYSEC-2026-{i:05}"),
                )
            })
            .collect();
        lines.push((old.into(), "PYSEC-alt".into()));
        let refs: Vec<(&str, &str)> = lines
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        http.set("PyPI", &refs);
        http.requests.borrow_mut().clear();
        let update = update_feed(&mut state, &set(&["PyPI"]), &http, 2);
        assert_eq!(update.new.len(), 3000);
        assert!(http.requests.borrow().len() >= 2, "mehrere Abschnitte");
        assert!(!state.ecosystems["PyPI"].truncated);
        assert_eq!(state.recent.len(), RECENT);
    }

    #[test]
    fn fehler_eines_oekosystems_bremst_die_anderen_nicht() {
        let mut http = FakeFeed::with("Go", &[("2026-12-19T07:12:41Z", "GO-2026-7051")]);
        let mut state = FeedState::default();
        update_feed(&mut state, &set(&["Go", "Unbekannt"]), &http, 1);
        http.set(
            "Go",
            &[
                ("2026-12-19T08:00:00Z", "GO-2026-7052"),
                ("2026-12-19T07:12:41Z", "GO-2026-7051"),
            ],
        );
        let update = update_feed(&mut state, &set(&["Go", "Unbekannt"]), &http, 2);
        assert_eq!(update.new.len(), 1);
        assert_eq!(update.errors.len(), 2 - 1);
        assert_eq!(update.errors[0].0, "Unbekannt");
        assert_eq!(state.cursor("Unbekannt"), "");
    }

    #[test]
    fn erneut_geaenderte_meldung_steht_nur_einmal_in_der_liste() {
        let mut http = FakeFeed::with("Go", &[("2026-12-19T07:00:00Z", "GO-1")]);
        let mut state = FeedState::default();
        update_feed(&mut state, &set(&["Go"]), &http, 1);
        http.set(
            "Go",
            &[
                ("2026-12-19T08:00:00Z", "GO-2"),
                ("2026-12-19T07:00:00Z", "GO-1"),
            ],
        );
        update_feed(&mut state, &set(&["Go"]), &http, 2);
        http.set(
            "Go",
            &[
                ("2026-12-19T09:00:00Z", "GO-2"),
                ("2026-12-19T08:00:00Z", "GO-2"),
            ],
        );
        update_feed(&mut state, &set(&["Go"]), &http, 3);
        assert_eq!(state.recent.len(), 1);
        assert_eq!(state.recent[0].modified, "2026-12-19T09:00:00Z");
        let since: Vec<_> = state
            .recent_since("Go", "2026-12-19T08:30:00Z")
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(since, ["GO-2"]);
    }
}
