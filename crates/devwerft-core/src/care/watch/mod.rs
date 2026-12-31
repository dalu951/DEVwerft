//! Sicherheitswache (ADR-0027): prüft Projekte in festen Abständen auf bekannte
//! Schwachstellen und Zugangsdaten, gleicht die OSV-Datenbank stündlich ab und
//! prüft sofort nach, wenn es für ein genutztes Ökosystem neue Meldungen gibt.
//! Gespeichert wird, gegen welchen Datenbank-Stand zuletzt geprüft wurde.

mod check;
mod feed;
mod store;

pub use check::check_project;
pub use feed::{Advisory, EcosystemFeed, FeedState, FeedUpdate, RECENT, update_feed};
pub use store::{HISTORY, WatchState, WatchStore, WatchStoreError};

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::lockfiles::Unchecked;
use super::security::{SecretFinding, Vulnerability};

/// So oft wird die Datenbank abgeglichen, solange die Wache an ist.
pub const FEED_EVERY: i64 = 60 * 60;
/// Wählbare Abstände für die vollständige Prüfung, in Stunden.
pub const INTERVALS: [u32; 4] = [6, 12, 24, 168];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatchSettings {
    pub enabled: bool,
    /// Vollständige Prüfung spätestens nach so vielen Stunden.
    pub interval_hours: u32,
    pub notify: bool,
    /// Projekte (Pfade), die nicht bewacht werden.
    pub excluded: Vec<String>,
}

impl Default for WatchSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_hours: 24,
            notify: true,
            excluded: Vec::new(),
        }
    }
}

impl WatchSettings {
    pub fn watches(&self, project: &str) -> bool {
        self.enabled && !self.excluded.iter().any(|p| p == project)
    }

    fn interval_secs(&self) -> i64 {
        i64::from(self.interval_hours.clamp(1, 24 * 31)) * 60 * 60
    }
}

/// Warum geprüft wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Trigger {
    /// Der Abstand ist abgelaufen.
    #[default]
    Interval,
    /// Die Datenbank hat neue Meldungen für ein genutztes Ökosystem.
    NewAdvisories,
    /// Von Hand angestoßen.
    Manual,
}

/// Ergebnis einer Prüfung eines Projekts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CheckRecord {
    pub started: i64,
    pub finished: i64,
    pub trigger: Trigger,
    /// Ökosysteme mit Sperrdatei, z. B. `crates.io`, `npm`.
    pub ecosystems: Vec<String>,
    /// Anzahl geprüfter Pakete (Name + Version).
    pub packages: usize,
    /// Was sich nicht abgleichen ließ. Ohne Funde heißt es nur dann „sauber“,
    /// wenn hier nichts steht.
    pub unchecked: Vec<Unchecked>,
    pub vulnerabilities: Vec<Vulnerability>,
    pub secrets: Vec<SecretFinding>,
    /// Datenbank-Stand je Ökosystem, gegen den geprüft wurde.
    pub database: BTreeMap<String, String>,
    /// Seit der vorigen Prüfung neu eingegangene Meldungen dieser Ökosysteme.
    pub new_advisories: usize,
    /// Datenbank nicht erreichbar, Repository nicht lesbar usw.
    pub errors: Vec<String>,
}

impl CheckRecord {
    fn vulnerability_keys(&self) -> BTreeSet<(String, String, String)> {
        self.vulnerabilities
            .iter()
            .map(|v| (v.id.clone(), v.package.clone(), v.version.clone()))
            .collect()
    }

    fn secret_keys(&self) -> BTreeSet<(String, usize, String)> {
        self.secrets
            .iter()
            .map(|s| (s.file.clone(), s.line, s.rule.clone()))
            .collect()
    }
}

/// Ob die Datenbank wieder abgeglichen werden soll.
pub fn feed_due(settings: &WatchSettings, feed: &FeedState, now: i64) -> bool {
    settings.enabled && now - feed.updated >= FEED_EVERY
}

