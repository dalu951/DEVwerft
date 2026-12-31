//! Eine Prüfung eines Projekts: Sperrdateien lesen, OSV fragen, nach
//! Zugangsdaten suchen und den Datenbank-Stand mitschreiben.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{CheckRecord, FeedState, Trigger};
use crate::care::{
    Leak, LeakStore, Unchecked, UncheckedReason, find_vulnerabilities, scan_packages,
};
use crate::forge::HttpClient;
use crate::git::Repo;

/// Prüft ein Projekt. Fehler einzelner Teile landen in `errors`, der Rest läuft weiter.
pub fn check_project<H: HttpClient>(
    path: &Path,
    trigger: Trigger,
    feed: &FeedState,
    previous: Option<&CheckRecord>,
    leaks: &LeakStore,
    http: &H,
    now: &dyn Fn() -> i64,
) -> CheckRecord {
    let mut record = CheckRecord {
        started: now(),
        trigger,
        ..CheckRecord::default()
    };
    let repo = match Repo::open(path) {
        Ok(repo) => repo,
        Err(err) => {
            record
                .errors
                .push(format!("Repository nicht lesbar: {err}"));
            record.finished = now();
            return record;
        }
    };
    let root = repo
        .info()
        .map(|i| i.root)
        .unwrap_or_else(|_| PathBuf::from(path));
    let scan = scan_packages(&root);
    let packages = scan.packages;
    record.unchecked = scan.unchecked;
    let ecosystems: BTreeSet<String> = packages.iter().map(|p| p.ecosystem.clone()).collect();
    record.packages = packages
        .iter()
        .map(|p| (&p.ecosystem, &p.name, &p.version))
        .collect::<BTreeSet<_>>()
        .len();
    for eco in &ecosystems {
        let cursor = feed.cursor(eco).to_string();
        if let Some(seen) = previous.and_then(|p| p.database.get(eco)) {
            record.new_advisories += feed.recent_since(eco, seen).count();
        }
        record.database.insert(eco.clone(), cursor);
    }
    record.ecosystems = ecosystems.into_iter().collect();
    if !packages.is_empty() {
        match find_vulnerabilities(&packages, http) {
            Ok(list) => record.vulnerabilities = list,
            Err(err) => record
                .errors
                .push(format!("Schwachstellen-Datenbank nicht erreichbar: {err}")),
        }
    }
    match leaks.scan(&root) {
        Ok(leaks) => {
            record.secrets = leaks.open().map(Leak::finding).collect();
            if leaks.shallow {
                record.unchecked.push(Unchecked {
                    file: ".git".into(),
                    reason: UncheckedReason::ShallowHistory,
                    count: 0,
                });
            }
        }
        Err(err) => record.errors.push(err.to_string()),
    }
    record.finished = now();
    record
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::watch::{Advisory, EcosystemFeed};
    use crate::forge::{ForgeError, HttpRequest, HttpResponse};
    use std::process::Command;

    /// Antwortet wie api.osv.dev: `time` ist betroffen, sonst nichts.
    struct FakeOsv;

    impl HttpClient for FakeOsv {
        fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
            let body = if request.url.ends_with("/querybatch") {
                let sent: serde_json::Value =
                    serde_json::from_str(request.body.as_deref().unwrap_or("{}")).unwrap();
                let results: Vec<_> = sent["queries"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|q| {
                        if q["package"]["name"] == "time" {
                            serde_json::json!({"vulns": [{"id": "RUSTSEC-2020-0071"}]})
                        } else {
                            serde_json::json!({})
                        }
                    })
                    .collect();
                serde_json::json!({ "results": results }).to_string()
            } else {
                serde_json::json!({
                    "id": "RUSTSEC-2020-0071",
                    "summary": "Potential segfault in the time crate",
                    "affected": [{"package": {"name": "time", "ecosystem": "crates.io"},
                        "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "0.2.23"}]}]}]
                })
                .to_string()
            };
            Ok(HttpResponse::new(200, body))
        }
    }

    /// In `.git`, damit die Datei nicht als Teil des Projekts zählt.
    fn leaks(project: &Path) -> LeakStore {
        LeakStore::new(&project.join(".git/leaks.json"))
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }

    #[test]
    fn prueft_pakete_und_merkt_den_datenbank_stand() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\n\n\
             [[package]]\nname = \"time\"\nversion = \"0.1.45\"\n\
             source = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n\
             [[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n\
             source = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
        )
        .unwrap();
        std::fs::write(root.join("config.py"), "password = \"geheim-und-lang\"\n").unwrap();
        git(root, &["init", "-q"]);
        git(root, &["add", "."]);
        git(root, &["commit", "-qm", "init"]);

        let mut feed = FeedState::default();
        feed.ecosystems.insert(
            "crates.io".into(),
            EcosystemFeed {
                cursor: "2026-12-19T02:00:00Z".into(),
                ..EcosystemFeed::default()
            },
        );
        feed.recent = vec![
            Advisory {
                id: "RUSTSEC-2026-0002".into(),
                ecosystem: "crates.io".into(),
                modified: "2026-12-19T02:00:00Z".into(),
            },
            Advisory {
                id: "GHSA-npm".into(),
                ecosystem: "npm".into(),
                modified: "2026-12-19T02:00:00Z".into(),
            },
        ];
        let previous = CheckRecord {
            database: [("crates.io".to_string(), "2026-12-19T01:00:00Z".to_string())].into(),
            ..CheckRecord::default()
        };
        let record = check_project(
            root,
            Trigger::NewAdvisories,
            &feed,
            Some(&previous),
            &leaks(root),
            &FakeOsv,
            &|| 42,
        );
        assert!(record.errors.is_empty(), "{:?}", record.errors);
        assert_eq!(record.trigger, Trigger::NewAdvisories);
        assert_eq!(record.ecosystems, ["crates.io"]);
        assert_eq!(record.packages, 2);
        assert!(record.unchecked.is_empty());
        assert_eq!(record.database["crates.io"], "2026-12-19T02:00:00Z");
        assert_eq!(record.new_advisories, 1);
        assert_eq!(record.vulnerabilities.len(), 1);
        assert_eq!(record.vulnerabilities[0].fixed.as_deref(), Some("0.2.23"));
        assert_eq!(record.secrets.len(), 1);
        assert_eq!((record.started, record.finished), (42, 42));
    }

    #[test]
    fn unbekanntes_format_ist_nicht_geprueft_statt_sauber() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mix.lock"), "%{\"jason\": {}}").unwrap();
        git(dir.path(), &["init", "-q"]);
        let record = check_project(
            dir.path(),
            Trigger::Manual,
            &FeedState::default(),
            None,
            &leaks(dir.path()),
            &FakeOsv,
            &|| 1,
        );
        assert!(record.errors.is_empty() && record.vulnerabilities.is_empty());
        assert_eq!(record.unchecked[0].file, "mix.lock");
        assert_eq!(record.unchecked[0].reason, UncheckedReason::UnknownFormat);
        // Prüfungen aus älteren Versionen bleiben lesbar.
        let old: CheckRecord = serde_json::from_str(r#"{"packages": 3}"#).unwrap();
        assert!(old.unchecked.is_empty());
    }

    #[test]
    fn ohne_repository_ein_fehler() {
        let dir = tempfile::tempdir().unwrap();
        let record = check_project(
            &dir.path().join("fehlt"),
            Trigger::Manual,
            &FeedState::default(),
            None,
            &leaks(dir.path()),
            &FakeOsv,
            &|| 1,
        );
        assert_eq!(record.errors.len(), 1);
        assert_eq!(record.packages, 0);
    }
}
