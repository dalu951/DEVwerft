//! Fehler im Betrieb, die ein Produkt mit eigener Datenbank bei sich zählt
//! (`project/starters/login/server/faults.js`).
//!
//! Die Antwort kommt aus dem Netz und ist ein fremder Text (ADR-0046). Daraus
//! wird ein Auftrag an einen Agenten, deshalb bleibt nur, was einem festen Muster
//! entspricht und im Projekt wirklich vorkommt.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Liegt im Paket für den Server: Fassung und Prüfsumme des Schlüssels.
pub const KEY_FILE: &str = "devwerft.json";
/// Die Datei, die im Produkt Fehler zählt.
const COUNTER: &str = "server/faults.js";
const MAX_FAULTS: usize = 50;
/// Größere Quelltexte durchsucht der Abgleich nicht.
const MAX_SOURCE: u64 = 1024 * 1024;

/// Eine Art Fehler, ohne Meldungstext und ohne Eingaben.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fault {
    /// Klasse des Fehlers, etwa `TypeError`.
    pub name: String,
    #[serde(default)]
    pub code: Option<String>,
    /// Datei und Zeile im Projekt.
    #[serde(default)]
    pub place: Option<String>,
    /// Methode und Adressmuster, etwa `GET /api/entries/:id`.
    #[serde(default)]
    pub route: Option<String>,
    pub count: u64,
    pub first: i64,
    pub last: i64,
}

static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z][A-Za-z]{0,39}$").expect("gültiges Muster"));
static CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Z][A-Z0-9_]{0,39}$").expect("gültiges Muster"));
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Za-z0-9_-][A-Za-z0-9_.-]*(?:/[A-Za-z0-9_-][A-Za-z0-9_.-]*)*):\d{1,6}$")
        .expect("gültiges Muster")
});
static ROUTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:GET|POST|PUT|DELETE) (/[A-Za-z0-9_/:.-]{0,99})$").expect("gültiges Muster")
});

/// Liest die Antwort des Produkts. `None`, wenn sie keine Liste enthält.
pub fn parse_faults(body: &str) -> Option<Vec<Fault>> {
    let answer: serde_json::Value = serde_json::from_str(body).ok()?;
    Some(
        answer["faults"]
            .as_array()?
            .iter()
            .take(MAX_FAULTS)
            .filter_map(|fault| serde_json::from_value(fault.clone()).ok())
            .collect(),
    )
}

/// Steht die Adresse so in einer Datei unter `server/`?
fn known_route(project: &Path, route: &str) -> bool {
    let mut open = vec![project.join("server")];
    let mut seen = 0;
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > 500 {
                return false;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                open.push(entry.path());
            } else if meta.is_file()
                && meta.len() <= MAX_SOURCE
                && fs::read_to_string(entry.path()).is_ok_and(|text| {
                    ['"', '\'', '`']
                        .iter()
                        .any(|q| text.contains(&format!("{q}{route}{q}")))
                })
            {
                return true;
            }
        }
    }
    false
}

/// Behält nur, was zu diesem Projekt passt. Unbekannte Angaben fallen weg, ein
/// Fehler ohne gültige Art ganz.
pub fn genuine(faults: Vec<Fault>, project: &Path) -> Vec<Fault> {
    faults
        .into_iter()
        .filter(|f| NAME.is_match(&f.name) && f.count > 0)
        .map(|f| Fault {
            code: f.code.filter(|c| CODE.is_match(c)),
            place: f.place.filter(|place| {
                PLACE
                    .captures(place)
                    .is_some_and(|c| project.join(&c[1]).is_file())
            }),
            route: f.route.filter(|route| {
                ROUTE
                    .captures(route)
                    .is_some_and(|c| known_route(project, &c[1]))
            }),
            ..f
        })
        .collect()
}

/// Ein neuer zufälliger Schlüssel zum Abholen.
pub fn new_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    rustls::crypto::aws_lc_rs::default_provider()
        .secure_random
        .fill(&mut bytes)
        .map_err(|_| "Es ließ sich kein Schlüssel erzeugen.".to_string())?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Legt Fassung und Prüfsumme des Schlüssels in ein fertiges Paket. Der Schlüssel
/// selbst bleibt auf diesem Rechner. `key` wird nur gefragt, wenn das Produkt
/// Fehler zählen kann.
pub fn label_package(
    package: &Path,
    commit: &str,
    key: impl FnOnce() -> Result<String, String>,
) -> Result<bool, String> {
    if !package.join(COUNTER).is_file() {
        return Ok(false);
    }
    let label = serde_json::json!({
        "version": commit,
        "key_sha256": hex(&Sha256::digest(key()?.as_bytes())),
    });
    fs::write(package.join(KEY_FILE), format!("{label:#}\n")).map_err(|e| e.to_string())?;
    Ok(true)
}
