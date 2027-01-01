//! Verlauf des geführten Feature-Ablaufs (ADR-0024). Jeder Ablauf wird mit
//! seinen Fortschrittsmeldungen als eine JSON-Datei abgelegt, damit er nach
//! einem Ansichtswechsel oder Neustart wieder angezeigt werden kann.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{HistoryError, SessionStatus, is_valid_id};
use crate::attachments::Selection;
use crate::flow::{FlowEvent, FlowRequest, LinkedIssue, Phase, Progress};
use crate::harness::{Autonomy, HarnessKind, Limit, Tokens};

/// Längster Titel in der Liste.
const MAX_TITLE: usize = 90;
/// So beginnen die IDs der Abläufe von „Mein Produkt“ (ADR-0039).
pub const PRODUCT_RUN: &str = "weg-";
/// Mehr Meldungen hebt der Verlauf je Ablauf nicht auf. Arbeitsschritte des
/// Agenten fallen zuerst weg; Phasen, Prüfungen, Plan und Ergebnis bleiben.
const MAX_EVENTS: usize = 800;

/// Ergebnis eines abgeschlossenen Ablaufs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowResult {
    pub success: bool,
    pub summary: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub pr_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowRecord {
    pub id: String,
    pub project: PathBuf,
    pub harness: HarnessKind,
    pub model: Option<String>,
    /// Kurzer Titel für die Liste.
    pub title: String,
    /// Das Ziel in den Worten des Nutzers, leer bei einer Roadmap-Aufgabe.
    pub goal: String,
    /// ID der Roadmap-Aufgabe, falls der Ablauf eine bearbeitet.
    pub task: Option<String>,
    /// Verknüpftes Issue (ADR-0032), falls der Ablauf eines bearbeitet.
    #[serde(default)]
    pub issue: Option<LinkedIssue>,
    /// Bilder und Dateien, damit ein neuer Versuch sie wieder mitbekommt.
    #[serde(default)]
    pub attachments: Option<Selection>,
    pub autonomy: Autonomy,
    pub publish: bool,
    /// Ergebnis der Forschung, das jeder Schritt mitbekommt (ADR-0030).
    #[serde(default)]
    pub research: Option<String>,
    #[serde(default)]
    pub prove: bool,
    /// Der letzte geprüfte Stand (ADR-0079). Fehlt, bis der Branch steht.
    #[serde(default)]
    pub progress: Option<Progress>,
    /// Gesetzt, wenn der Ablauf an einer Nutzungsgrenze steht.
    #[serde(default)]
    pub limit: Option<Limit>,
    /// Unix-Zeit in Sekunden.
    pub started_at: i64,
    pub updated_at: i64,
    pub status: SessionStatus,
    pub result: Option<FlowResult>,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
    pub events: Vec<FlowEvent>,
}

/// Kurzform für die Liste, ohne Meldungen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowSummary {
    pub id: String,
    pub project: PathBuf,
    pub harness: HarnessKind,
    pub model: Option<String>,
    pub title: String,
    pub goal: String,
    pub task: Option<String>,
    #[serde(default)]
    pub issue: Option<LinkedIssue>,
    pub attachments: Option<Selection>,
    pub autonomy: Autonomy,
    pub publish: bool,
    #[serde(default)]
    pub prove: bool,
    pub started_at: i64,
    pub updated_at: i64,
    pub status: SessionStatus,
    pub result: Option<FlowResult>,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
    #[serde(default)]
    pub limit: Option<Limit>,
    /// Mit diesem Schritt ginge es weiter. Fehlt, wenn es nichts fortzusetzen gibt.
    #[serde(default)]
    pub resume: Option<Phase>,
}

impl FlowRecord {
    /// Neuer Eintrag für einen Auftrag. `title` ist das, was die Oberfläche
    /// als Feature anzeigt (bei Roadmap-Aufgaben „ID: Titel“).
    pub fn new(id: &str, request: &FlowRequest, title: &str, now: i64) -> Self {
        let title = title.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        Self {
            id: id.to_string(),
            project: request.workdir.clone(),
            harness: request.harness,
            model: None,
            title: crate::harness::shorten(title.trim(), MAX_TITLE),
            goal: request.goal.clone(),
            task: request.task.clone(),
            issue: request.issue.clone(),
            attachments: request.attachments.clone(),
            autonomy: request.autonomy,
            publish: request.publish,
            research: request.research.clone(),
            prove: request.prove,
            progress: None,
            limit: None,
            started_at: now,
            updated_at: now,
            status: SessionStatus::Running,
            result: None,
            cost_usd: None,
            tokens: None,
            events: Vec::new(),
        }
    }

    /// Nimmt eine Meldung des Ablaufs auf.
    pub fn apply(&mut self, event: &FlowEvent, now: i64) {
        self.updated_at = now;
        if let FlowEvent::Finished {
            success,
            summary,
            branch,
            commit,
            pr_url,
        } = event
        {
            self.status = if *success {
                SessionStatus::Done
            } else {
                SessionStatus::Failed
            };
            self.result = Some(FlowResult {
                success: *success,
                summary: summary.clone(),
                branch: branch.clone(),
                commit: commit.clone(),
                pr_url: pr_url.clone(),
            });
        }
        match event {
            FlowEvent::Limit { until } => self.limit = Some(Limit { until: *until }),
            FlowEvent::Resumed { .. } => self.reopen(),
            _ => {}
        }
        self.events.push(event.clone());
        if self.events.len() > MAX_EVENTS
            && let Some(drop) = self
                .events
                .iter()
                .position(|e| matches!(e, FlowEvent::Activity { .. }))
        {
            self.events.remove(drop);
        }
    }