/// Ob ein Projekt geprüft werden soll, und warum.
pub fn check_due(
    settings: &WatchSettings,
    project: &str,
    last: Option<&CheckRecord>,
    feed: &FeedState,
    now: i64,
) -> Option<Trigger> {
    if !settings.watches(project) {
        return None;
    }
    let Some(last) = last else {
        return Some(Trigger::Interval);
    };
    if now - last.started >= settings.interval_secs() {
        return Some(Trigger::Interval);
    }
    let fresh = last.ecosystems.iter().any(|eco| {
        let seen = last.database.get(eco).map(String::as_str).unwrap_or("");
        feed.cursor(eco) != seen && feed.recent_since(eco, seen).next().is_some()
    });
    fresh.then_some(Trigger::NewAdvisories)
}

/// Ökosysteme aller bewachten Projekte, für den Abgleich der Datenbank.
pub fn watched_ecosystems<'a>(
    settings: &WatchSettings,
    projects: impl IntoIterator<Item = (&'a String, &'a Vec<CheckRecord>)>,
) -> BTreeSet<String> {
    projects
        .into_iter()
        .filter(|(path, _)| settings.watches(path))
        .filter_map(|(_, history)| history.first())
        .flat_map(|r| r.ecosystems.iter().cloned())
        .collect()
}

