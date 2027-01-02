//! Verbrauch: jeder abgeschlossene Agentenlauf wird mit Projekt, Agent,
//! Modell, Kosten und Tokens als eine Zeile festgehalten. Inhalte von
//! Aufträgen oder Antworten stehen hier nie drin.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::HistoryError;
use crate::flow::Phase;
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
    /// Optionale Aufgabenart (`session`, `flow`, `ideas`, …); leer bei Alt-Einträgen.
    #[serde(default)]
    pub kind: Option<String>,
    /// Wofür im Ablauf (ADR-0137). Leer bei Läufen ohne Schritte und Alt-Einträgen.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub phases: BTreeMap<Phase, Share>,
}

/// Was die Aufträge eines Schritts verbraucht haben.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub runs: u32,
    #[serde(default)]
    pub cost_usd: f64,
    /// Eingabe und Ausgabe zusammen.
    #[serde(default)]
    pub tokens: u64,
}

/// Nur endliche, nicht-negative Kostenbeträge dürfen in Summen und Budgets.
pub(super) fn valid_cost(cost: f64) -> Option<f64> {
    (cost.is_finite() && cost >= 0.0).then_some(cost)
}

impl Share {
    pub(super) fn add(&mut self, other: Share) {
        self.runs += other.runs;
        if let Some(cost) = valid_cost(other.cost_usd) {
            self.cost_usd += cost;
        }
        self.tokens += other.tokens;
    }
}

/// Ein Schritt des Ablaufs und welches Modell ihn gemacht hat.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhaseUse {
    pub phase: Phase,
    /// `None`, wenn der Agent sein Modell nicht nennt.
    pub model: Option<String>,
    #[serde(flatten)]
    pub share: Share,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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
        if let Some(cost) = entry.cost_usd.and_then(valid_cost) {
            self.cost_usd += cost;
            self.priced_runs += 1;
        }
        if let Some(tokens) = entry.tokens {
            self.input_tokens += tokens.input;
            self.output_tokens += tokens.output;
        }
    }

    pub(crate) fn join(&mut self, other: &Self) {
        self.runs += other.runs;
        if let Some(cost) = valid_cost(other.cost_usd) {
            self.cost_usd += cost;
        }
        self.priced_runs += other.priced_runs;
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
    }
}

/// Eine Zeile der Aufschlüsselung, nach Modell, Projekt oder Aufgabenart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsageGroup {
    /// Modellname, beim Projekt der Pfad, sonst die Aufgabenart. `None`: Standard/unbekannt.
    pub key: Option<String>,
    /// Nur bei der Aufschlüsselung nach Modell.
    pub harness: Option<HarnessKind>,
    pub totals: UsageTotals,
}

/// Zusammengefasster Verbrauch eines UTC-Tages (`YYYY-MM-DD`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DailyUsage {
    pub date: String,
    pub totals: UsageTotals,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct UsageSummary {
    pub total: UsageTotals,
    pub by_model: Vec<UsageGroup>,
    pub by_project: Vec<UsageGroup>,
    pub by_kind: Vec<UsageGroup>,
    pub daily: Vec<DailyUsage>,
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

    pub(super) fn entries(&self) -> Vec<UsageEntry> {
        self.read().unwrap_or_default()
    }

    /// Ein beschädigtes Zeichen kostet nur seine Zeile, nicht die ganze Datei.
    fn read(&self) -> std::io::Result<Vec<UsageEntry>> {
        let bytes = match fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect())
    }

    /// Nur die Summe. Anders als [`UsageLedger::summary`] meldet sie eine
    /// unlesbare Datei, statt sie für leer zu halten.
    pub fn totals(
        &self,
        since: Option<i64>,
        project: Option<&Path>,
    ) -> Result<UsageTotals, HistoryError> {
        let entries = self
            .read()
            .map_err(|e| HistoryError::Storage(e.to_string()))?;
        let mut totals = UsageTotals::default();
        for entry in entries.iter().filter(|e| matches(e, since, project)) {
            totals.add(entry);
        }
        Ok(totals)
    }

    /// Dollar je Token aus den letzten Läufen, für die der Agent Kosten
    /// gemeldet hat. Mit `model` zählen nur Läufe mit diesem Modell.
    pub fn rate(&self, harness: HarnessKind, model: Option<&str>) -> Option<f64> {
        const RECENT: usize = 20;
        let entries = self.entries();
        let priced = |own_model: bool| {
            let (cost, tokens) = entries
                .iter()
                .rev()
                .filter(|e| e.harness == harness)
                .filter(|e| !own_model || e.model.as_deref() == model)
                .filter_map(|e| Some((e.cost_usd.and_then(valid_cost)?, e.tokens?.total())))
                .filter(|(cost, tokens)| *cost > 0.0 && *tokens > 0)
                .take(RECENT)
                .fold((0.0, 0), |sum, e| (sum.0 + e.0, sum.1 + e.1));
            (tokens > 0).then_some(cost / tokens as f64)
        };
        match model {
            // Ein anderes Modell kann ein Vielfaches kosten.
            Some(_) => priced(true),
            None => priced(false),
        }
    }

    fn filtered(&self, since: Option<i64>, project: Option<&Path>) -> Vec<UsageEntry> {
        self.entries()
            .into_iter()
            .filter(|entry| matches(entry, since, project))
            .collect()
    }

    /// Verbrauch ab `since` (Unix-Sekunden), optional nur für ein Projekt.
    /// Gruppen sind nach Kosten, dann nach Tokens absteigend sortiert; Tagesverlauf chronologisch.
    pub fn summary(&self, since: Option<i64>, project: Option<&Path>) -> UsageSummary {
        summarize(self.filtered(since, project))
    }

    /// Wie [`UsageLedger::summary`], aber nur bis vor `until`. Meldet eine
    /// unlesbare Datei, statt sie für leer zu halten.
    pub fn between(
        &self,
        since: Option<i64>,
        until: i64,
        project: Option<&Path>,
    ) -> Result<UsageSummary, HistoryError> {
        let mut entries = self
            .read()
            .map_err(|e| HistoryError::Storage(e.to_string()))?;
        entries.retain(|e| e.at < until && matches(e, since, project));
        Ok(summarize(entries))
    }

    /// Exportiert gefilterte Einträge als RFC-4180-CSV mit Schutz vor Formel-Injection.
    pub fn export_csv(
        &self,
        since: Option<i64>,
        until: Option<i64>,
        project: Option<&Path>,
    ) -> String {
        let mut entries = self.filtered(since, project);
        entries.retain(|e| until.is_none_or(|until| e.at < until));
        export_csv(&entries)
    }
}