    /// Gehört der Ablauf zu „Mein Produkt“?
    pub fn of_product(&self) -> bool {
        self.id.starts_with(PRODUCT_RUN)
    }

    /// Der Zwischenstand, falls der Ablauf nicht fertig wurde.
    pub fn resumable(&self) -> Option<&Progress> {
        self.progress
            .as_ref()
            .filter(|_| self.status != SessionStatus::Done)
    }

    /// Der Ablauf läuft wieder.
    pub fn reopen(&mut self) {
        self.status = SessionStatus::Running;
        self.result = None;
        self.limit = None;
    }

    /// Der ursprüngliche Auftrag.
    pub fn request(&self) -> FlowRequest {
        FlowRequest {
            harness: self.harness,
            workdir: self.project.clone(),
            goal: self.goal.clone(),
            autonomy: self.autonomy,
            publish: self.publish,
            task: self.task.clone(),
            research: self.research.clone(),
            issue: self.issue.clone(),
            attachments: self.attachments.clone(),
            prove: self.prove,
        }
    }

    /// Hält fest, was der Agent verbraucht hat.
    pub fn spent(&mut self, model: Option<String>, cost_usd: Option<f64>, tokens: Option<Tokens>) {
        if model.is_some() {
            self.model = model;
        }
        self.cost_usd = cost_usd;
        self.tokens = tokens;
    }

    /// Ob die Meldung gleich gespeichert werden sollte. Arbeitsschritte kommen
    /// oft und sind flüchtig; sie werden mit der nächsten wichtigen Meldung
    /// geschrieben.
    pub fn worth_saving(event: &FlowEvent) -> bool {
        !matches!(event, FlowEvent::Activity { .. })
    }

    pub fn summary(&self) -> FlowSummary {
        FlowSummary {
            id: self.id.clone(),
            project: self.project.clone(),
            harness: self.harness,
            model: self.model.clone(),
            title: self.title.clone(),
            goal: self.goal.clone(),
            task: self.task.clone(),
            issue: self.issue.clone(),
            attachments: self.attachments.clone(),
            autonomy: self.autonomy,
            publish: self.publish,
            prove: self.prove,
            started_at: self.started_at,
            updated_at: self.updated_at,
            status: self.status,
            result: self.result.clone(),
            cost_usd: self.cost_usd,
            tokens: self.tokens,
            limit: self.limit,
            resume: self.resumable().map(Progress::next),
        }
    }
}

/// Ablage: eine JSON-Datei je Ablauf in einem eigenen Ordner.
#[derive(Clone)]
pub struct FlowStore {
    dir: PathBuf,
}

impl FlowStore {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, id: &str) -> Result<PathBuf, HistoryError> {
        if !is_valid_id(id) {
            return Err(HistoryError::InvalidId);
        }
        Ok(self.dir.join(format!("{id}.json")))
    }

    /// Schreibt atomar über eine eindeutige Zwischendatei.
    pub fn save(&self, record: &FlowRecord) -> Result<(), HistoryError> {
        let file = self.file(&record.id)?;
        let text =
            serde_json::to_string(record).map_err(|e| HistoryError::Storage(e.to_string()))?;
        crate::storage::write_atomic(&file, text.as_bytes())
            .map_err(|e| HistoryError::Storage(e.to_string()))
    }

    pub fn load(&self, id: &str) -> Result<FlowRecord, HistoryError> {
        let file = self.file(id)?;
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Err(HistoryError::NotFound);
            }
            Err(err) => return Err(HistoryError::Storage(err.to_string())),
        };
        serde_json::from_str(&text).map_err(|e| HistoryError::Storage(e.to_string()))
    }

    /// Abläufe eines Projekts, neueste zuerst. Als laufend gespeicherte
    /// Abläufe, die nicht in `live` stehen, gelten als unterbrochen.
    pub fn list(&self, project: &Path, live: &[String]) -> Vec<FlowSummary> {
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut list: Vec<FlowSummary> = dir
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| fs::read_to_string(e.path()).ok())
            .filter_map(|text| serde_json::from_str::<FlowRecord>(&text).ok())
            .filter(|r| r.project == project)
            .map(|r| {
                let mut summary = r.summary();
                if summary.status == SessionStatus::Running && !live.contains(&summary.id) {
                    summary.status = SessionStatus::Interrupted;
                }
                summary
            })
            .collect();
        list.sort_by_key(|s| std::cmp::Reverse(s.started_at));
        list
    }

    /// Ordner mit Anhängen, die in diesem Verlauf vorkommen.
    pub fn attachment_sets(&self) -> Result<HashSet<String>, HistoryError> {
        super::store::sets_in(&self.dir, |attachments| attachments["set"].as_str())
    }

    pub fn delete(&self, id: &str) -> Result<(), HistoryError> {
        match fs::remove_file(self.file(id)?) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(HistoryError::Storage(err.to_string())),
        }
    }
}
