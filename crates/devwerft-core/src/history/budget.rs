//! Lokale Monats- und Projektbudgets für den Agentenverbrauch.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::HistoryError;

const DEFAULT_WARN_PERCENT: u8 = 80;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BudgetConfig {
    #[serde(default)]
    pub monthly_usd: Option<f64>,
    #[serde(default = "default_warn")]
    pub warn_percent: u8,
    #[serde(default)]
    pub per_project_usd: BTreeMap<String, f64>,
    /// Für Abos und lokale Modelle, bei denen Dollar nichts aussagen. Zählt
    /// Ein- und Ausgabe zusammen (ADR-0049).
    #[serde(default)]
    pub monthly_tokens: Option<u64>,
    #[serde(default)]
    pub per_project_tokens: BTreeMap<String, u64>,
}

fn default_warn() -> u8 {
    DEFAULT_WARN_PERCENT
}

impl Default for BudgetConfig {
    fn default() -> Self {
        Self {
            monthly_usd: None,
            warn_percent: DEFAULT_WARN_PERCENT,
            per_project_usd: BTreeMap::new(),
            monthly_tokens: None,
            per_project_tokens: BTreeMap::new(),
        }
    }
}

impl BudgetConfig {
    pub fn validate(&self) -> Result<(), HistoryError> {
        if let Some(limit) = self.monthly_usd {
            check_amount("Monatsbudget", limit)?;
        }
        if !(1..=100).contains(&self.warn_percent) {
            return Err(HistoryError::Storage(
                "Warnschwelle muss zwischen 1 und 100 % liegen.".into(),
            ));
        }
        for (project, &limit) in &self.per_project_usd {
            check_amount(&format!("Projektbudget ({project})"), limit)?;
        }
        if self.monthly_tokens == Some(0) || self.per_project_tokens.values().any(|&t| t == 0) {
            return Err(HistoryError::Storage(
                "Ein Token-Budget muss größer als null sein.".into(),
            ));
        }
        Ok(())
    }
}

fn check_amount(label: &str, value: f64) -> Result<(), HistoryError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(HistoryError::Storage(format!(
            "{label} muss eine positive Zahl sein."
        )));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BudgetLevel {
    Ok,
    Warn,
    Exceeded,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BudgetStatus {
    pub spent_usd: f64,
    pub limit_usd: f64,
    pub percent: f64,
    pub level: BudgetLevel,
}

/// Bewertet `spent_usd` gegen `limit_usd` und die Warnschwelle in Prozent.
pub fn evaluate_budget(spent_usd: f64, limit_usd: f64, warn_percent: u8) -> Option<BudgetStatus> {
    if !limit_usd.is_finite() || limit_usd <= 0.0 {
        return None;
    }
    if !spent_usd.is_finite() {
        return if spent_usd.is_nan() || spent_usd > 0.0 {
            Some(BudgetStatus {
                spent_usd: limit_usd,
                limit_usd,
                percent: 100.0,
                level: BudgetLevel::Exceeded,
            })
        } else {
            None
        };
    }
    let spent = spent_usd.max(0.0);
    let percent = (spent / limit_usd) * 100.0;
    let level = if percent >= 100.0 {
        BudgetLevel::Exceeded
    } else if percent >= f64::from(warn_percent.clamp(1, 100)) {
        BudgetLevel::Warn
    } else {
        BudgetLevel::Ok
    };
    Some(BudgetStatus {
        spent_usd: spent,
        limit_usd,
        percent,
        level,
    })
}

pub struct BudgetStore {
    file: PathBuf,
}

impl BudgetStore {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    pub fn load(&self) -> Result<BudgetConfig, HistoryError> {
        crate::damaged::read(&self.file).map_err(|e| HistoryError::Storage(e.to_string()))
    }

    pub fn save(&self, config: &BudgetConfig) -> Result<(), HistoryError> {
        config.validate()?;
        let json = serde_json::to_string_pretty(config)
            .map_err(|e| HistoryError::Storage(e.to_string()))?;
        crate::storage::write_atomic(&self.file, json.as_bytes())
            .map_err(|e| HistoryError::Storage(e.to_string()))
    }
}
