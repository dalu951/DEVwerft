//! Eine Sitzung, wie sie im Verlauf steht: Aufträge, Antworten, Arbeitsschritte
//! und Ergebnisse, dazu Agent, Modell, Kosten und Tokens.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::attachments::Selection;
use crate::harness::{HarnessKind, Limit, SessionEvent, Tokens};

use super::queue::Queued;

/// Längster Titel in der Verlaufsliste.
const MAX_TITLE: usize = 90;
/// Mehr Einträge hebt der Verlauf je Sitzung nicht auf. Ältere Arbeitsschritte
/// fallen zuerst weg, Aufträge und Ergebnisse bleiben.
pub(super) const MAX_ENTRIES: usize = 1500;

/// Ein Eintrag im Verlauf. Gleiche Form wie in der Oberfläche.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Entry {
    Task {
        text: String,
        /// Namen der Anhänge (ADR-0065).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<String>,
        /// Der Stand der Dateien davor (ADR-0075).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checkpoint: Option<String>,
    },
    Text {
        text: String,
    },
    Tool {
        name: String,
        detail: String,
        failed: bool,
    },
    Notice {
        text: String,
    },
    /// Freigabe oder Frage des Agenten (ADR-0026), mit der Antwort, sobald es
    /// eine gibt. So sieht die Oberfläche sie auch nach einem Ansichtswechsel.
    Request {
        event: SessionEvent,
        #[serde(default)]
        answered: Option<String>,
    },
    /// Der Mensch hat die Dateien zurückgesetzt (ADR-0075).
    Reset {
        /// Auf den Stand vor diesem Auftrag. `None`: Es hat ein Zurücksetzen
        /// umgekehrt.
        task: Option<String>,
        /// Der Stand, der seitdem gilt.
        to: String,
        /// Der Stand von unmittelbar davor.
        checkpoint: String,
    },
    Result {
        success: bool,
        summary: String,
        cost: Option<f64>,
        #[serde(default)]
        tokens: Option<Tokens>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionStatus {
    Running,
    Done,
    Failed,
    /// Lief noch, als Devwerft beendet wurde.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: String,
    pub project: PathBuf,
    pub harness: HarnessKind,
    pub model: Option<String>,
    pub title: String,
    /// Unix-Zeit in Sekunden.
    pub started_at: i64,
    pub updated_at: i64,
    /// ID der Unterhaltung beim Agenten, zum Fortsetzen.
    pub resume_id: Option<String>,
    pub status: SessionStatus,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
    /// Ordner mit den Anhängen aller Aufträge dieser Sitzung.
    #[serde(default)]
    pub attachments: Option<String>,
    pub entries: Vec<Entry>,
    /// Nachrichten, die noch auf den Agenten warten (ADR-0070).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queue: Vec<Queued>,
    /// Der letzte Lauf endete an einer Nutzungsgrenze (ADR-0079).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Limit>,
}

/// Kurzform für die Verlaufsliste, ohne Einträge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub project: PathBuf,
    pub harness: HarnessKind,
    pub model: Option<String>,
    pub title: String,
    pub started_at: i64,
    pub updated_at: i64,
    pub status: SessionStatus,
    pub cost_usd: Option<f64>,
    pub tokens: Option<Tokens>,
    /// Anzahl der Aufträge in dieser Sitzung.
    pub turns: usize,
    pub can_resume: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Limit>,
}

impl SessionRecord {
    pub fn new(id: &str, project: PathBuf, harness: HarnessKind, now: i64) -> Self {
        Self {
            id: id.to_string(),
            project,
            harness,
            model: None,
            title: String::new(),
            started_at: now,
            updated_at: now,
            resume_id: None,
            status: SessionStatus::Running,
            cost_usd: None,
            tokens: None,
            attachments: None,
            entries: Vec::new(),
            queue: Vec::new(),
            limit: None,
        }
    }

    /// Nimmt eine Unterhaltung auf, die außerhalb von DEVwerft geführt wurde.
    pub(super) fn extend(&mut self, entries: Vec<Entry>) {
        if let Some(Entry::Task { text, .. }) =
            entries.iter().find(|e| matches!(e, Entry::Task { .. }))
        {
            self.title = title_of(text);
        }
        for entry in entries {
            self.push(entry);
        }
    }

    /// Ein neuer Auftrag (der erste oder eine Nachfrage).
    pub fn begin_turn(&mut self, task: &str, now: i64) {
        if self.title.is_empty() {
            self.title = title_of(task);
        }
        self.entries.push(Entry::Task {
            text: task.to_string(),
            files: Vec::new(),
            checkpoint: None,
        });
        self.status = SessionStatus::Running;
        self.limit = None;
        self.updated_at = now;
    }

