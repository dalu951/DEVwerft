//! Verbrauch: jeder abgeschlossene Agentenlauf wird mit Projekt, Agent,
//! Modell, Kosten und Tokens als eine Zeile festgehalten. Inhalte von
//! Aufträgen oder Antworten stehen hier nie drin.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::HistoryError;
use crate::harness::{HarnessKind, Tokens};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageEntry {
    /// Unix-Zeit in Sekunden.
    pub at: i64,
    pub project: PathBuf,
    pub harness: HarnessKind,
    pub model: Option<String>,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct UsageTotals {
    pub runs: u32,
    pub cost_usd: f64,
    /// Läufe, für die der Agent Kosten gemeldet hat.
    pub priced_runs: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl UsageTotals {
    fn add(&mut self, entry: &UsageEntry) {
        self.runs += 1;
        if let Some(cost) = entry.cost_usd {
            self.cost_usd += cost;
            self.priced_runs += 1;
        }
        if let Some(tokens) = entry.tokens {
            self.input_tokens += tokens.input;
            self.output_tokens += tokens.output;
        }
    }
}

/// Eine Zeile der Aufschlüsselung, nach Modell oder nach Projekt.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsageGroup {
    /// Modellname, beim Projekt der Pfad. `None`: Standardmodell des Agenten.
    pub key: Option<String>,
    /// Nur bei der Aufschlüsselung nach Modell.
    pub harness: Option<HarnessKind>,
    pub totals: UsageTotals,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct UsageSummary {
    pub total: UsageTotals,
    pub by_model: Vec<UsageGroup>,
    pub by_project: Vec<UsageGroup>,
}

pub struct UsageLedger {
    file: PathBuf,
}

impl UsageLedger {
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
        }
    }

    pub fn record(&self, entry: &UsageEntry) -> Result<(), HistoryError> {
        let io = |e: std::io::Error| HistoryError::Storage(e.to_string());
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        let mut line =
            serde_json::to_string(entry).map_err(|e| HistoryError::Storage(e.to_string()))?;
        line.push('\n');
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
            .and_then(|mut f| f.write_all(line.as_bytes()))
            .map_err(io)
    }

    fn entries(&self) -> Vec<UsageEntry> {
        fs::read_to_string(&self.file)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// Verbrauch ab `since` (Unix-Sekunden), optional nur für ein Projekt.
    /// Gruppen sind nach Kosten, dann nach Tokens absteigend sortiert.
    pub fn summary(&self, since: Option<i64>, project: Option<&Path>) -> UsageSummary {
        let mut summary = UsageSummary::default();
        let mut models: HashMap<(HarnessKind, Option<String>), UsageTotals> = HashMap::new();
        let mut projects: HashMap<PathBuf, UsageTotals> = HashMap::new();
        for entry in self.entries() {
            if since.is_some_and(|since| entry.at < since)
                || project.is_some_and(|p| entry.project != p)
            {
                continue;
            }
            summary.total.add(&entry);
            models
                .entry((entry.harness, entry.model.clone()))
                .or_default()
                .add(&entry);
            projects
                .entry(entry.project.clone())
                .or_default()
                .add(&entry);
        }
        summary.by_model = models
            .into_iter()
            .map(|((harness, model), totals)| UsageGroup {
                key: model,
                harness: Some(harness),
                totals,
            })
            .collect();
        summary.by_project = projects
            .into_iter()
            .map(|(path, totals)| UsageGroup {
                key: Some(path.to_string_lossy().into_owned()),
                harness: None,
                totals,
            })
            .collect();
        sort(&mut summary.by_model);
        sort(&mut summary.by_project);
        summary
    }
}

fn sort(groups: &mut [UsageGroup]) {
    groups.sort_by(|a, b| {
        b.totals
            .cost_usd
            .total_cmp(&a.totals.cost_usd)
            .then_with(|| {
                let tokens = |g: &UsageGroup| g.totals.input_tokens + g.totals.output_tokens;
                tokens(b).cmp(&tokens(a))
            })
            .then_with(|| a.key.cmp(&b.key))
    });
}