/// Benachrichtigung, wenn eine Prüfung Neues findet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Meldet nur Schwachstellen und Zugangsdaten, die bei der vorigen Prüfung
/// noch nicht da waren.
pub fn notice_for(
    project: &str,
    previous: Option<&CheckRecord>,
    current: &CheckRecord,
) -> Option<Notice> {
    let known_vulns = previous
        .map(CheckRecord::vulnerability_keys)
        .unwrap_or_default();
    let known_secrets = previous.map(CheckRecord::secret_keys).unwrap_or_default();
    let vulns: Vec<&Vulnerability> = current
        .vulnerabilities
        .iter()
        .filter(|v| !known_vulns.contains(&(v.id.clone(), v.package.clone(), v.version.clone())))
        .collect();
    let secrets = current
        .secrets
        .iter()
        .filter(|s| !known_secrets.contains(&(s.file.clone(), s.line, s.rule.clone())))
        .count();
    if vulns.is_empty() && secrets == 0 {
        return None;
    }
    let mut parts = Vec::new();
    match vulns.as_slice() {
        [] => {}
        [one] => parts.push(format!(
            "{} {} ist von {} betroffen{}",
            one.package,
            one.version,
            one.id,
            one.fixed
                .as_ref()
                .map(|f| format!(", behoben in {f}"))
                .unwrap_or_default()
        )),
        many => parts.push(format!(
            "{} neue Schwachstellen in Abhängigkeiten",
            many.len()
        )),
    }
    match secrets {
        0 => {}
        1 => parts.push("1 neuer Fund von Zugangsdaten".into()),
        n => parts.push(format!("{n} neue Funde von Zugangsdaten")),
    }
    Some(Notice {
        title: format!("Sicherheit: {project}"),
        body: parts.join(" · "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::Severity;

    fn vuln(id: &str, package: &str) -> Vulnerability {
        Vulnerability {
            id: id.into(),
            aliases: vec![],
            summary: String::new(),
            severity: Severity::High,
            package: package.into(),
            version: "1.0.0".into(),
            file: "Cargo.lock".into(),
            fixed: Some("1.0.1".into()),
        }
    }

    fn on() -> WatchSettings {
        WatchSettings {
            enabled: true,
            ..WatchSettings::default()
        }
    }

    fn feed_with(eco: &str, cursor: &str, recent: &[(&str, &str)]) -> FeedState {
        let mut feed = FeedState::default();
        feed.ecosystems.insert(
            eco.into(),
            EcosystemFeed {
                cursor: cursor.into(),
                ..EcosystemFeed::default()
            },
        );
        feed.recent = recent
            .iter()
            .map(|(t, id)| Advisory {
                id: (*id).into(),
                ecosystem: eco.into(),
                modified: (*t).into(),
            })
            .collect();
        feed
    }

    fn record(at: i64, eco: &str, cursor: &str) -> CheckRecord {
        CheckRecord {
            started: at,
            ecosystems: vec![eco.into()],
            database: [(eco.to_string(), cursor.to_string())].into(),
            ..CheckRecord::default()
        }
    }

    #[test]
    fn aus_oder_ausgenommen_ist_nie_faellig() {
        let feed = FeedState::default();
        assert_eq!(
            check_due(&WatchSettings::default(), "/p", None, &feed, 0),
            None
        );
        let s = WatchSettings {
            excluded: vec!["/p".into()],
            ..on()
        };
        assert_eq!(check_due(&s, "/p", None, &feed, 0), None);
        assert_eq!(check_due(&s, "/q", None, &feed, 0), Some(Trigger::Interval));
        assert!(!feed_due(&WatchSettings::default(), &feed, 10_000));
        assert!(feed_due(&on(), &feed, FEED_EVERY));
    }

    #[test]
    fn nach_ablauf_des_abstands_faellig() {
        let feed = feed_with("npm", "2026-12-19T01:00:00Z", &[]);
        let last = record(0, "npm", "2026-12-19T01:00:00Z");
        let s = on();
        assert_eq!(check_due(&s, "/p", Some(&last), &feed, 24 * 3600 - 1), None);
        assert_eq!(
            check_due(&s, "/p", Some(&last), &feed, 24 * 3600),
            Some(Trigger::Interval)
        );
    }

    #[test]
    fn neue_meldungen_loesen_sofort_eine_pruefung_aus() {
        let s = on();
        let last = record(0, "npm", "2026-12-19T01:00:00Z");
        let feed = feed_with(
            "npm",
            "2026-12-19T02:00:00Z",
            &[("2026-12-19T02:00:00Z", "GHSA-neu")],
        );
        assert_eq!(
            check_due(&s, "/p", Some(&last), &feed, 60),
            Some(Trigger::NewAdvisories)
        );
        // Neue Meldungen in einem anderen Ökosystem betreffen das Projekt nicht.
        let other = record(0, "crates.io", "2026-12-19T01:00:00Z");
        assert_eq!(check_due(&s, "/p", Some(&other), &feed, 60), None);
        // Erster Abgleich nach der ersten Prüfung: nur Stand, keine Meldungen.
        let baseline = feed_with("npm", "2026-12-19T02:00:00Z", &[]);
        let first = record(0, "npm", "");
        assert_eq!(check_due(&s, "/p", Some(&first), &baseline, 60), None);
    }

    #[test]
    fn oekosysteme_nur_von_bewachten_projekten() {
        let s = WatchSettings {
            excluded: vec!["/aus".into()],
            ..on()
        };
        let projects: BTreeMap<String, Vec<CheckRecord>> = [
            ("/an".to_string(), vec![record(0, "npm", "")]),
            ("/aus".to_string(), vec![record(0, "Go", "")]),
            ("/neu".to_string(), vec![]),
        ]
        .into();
        let ecos = watched_ecosystems(&s, &projects);
        assert_eq!(ecos.into_iter().collect::<Vec<_>>(), ["npm"]);
    }

    #[test]
    fn benachrichtigung_nur_bei_neuem() {
        let mut first = CheckRecord::default();
        assert_eq!(notice_for("App", None, &first), None);
        first.vulnerabilities = vec![vuln("RUSTSEC-1", "time")];
        let notice = notice_for("App", None, &first).unwrap();
        assert_eq!(notice.title, "Sicherheit: App");
        assert_eq!(
            notice.body,
            "time 1.0.0 ist von RUSTSEC-1 betroffen, behoben in 1.0.1"
        );
        assert_eq!(notice_for("App", Some(&first), &first), None);
        let mut second = first.clone();
        second.vulnerabilities.push(vuln("RUSTSEC-2", "smallvec"));
        second.vulnerabilities.push(vuln("RUSTSEC-3", "regex"));
        second.secrets.push(SecretFinding {
            file: ".env".into(),
            line: 1,
            rule: "GitHub-Token".into(),
            preview: "••••••b2C4".into(),
            id: "1".into(),
            tail: "b2C4".into(),
        });
        assert_eq!(
            notice_for("App", Some(&first), &second).unwrap().body,
            "2 neue Schwachstellen in Abhängigkeiten · 1 neuer Fund von Zugangsdaten"
        );
    }

    #[test]
    fn alte_einstellungen_laden() {
        let s: WatchSettings = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(s.enabled && s.notify);
        assert_eq!(s.interval_hours, 24);
    }
}