    /// Hält fest, welche Dateien zum letzten Auftrag gehören.
    pub fn attach(&mut self, chosen: &Selection) {
        self.attachments = Some(chosen.set.clone());
        if let Some(Entry::Task { files, .. }) = self.entries.last_mut() {
            files.clone_from(&chosen.files);
        }
    }

    /// Nimmt ein Ereignis des Agenten auf.
    pub fn apply(&mut self, event: &SessionEvent, now: i64) {
        self.updated_at = now;
        match event {
            SessionEvent::Started { session_id, model } => {
                if !session_id.is_empty() {
                    self.resume_id = Some(session_id.clone());
                }
                if let Some(model) = model.as_ref().filter(|m| !m.is_empty()) {
                    self.model = Some(model.clone());
                }
            }
            SessionEvent::Text { text } => self.push(Entry::Text { text: text.clone() }),
            SessionEvent::Tool { name, detail } => self.push(Entry::Tool {
                name: name.clone(),
                detail: detail.clone(),
                failed: false,
            }),
            SessionEvent::ToolFailed => {
                if let Some(Entry::Tool { failed, .. }) = self
                    .entries
                    .iter_mut()
                    .rev()
                    .find(|e| matches!(e, Entry::Tool { .. }))
                {
                    *failed = true;
                }
            }
            SessionEvent::Notice { message } => self.push(Entry::Notice {
                text: message.clone(),
            }),
            SessionEvent::Approval { .. } | SessionEvent::Question { .. } => {
                self.push(Entry::Request {
                    event: event.clone(),
                    answered: None,
                })
            }
            SessionEvent::Answered {
                request_id,
                summary,
            } => {
                if let Some(answered) = self.open_request(request_id) {
                    *answered = Some(summary.clone());
                }
            }
            SessionEvent::Limit { until } => self.limit = Some(Limit { until: *until }),
            SessionEvent::Heard { id } => self.heard(id),
            // Gehört zum Konto, nicht zur Unterhaltung.
            SessionEvent::Quota { .. } => {}
            SessionEvent::Finished {
                success,
                summary,
                session_id,
                cost_usd,
                tokens,
            } => {
                if let Some(id) = session_id.as_ref().filter(|id| !id.is_empty()) {
                    self.resume_id = Some(id.clone());
                }
                if let Some(cost) = cost_usd {
                    *self.cost_usd.get_or_insert(0.0) += cost;
                }
                if let Some(tokens) = tokens {
                    let total = self.tokens.get_or_insert_default();
                    total.input += tokens.input;
                    total.output += tokens.output;
                }
                self.unsay();
                // Was beim Ende noch offen war, hat sich erledigt.
                for entry in &mut self.entries {
                    if let Entry::Request {
                        answered: answered @ None,
                        ..
                    } = entry
                    {
                        *answered = Some("Nicht mehr nötig".into());
                    }
                }
                self.status = if *success {
                    SessionStatus::Done
                } else {
                    SessionStatus::Failed
                };
                self.push(Entry::Result {
                    success: *success,
                    summary: summary.clone(),
                    cost: *cost_usd,
                    tokens: *tokens,
                });
            }
        }
    }

    /// Antwortfeld einer noch offenen Anfrage.
    fn open_request(&mut self, id: &str) -> Option<&mut Option<String>> {
        for entry in self.entries.iter_mut().rev() {
            if let Entry::Request {
                event:
                    SessionEvent::Approval { request_id, .. }
                    | SessionEvent::Question { request_id, .. },
                answered,
            } = entry
                && answered.is_none()
                && request_id == id
            {
                return Some(answered);
            }
        }
        None
    }

    pub fn summary(&self) -> SessionSummary {
        SessionSummary {
            id: self.id.clone(),
            project: self.project.clone(),
            harness: self.harness,
            model: self.model.clone(),
            title: self.title.clone(),
            started_at: self.started_at,
            updated_at: self.updated_at,
            status: self.status,
            cost_usd: self.cost_usd,
            tokens: self.tokens,
            turns: self
                .entries
                .iter()
                .filter(|e| matches!(e, Entry::Task { .. }))
                .count(),
            can_resume: self.resume_id.is_some(),
            limit: self.limit,
        }
    }

    pub(super) fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            // Zuerst alte Arbeitsschritte und Hinweise opfern.
            let drop = self
                .entries
                .iter()
                .position(|e| matches!(e, Entry::Tool { .. } | Entry::Notice { .. }))
                .unwrap_or(0);
            self.entries.remove(drop);
        }
    }
}

pub(super) fn title_of(task: &str) -> String {
    let line = task.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    crate::harness::shorten(line.trim(), MAX_TITLE)
}
