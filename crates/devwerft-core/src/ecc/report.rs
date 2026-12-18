//! Datenformat von `ecc doctor --json` (ecc-universal 2.2.x). Unbekannte Felder
//! werden ignoriert, fehlende bekommen Standardwerte, damit kleine Formatänderungen
//! von ECC die App nicht brechen.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    #[serde(default)]
    pub package_version: Option<String>,
    #[serde(default)]
    pub results: Vec<DoctorResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DoctorResult {
    #[serde(default)]
    pub adapter: DoctorAdapter,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub issues: Vec<DoctorIssue>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct DoctorAdapter {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorIssue {
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub message: String,
}

impl DoctorReport {
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}
