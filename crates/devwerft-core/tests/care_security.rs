//! Verhaltenstests für den Sicherheits-Scan. Die OSV-Antworten entsprechen
//! dem dokumentierten Format von api.osv.dev.

mod common;

use std::fs;

use common::FakeHttp;
use devwerft_core::care::{Severity, find_secrets, find_vulnerabilities, scan_packages};
use devwerft_core::forge::Method;
use devwerft_core::git::Repo;
use tempfile::TempDir;

const LOCK: &str = r#"{"packages": {"": {"name": "shop"}, "node_modules/lodash": {"version": "4.17.15"}, "node_modules/chalk": {"version": "4.1.2"}}}"#;

const LODASH: &str = r#"{
  "id": "GHSA-p6mc-m468-83gw",
  "summary": "Prototype Pollution in lodash",
  "aliases": ["CVE-2020-8203"],
  "database_specific": {"severity": "HIGH"},
  "affected": [{"package": {"name": "lodash", "ecosystem": "npm"},
    "ranges": [{"type": "SEMVER", "events": [{"introduced": "3.7.0"}, {"fixed": "4.17.19"}]},
               {"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "4.17.20"}]}]}]
}"#;

#[test]
fn schwachstellen_werden_mit_schwere_und_fix_gemeldet() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("package.json"), "{}").unwrap();
    fs::write(dir.path().join("package-lock.json"), LOCK).unwrap();
    let packages = scan_packages(dir.path()).packages;
    assert_eq!(packages.len(), 2);

    // Reihenfolge der Pakete: chalk, lodash (sortiert)
    let http = FakeHttp::with(vec![
        (
            200,
            r#"{"results": [{}, {"vulns": [{"id": "GHSA-p6mc-m468-83gw", "modified": "2024-01-01T00:00:00Z"}]}]}"#,
        ),
        (200, LODASH),
    ]);
    let found = find_vulnerabilities(&packages, &http).unwrap();

    assert_eq!(found.len(), 1);
    let v = &found[0];
    assert_eq!(v.package, "lodash");
    assert_eq!(v.severity, Severity::High);
    assert_eq!(v.fixed.as_deref(), Some("4.17.19"));
    assert_eq!(v.aliases, vec!["CVE-2020-8203".to_string()]);
    assert_eq!(v.file, "package-lock.json");

    let batch = http.request(0);
    assert_eq!(batch.method, Method::Post);
    assert_eq!(batch.url, "https://api.osv.dev/v1/querybatch");
    let body = batch.body.unwrap();
    assert!(body.contains(r#""name":"lodash""#) && body.contains(r#""ecosystem":"npm""#));
    assert_eq!(
        http.request(1).url,
        "https://api.osv.dev/v1/vulns/GHSA-p6mc-m468-83gw"
    );
}

#[test]
fn ohne_treffer_gibt_es_keine_detailabfragen() {
    let packages = {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("package.json"), "{}").unwrap();
        fs::write(dir.path().join("package-lock.json"), LOCK).unwrap();
        scan_packages(dir.path()).packages
    };
    let http = FakeHttp::with(vec![(200, r#"{"results": [{}, {}]}"#)]);
    assert!(find_vulnerabilities(&packages, &http).unwrap().is_empty());
    assert_eq!(http.requests.borrow().len(), 1);
}

#[test]
fn ohne_pakete_wird_nichts_gesendet() {
    let http = FakeHttp::with(vec![]);
    assert!(find_vulnerabilities(&[], &http).unwrap().is_empty());
    assert!(http.requests.borrow().is_empty());
}

#[test]
fn geheimnisse_nur_in_versionierten_dateien() {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    let key = format!("AKIA{}", "ABCDEFGHIJKLMNOP");
    fs::write(dir.path().join("config.py"), format!("AWS = '{key}'\n")).unwrap();
    fs::write(dir.path().join("lokal.env"), format!("AWS={key}\n")).unwrap();
    repo.stage(&["config.py"]).unwrap();

    let found = find_secrets(&repo).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file, "config.py");
    assert_eq!(found[0].rule, "AWS-Zugangsschlüssel");
    assert!(!found[0].preview.contains(&key));
}

#[test]
fn treffer_auf_der_naechsten_seite_gehen_nicht_verloren() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("package-lock.json"), LOCK).unwrap();
    let packages = scan_packages(dir.path()).packages;
    let http = FakeHttp::with(vec![
        (200, r#"{"results": [{}, {"next_page_token": "weiter"}]}"#),
        (
            200,
            r#"{"results": [{"vulns": [{"id": "GHSA-p6mc-m468-83gw"}]}]}"#,
        ),
        (200, LODASH),
    ]);
    let found = find_vulnerabilities(&packages, &http).unwrap();
    assert_eq!(found[0].package, "lodash");
    let second = http.request(1).body.unwrap();
    assert!(second.contains(r#""page_token":"weiter""#) && !second.contains("chalk"));

    // Fehlen Antworten, ist das ein Fehler und kein sauberes Ergebnis.
    let http = FakeHttp::with(vec![(200, r#"{"results": [{}]}"#)]);
    assert!(find_vulnerabilities(&packages, &http).is_err());
}
