//! Lizenzen der Pakete (ADR-0131): Angaben aus Sperrdateien und Paketen. Ohne Netz.

use std::fs;
use std::path::Path;

use devwerft_core::care::{
    LicenseGroup, Licenses, PackageLicense, Shelves, UncheckedReason, bill_of_materials,
    check_licenses, license_texts,
};
use serde_json::{Value, json};

const MIT: &str = "MIT License\n\nPermission is hereby granted, free of charge, to any person obtaining a copy of this software";

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

fn npm_lock() -> String {
    json!({
        "lockfileVersion": 3,
        "packages": {
            "": { "name": "shop", "license": "GPL-3.0" },
            "node_modules/frei": { "version": "1.0.0", "license": "MIT" },
            "node_modules/wahl": { "version": "1.0.0", "license": "(MIT OR GPL-3.0)" },
            "node_modules/pflicht": { "version": "2.0.0", "license": "AGPL-3.0-only" },
            "node_modules/stumm": { "version": "3.0.0" },
            "node_modules/frei/node_modules/@eigen/tief": { "version": "4.0.0" },
        }
    })
    .to_string()
}

/// Name und Angabe.
fn list(packages: &[PackageLicense]) -> Vec<(&str, Option<&str>)> {
    packages
        .iter()
        .map(|p| (p.name.as_str(), p.license.as_deref()))
        .collect()
}

fn check(dir: &Path) -> Licenses {
    check_licenses(dir, &Shelves::default())
}

#[test]
fn drei_gruppen_aus_der_sperrdatei() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), &[("package-lock.json", &npm_lock())]);
    let found = check(dir.path());
    assert_eq!(found.fine, 2);
    assert_eq!(list(&found.duties), [("pflicht", Some("AGPL-3.0-only"))]);
    assert_eq!(
        list(&found.unclear),
        [("@eigen/tief", None), ("stumm", None)]
    );
    assert!(found.unclear.iter().all(|p| !p.installed));
}

#[test]
fn installierte_pakete_ergaenzen_was_fehlt() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[
            ("package-lock.json", &npm_lock()),
            (
                "node_modules/frei/node_modules/@eigen/tief/package.json",
                r#"{"name": "@eigen/tief", "version": "4.0.0", "license": "ISC"}"#,
            ),
            // Andere Version als in der Sperrdatei: gilt nicht.
            (
                "node_modules/stumm/package.json",
                r#"{"name": "stumm", "version": "2.9.9", "license": "MIT"}"#,
            ),
        ],
    );
    let found = check(dir.path());
    assert_eq!(found.fine, 3);
    assert_eq!(list(&found.unclear), [("stumm", None)]);
}

#[test]
fn alle_paketwelten() {
    let dir = tempfile::tempdir().unwrap();
    let shelves = tempfile::tempdir().unwrap();
    let registry = "source = \"registry+https://github.com/rust-lang/crates.io-index\"";
    write(
        dir.path(),
        &[
            (
                "Cargo.lock",
                &format!(
                    "version = 4\n\n[[package]]\nname = \"alt\"\nversion = \"1.0.0\"\n{registry}\n\n\
                     [[package]]\nname = \"datei\"\nversion = \"1.0.0\"\n{registry}\n"
                ),
            ),
            (
                "pnpm/pnpm-lock.yaml",
                "lockfileVersion: '9.0'\n\npackages:\n\n  ferne@1.0.0:\n    resolution: {}\n",
            ),
            (
                "pnpm/node_modules/.pnpm/ferne@1.0.0/node_modules/ferne/package.json",
                r#"{"name": "ferne", "version": "1.0.0", "license": "MPL-2.0"}"#,
            ),
            (
                "go/go.mod",
                "module x\nrequire github.com/Groß/a v1.2.0\nrequire github.com/BurntSushi/toml v1.0.0\n",
            ),
            ("py/requirements.txt", "Zope.Interface==5.0\n"),
            (
                "py/.venv/lib/python3.13/site-packages/zope_interface-5.0.dist-info/METADATA",
                "Name: zope.interface\nLicense-Expression: ZPL-2.1\n\nText",
            ),
            (
                "php/composer.lock",
                r#"{"packages": [{"name": "Twig/Twig", "version": "v2.14.0", "license": ["GPL-3.0-only", "BSD-3-Clause"]}], "packages-dev": []}"#,
            ),
            (
                "rb/Gemfile.lock",
                "GEM\n  remote: https://rubygems.org/\n  specs:\n    rack (3.0.0)\n",
            ),
            (
                "rb/vendor/bundle/ruby/3.4.0/specifications/rack-3.0.0.gemspec",
                "Gem::Specification.new do |s|\n  s.licenses = [\"MIT\".freeze]\nend\n",
            ),
        ],
    );
    write(
        shelves.path(),
        &[
            (
                "cargo/registry/src/index/alt-1.0.0/Cargo.toml",
                "[package]\nname = \"alt\"\nversion = \"1.0.0\"\nlicense = \"MIT/Apache-2.0\"\n",
            ),
            (
                "cargo/registry/src/index/datei-1.0.0/Cargo.toml",
                "[package]\nname = \"datei\"\nversion = \"1.0.0\"\nlicense-file = \"LICENSE\"\n",
            ),
            ("go/github.com/!burnt!sushi/toml@v1.0.0/COPYING", MIT),
        ],
    );
    let found = check_licenses(
        dir.path(),
        &Shelves {
            cargo: Some(shelves.path().join("cargo")),
            go: Some(shelves.path().join("go")),
            gems: Vec::new(),
        },
    );
    // alt, toml, twig, rack
    assert_eq!(found.fine, 4, "{found:?}");
    assert_eq!(list(&found.duties), [("ferne", Some("MPL-2.0"))]);
    assert_eq!(
        list(&found.unclear),
        [
            ("github.com/Groß/a", None),
            ("zope-interface", Some("ZPL-2.1")),
            ("datei", None),
        ]
    );
    let installed: Vec<bool> = found.unclear.iter().map(|p| p.installed).collect();
    assert_eq!(installed, [false, true, true]);
}

