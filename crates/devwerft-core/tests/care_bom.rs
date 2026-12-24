//! Stückliste (ADR-0092): Inhalt, Lücken und der gesicherte Stand. Ohne Netz.

use std::fs;
use std::path::Path;
use std::process::Command;

use chrono::{DateTime, Utc};
use devwerft_core::care::{UncheckedReason, bill_of_materials};
use devwerft_core::publish::bill_of_commit;
use serde_json::{Value, json};

fn made() -> DateTime<Utc> {
    "2026-12-24T08:00:00Z".parse().unwrap()
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn npm(version: &str) -> String {
    json!({
        "lockfileVersion": 3,
        "packages": {
            "": { "name": "notizen" },
            "node_modules/@hapi/hoek": { "version": version },
        }
    })
    .to_string()
}

const CARGO: &str = r#"
version = 4

[[package]]
name = "eigenes"
version = "0.1.0"

[[package]]
name = "libgit2-sys"
version = "0.18.2+1.9.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#;

fn document(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn purls(doc: &Value) -> Vec<&str> {
    doc["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["purl"].as_str().unwrap())
        .collect()
}

#[test]
fn nennt_jedes_paket_einmal_mit_genauem_namen() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[
            ("Cargo.lock", CARGO),
            ("package-lock.json", &npm("8.5.0")),
            ("web/package-lock.json", &npm("8.5.0")),
            (
                "dienst/go.mod",
                "module x\nrequire github.com/a/b v2.0.0+incompatible\n",
            ),
            ("skript/requirements.txt", "flask==3.0.0\n"),
        ],
    );

    let bom = bill_of_materials(dir.path(), "Notizen", "1.2.3", made());
    let doc = document(&bom.text());

    assert_eq!(
        purls(&doc),
        [
            "pkg:cargo/libgit2-sys@0.18.2%2B1.9.1",
            "pkg:golang/github.com/a/b@v2.0.0%2Bincompatible",
            "pkg:npm/%40hapi/hoek@8.5.0",
            "pkg:pypi/flask@3.0.0",
        ]
    );
    assert_eq!(bom.packages, 4);
    assert_eq!(
        doc["components"][2]["properties"],
        json!([
            { "name": "devwerft:lockfile", "value": "package-lock.json" },
            { "name": "devwerft:lockfile", "value": "web/package-lock.json" },
        ])
    );
    assert_eq!(doc["bomFormat"], "CycloneDX");
    assert_eq!(doc["metadata"]["timestamp"], "2026-12-24T08:00:00Z");
    assert_eq!(doc["metadata"]["component"]["name"], "Notizen");
    assert_eq!(doc["metadata"]["component"]["version"], "1.2.3");
    // Nichts offen: Dann behauptet die Liste auch keine Lücke.
    assert!(bom.unchecked.is_empty());
    assert!(doc.get("compositions").is_none());
}

#[test]
fn sagt_was_fehlt() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[
            ("package.json", r#"{"dependencies":{"vite":"^8"}}"#),
            ("skript/requirements.txt", "flask\njinja2\n"),
        ],
    );

    let bom = bill_of_materials(dir.path(), "x", "1", made());
    let doc = document(&bom.text());

    assert_eq!(bom.packages, 0);
    assert_eq!(bom.unchecked.len(), 2);
    assert_eq!(doc["compositions"][0]["aggregate"], "incomplete");
    assert_eq!(
        doc["metadata"]["properties"],
        json!([
            { "name": "devwerft:not-covered", "value": "package.json: no-lockfile" },
            { "name": "devwerft:not-covered", "value": "skript/requirements.txt: unpinned (2)" },
        ])
    );
}

#[test]
fn die_kennung_haengt_am_inhalt() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("package-lock.json", &npm("8.5.0"))]);
    let serial = |version: &str| {
        let bom = bill_of_materials(dir.path(), "x", version, made());
        document(&bom.text())["serialNumber"]
            .as_str()
            .unwrap()
            .to_string()
    };

    assert_eq!(serial("1"), serial("1"));
    assert_ne!(serial("1"), serial("2"));
    let id = serial("1");
    let id = id.strip_prefix("urn:uuid:").unwrap();
    let parts: Vec<usize> = id.split('-').map(str::len).collect();
    assert_eq!(parts, [8, 4, 4, 4, 12]);
}

#[test]
fn gilt_fuer_den_gesicherten_stand_nicht_fuer_offene_aenderungen() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    let error = bill_of_commit(dir.path(), "HEAD", made()).unwrap_err();
    assert!(error.to_string().contains("gesicherten Stand"), "{error}");

    write(dir.path(), &[("package-lock.json", &npm("8.5.0"))]);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "eins"]);
    let first = git(dir.path(), &["rev-parse", "HEAD"]);
    write(dir.path(), &[("package-lock.json", &npm("9.0.0"))]);
    git(dir.path(), &["commit", "-qam", "zwei"]);
    write(
        dir.path(),
        &[
            ("package-lock.json", &npm("10.0.0")),
            ("neu/package.json", r#"{"dependencies":{"vite":"^8"}}"#),
        ],
    );

    let of = |revision: &str| {
        let bom = bill_of_commit(dir.path(), revision, made()).unwrap();
        assert_eq!(bom.unchecked, [], "ungesicherte Dateien zählen nicht");
        document(&bom.text())
    };
    assert_eq!(purls(&of("HEAD")), ["pkg:npm/%40hapi/hoek@9.0.0"]);
    let old = of(&first);
    assert_eq!(purls(&old), ["pkg:npm/%40hapi/hoek@8.5.0"]);
    // Der volle Commit, damit jeder denselben Stand wiederfindet.
    assert_eq!(old["metadata"]["component"]["version"], first);
    let folder = dir.path().file_name().unwrap().to_string_lossy();
    assert_eq!(old["metadata"]["component"]["name"], folder.as_ref());
}

#[test]
fn unbekannte_gruende_gibt_es_nicht() {
    // Die Kürzel stehen in fremden Werkzeugen, sie dürfen sich nicht still ändern.
    let names: Vec<Value> = [
        UncheckedReason::NoLockfile,
        UncheckedReason::UnknownFormat,
        UncheckedReason::Unreadable,
        UncheckedReason::Unpinned,
        UncheckedReason::ForeignSource,
    ]
    .iter()
    .map(|r| json!(r))
    .collect();
    assert_eq!(
        json!(names),
        json!([
            "no-lockfile",
            "unknown-format",
            "unreadable",
            "unpinned",
            "foreign-source"
        ])
    );
}