fn summarize(entries: Vec<UsageEntry>) -> UsageSummary {
    let mut summary = UsageSummary::default();
    let mut models: HashMap<(HarnessKind, Option<String>), UsageTotals> = HashMap::new();
    let mut projects: HashMap<PathBuf, UsageTotals> = HashMap::new();
    let mut kinds: HashMap<Option<String>, UsageTotals> = HashMap::new();
    let mut days: BTreeMap<String, UsageTotals> = BTreeMap::new();
    for entry in entries {
        summary.total.add(&entry);
        models
            .entry((entry.harness, entry.model.clone()))
            .or_default()
            .add(&entry);
        projects
            .entry(entry.project.clone())
            .or_default()
            .add(&entry);
        kinds.entry(entry.kind.clone()).or_default().add(&entry);
        days.entry(utc_date(entry.at)).or_default().add(&entry);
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
    summary.by_kind = kinds
        .into_iter()
        .map(|(key, totals)| UsageGroup {
            key,
            harness: None,
            totals,
        })
        .collect();
    summary.daily = days
        .into_iter()
        .map(|(date, totals)| DailyUsage { date, totals })
        .collect();
    sort(&mut summary.by_model);
    sort(&mut summary.by_project);
    sort(&mut summary.by_kind);
    summary
}

fn matches(entry: &UsageEntry, since: Option<i64>, project: Option<&Path>) -> bool {
    !since.is_some_and(|s| entry.at < s) && !project.is_some_and(|p| entry.project != p)
}

/// Exportiert Verbrauchszeilen als RFC-4180-CSV und neutralisiert führende Formelzeichen.
pub fn export_csv(entries: &[UsageEntry]) -> String {
    let mut out = String::from(
        "date,timestamp,project,harness,model,kind,cost_usd,input_tokens,output_tokens\n",
    );
    for e in entries {
        let date = utc_date(e.at);
        let project = e.project.to_string_lossy();
        let harness = serde_json::to_value(e.harness)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        let model = e.model.as_deref().unwrap_or("");
        let kind = e.kind.as_deref().unwrap_or("");
        let cost = e
            .cost_usd
            .and_then(valid_cost)
            .map(|c| format!("{c:.6}"))
            .unwrap_or_default();
        let input = e.tokens.map(|t| t.input.to_string()).unwrap_or_default();
        let output = e.tokens.map(|t| t.output.to_string()).unwrap_or_default();
        let fields = [
            csv_cell(&date),
            e.at.to_string(),
            csv_cell(&project),
            csv_cell(&harness),
            csv_cell(model),
            csv_cell(kind),
            cost,
            input,
            output,
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

fn csv_cell(raw: &str) -> String {
    let safe = if raw.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

/// Rechnet Unix-Sekunden per Ganzzahl-Algorithmus (Howard Hinnant) in `YYYY-MM-DD` (UTC) um.
fn utc_date(timestamp: i64) -> String {
    let days = timestamp.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    format!("{year:04}-{m:02}-{d:02}")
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