#[test]
fn was_die_sperrdateien_verschweigen_steht_dabei() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        &[("package.json", r#"{"dependencies": {"frei": "^1"}}"#)],
    );
    let found = check(dir.path());
    assert_eq!((found.fine, found.unclear.len()), (0, 0));
    assert_eq!(found.unchecked[0].reason, UncheckedReason::NoLockfile);
}

#[test]
fn lizenztexte_stehen_nur_einmal_und_ohne_versionen() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = |name: &str, version: &str| {
        json!({"name": name, "version": version, "license": "MIT"}).to_string()
    };
    write(
        dir.path(),
        &[
            ("package-lock.json", &npm_lock()),
            ("node_modules/frei/package.json", &manifest("frei", "1.0.0")),
            ("node_modules/frei/LICENSE", MIT),
            ("node_modules/frei/license.js", "geheim()"),
            ("node_modules/wahl/package.json", &manifest("wahl", "1.0.0")),
            ("node_modules/wahl/LICENSE.txt", &MIT.replace('\n', "\r\n")),
        ],
    );
    let texts = license_texts(dir.path(), &Shelves::default());
    assert_eq!((texts.found(), texts.missing()), (2, 3));
    let text = texts.text();
    assert_eq!(text.matches("Permission is hereby granted").count(), 1);
    assert!(text.contains("frei (MIT)\nwahl (MIT)\n"), "{text}");
    let absent = text.split("Not installed here").nth(1).unwrap();
    assert!(absent.contains("pflicht (AGPL-3.0-only)"));
    assert!(!text.contains("geheim") && !text.contains("1.0.0"));
}

#[test]
fn stueckliste_nennt_die_lizenzen() {
    let dir = tempfile::tempdir().unwrap();
    let lock = npm_lock().replace("AGPL-3.0-only", "Nur nach Absprache");
    write(dir.path(), &[("package-lock.json", &lock)]);
    let bom = bill_of_materials(
        dir.path(),
        "Shop",
        "1",
        "2026-12-31T08:00:00Z".parse().unwrap(),
    );
    let doc: Value = serde_json::from_str(&bom.text()).unwrap();
    let license = |name: &str| {
        doc["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap()["licenses"]
            .clone()
    };
    assert_eq!(license("wahl"), json!([{"expression": "(MIT OR GPL-3.0)"}]));
    assert_eq!(
        license("pflicht"),
        json!([{"license": {"name": "Nur nach Absprache"}}])
    );
    assert_eq!(license("stumm"), Value::Null);
}

#[test]
fn gruppen_heissen_in_der_oberflaeche_gleich() {
    assert_eq!(json!(LicenseGroup::Duties), "duties");
}
