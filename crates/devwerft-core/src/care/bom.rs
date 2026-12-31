//! Stückliste (SBOM) im Format CycloneDX (ADR-0092): alle Pakete mit genauer
//! Version, wie sie in den Sperrdateien stehen. Was sich nicht erfassen ließ,
//! steht ebenfalls darin, damit niemand die Liste für vollständig hält.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::licenses::{Shelves, is_standard, licenses_of};
use super::lockfiles::{LockedPackage, Unchecked, scan_packages};

/// Eine fertige Stückliste.
#[derive(Debug, Clone)]
pub struct Bom {
    /// Zahl verschiedener Pakete.
    pub packages: usize,
    /// Was in der Liste fehlt, mit Grund.
    pub unchecked: Vec<Unchecked>,
    document: Value,
}

impl Bom {
    pub fn text(&self) -> String {
        format!("{:#}\n", self.document)
    }
}

/// Liest alle Sperrdateien unterhalb von `root`. Die Paketmanager selbst laufen
/// dabei nicht, und nichts verlässt den Rechner.
pub fn bill_of_materials(root: &Path, name: &str, version: &str, made: DateTime<Utc>) -> Bom {
    bill_beside(root, root, name, version, made)
}

/// Wie [`bill_of_materials`], aber die Pakete selbst liegen in `installed`. Dort
/// stehen Lizenzen, die nicht jede Sperrdatei nennt (ADR-0131).
pub(crate) fn bill_beside(
    root: &Path,
    installed: &Path,
    name: &str,
    version: &str,
    made: DateTime<Utc>,
) -> Bom {
    let scan = scan_packages(root);
    let mut found: BTreeMap<String, (&LockedPackage, BTreeSet<&str>)> = BTreeMap::new();
    for package in &scan.packages {
        found
            .entry(purl(package))
            .or_insert_with(|| (package, BTreeSet::new()))
            .1
            .insert(&package.file);
    }
    let packages: Vec<&LockedPackage> = found.values().map(|(package, _)| *package).collect();
    let roots = [root, installed];
    let roots = if root == installed {
        &roots[..1]
    } else {
        &roots
    };
    let licenses = licenses_of(roots, &packages, &Shelves::here());
    let components: Vec<Value> = found
        .iter()
        .zip(licenses)
        .map(|((purl, (package, files)), license)| {
            let mut component = json!({
                "type": "library",
                "bom-ref": purl,
                "name": package.name,
                "version": package.version,
                "purl": purl,
                "properties": files
                    .iter()
                    .map(|file| property("devwerft:lockfile", file))
                    .collect::<Vec<_>>(),
            });
            if let Some(license) = license {
                component["licenses"] = if is_standard(&license) {
                    json!([{ "expression": license }])
                } else {
                    json!([{ "license": { "name": license } }])
                };
            }
            component
        })
        .collect();
    let missing: Vec<Value> = scan
        .unchecked
        .iter()
        .map(|open| {
            let reason = json!(open.reason);
            let reason = reason.as_str().unwrap_or_default();
            let count = match open.count {
                0 => String::new(),
                count => format!(" ({count})"),
            };
            property(
                "devwerft:not-covered",
                &format!("{}: {reason}{count}", open.file),
            )
        })
        .collect();
    let mut document = json!({
        "$schema": "http://cyclonedx.org/schema/bom-1.6.schema.json",
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "timestamp": made.to_rfc3339_opts(SecondsFormat::Secs, true),
            "tools": { "components": [{
                "type": "application",
                "name": "DEVwerft",
                "version": env!("CARGO_PKG_VERSION"),
            }]},
            "component": {
                "type": "application",
                "bom-ref": "product",
                "name": name,
                "version": version,
            },
        },
        "components": components,
    });
    if !missing.is_empty() {
        document["metadata"]["properties"] = json!(missing);
        document["compositions"] =
            json!([{ "aggregate": "incomplete", "assemblies": ["product"] }]);
    }
    document["serialNumber"] = json!(serial(&document));
    Bom {
        packages: found.len(),
        unchecked: scan.unchecked,
        document,
    }
}

fn property(name: &str, value: &str) -> Value {
    json!({ "name": name, "value": value })
}

/// Eindeutige Kennung aus dem Inhalt, in der Form einer UUID (Version 8).
fn serial(document: &Value) -> String {
    let mut bytes = Sha256::digest(document.to_string());
    bytes[6] = bytes[6] & 0x0f | 0x80;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// Weltweit einheitlicher Name eines Pakets (<https://github.com/package-url>).
fn purl(package: &LockedPackage) -> String {
    let (kind, version) = match package.ecosystem.as_str() {
        "crates.io" => ("cargo", package.version.clone()),
        // Die Sperrdateien liefern Go-Versionen ohne das übliche „v“.
        "Go" => ("golang", format!("v{}", package.version)),
        "PyPI" => ("pypi", package.version.clone()),
        "Packagist" => ("composer", package.version.clone()),
        "RubyGems" => ("gem", package.version.clone()),
        _ => ("npm", package.version.clone()),
    };
    let name: Vec<String> = package.name.split('/').map(escape).collect();
    format!("pkg:{kind}/{}@{}", name.join("/"), escape(&version))
}

fn escape(part: &str) -> String {
    part.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'~' | b':' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}
