//! Übersetzt die Ereignis-Ausgabe der Harnesses in wenige, einfache
//! Ereignisse. Claude Code und Qwen Code teilen ein Format (`system`,
//! `assistant`, `user`, `result`), Codex, Kimi Code, OpenCode und Gemini CLI
//! haben je ein eigenes (ADR-0017). Unbekanntes wird übersprungen, damit neue
//! Felder oder Ereignistypen die App nicht brechen.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::acp::{Acp, AcpOrder};
use super::answer::{Answer, AnswerError, control_response};
use super::antigravity;
use super::codex::{Codex, CodexOrder};
use super::dialog::{Dialog, Reach};
use super::limit;
use super::retired;

const MAX_DETAIL: usize = 120;
/// Bei Freigaben zeigt Devwerft mehr vom Befehl, damit man weiß, was man erlaubt.
pub(super) const MAX_APPROVAL_DETAIL: usize = 600;
const MAX_PLAN: usize = 4000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SessionEvent {
    Started {
        session_id: String,
        model: Option<String>,
    },
    /// Text, den der Agent an den Menschen richtet.
    Text { text: String },
    /// Ein Arbeitsschritt, z. B. Datei bearbeiten oder Befehl ausführen.
    Tool { name: String, detail: String },
    /// Der letzte Arbeitsschritt ist fehlgeschlagen.
    ToolFailed,
    /// Hinweise am Rand, z. B. Wiederholungen oder Warnungen.
    Notice { message: String },
    Finished {
        success: bool,
        summary: String,
        session_id: Option<String>,
        cost_usd: Option<f64>,
        /// Verbrauchte Tokens, soweit das Harness sie meldet.
        tokens: Option<Tokens>,
    },
    /// Der Agent wartet auf eine Freigabe, z. B. für einen Befehl (ADR-0026).
    Approval {
        request_id: String,
        tool: String,
        /// Befehl, Pfad oder Plan, um den es geht.
        detail: String,
        /// Kurze Begründung des Agenten, falls vorhanden.
        reason: Option<String>,
    },
    /// Der Agent stellt eine oder mehrere Fragen mit Antwortmöglichkeiten.
    Question {
        request_id: String,
        questions: Vec<Question>,
    },
    /// Eine Freigabe oder Frage ist erledigt: beantwortet (am Desktop oder
    /// auf dem Handy) oder vom Agenten zurückgezogen.
    Answered { request_id: String, summary: String },
    /// Der Anbieter des Agenten nimmt gerade nichts mehr an (ADR-0079). Kommt
    /// unmittelbar vor dem gescheiterten [`SessionEvent::Finished`].
    Limit { until: Option<i64> },
    /// Der Agent hat eine Nachricht gelesen, die ihm während der Arbeit
    /// gesagt wurde (ADR-0070).
    Heard { id: String },
    /// Was vom Kontingent beim Anbieter noch übrig ist (ADR-0086).
    Quota { windows: Vec<QuotaWindow> },
}

/// Ein Zeitraum, für den der Anbieter ein Kontingent zählt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaWindow {
    /// Rest in Prozent.
    pub left: u8,
    /// Länge des Zeitraums.
    pub minutes: Option<u64>,
    /// Ab wann wieder alles frei ist (Unix-Sekunden).
    pub until: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub question: String,
    /// Kurzes Stichwort, z. B. „Datenbank“.
    #[serde(default)]
    pub header: String,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default, rename = "multiSelect", alias = "multi_select")]
    pub multi_select: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// Eine offene Anfrage des Agenten mit ihrer vollständigen Eingabe. Die
/// Eingabe bleibt auf dem Desktop: Sie wird für die Antwort gebraucht, aber
/// nie an Oberfläche oder Handy geschickt (sie kann ganze Dateien enthalten).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenRequest {
    pub request_id: String,
    pub tool: String,
    pub input: Value,
}

impl OpenRequest {
    pub fn is_question(&self) -> bool {
        self.tool == QUESTION_TOOL
    }
}

/// Werkzeug, mit dem Claude Code Fragen stellt.
pub const QUESTION_TOOL: &str = "AskUserQuestion";

/// Verbrauchte Tokens eines Laufs. `input` zählt zwischengespeicherte
/// Eingaben mit, `output` die Antworten des Modells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

impl Tokens {
    pub fn total(self) -> u64 {
        self.input + self.output
    }

    fn add(&mut self, other: Tokens) {
        self.input += other.input;
        self.output += other.output;
    }
}

/// Welches Ausgabeformat ein Harness schreibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamFormat {
    /// `claude -p --output-format stream-json`, ebenso Qwen Code.
    #[default]
    Claude,
    /// `codex exec --json`
    Codex,
    /// `kimi --prompt … --output-format stream-json`
    Kimi,
    /// `opencode run --format json`
    OpenCode,
    /// `gemini --prompt … --output-format stream-json`
    Gemini,
    /// `agy --input-format stream-json --output-format stream-json`
    Antigravity,
}

/// Liest Zeile für Zeile. Merkt sich, was manche Formate erst am Ende
/// liefern: Sitzungs-ID, letzte Antwort, Kosten und Fehler.
#[derive(Debug, Default)]
pub struct StreamParser {
    format: StreamFormat,
    session_id: Option<String>,
    started: bool,
    last_text: Option<String>,
    /// Gemini CLI und Antigravity CLI schicken Antworten in Stücken.
    pending: String,
    cost_usd: f64,
    tokens: Option<Tokens>,
    error: Option<String>,
    /// Bis wann die Nutzungsgrenze gilt, die der Agent zuletzt gemeldet hat.
    limited_until: Option<i64>,
    /// Neue Anfragen seit dem letzten [`StreamParser::take_requests`].
    requests: Vec<OpenRequest>,
    /// Zeilen, die ohne `dialog` für den Agenten entstanden sind.
    replies: Vec<String>,
    /// Wie oft es nach einer Ablehnung von selbst weiterging.
    nudges: usize,
    /// Spricht die App mit dem Agenten, gilt das statt `format`.
    dialog: Option<Box<dyn Dialog>>,
}

impl StreamParser {
    pub fn new(format: StreamFormat) -> Self {
        Self {
            format,
            ..Self::default()
        }
    }

    /// Für Agenten, die über das Agent Client Protocol nachfragen (ADR-0082).
    pub fn acp(order: AcpOrder) -> Self {
        Self {
            dialog: Some(Box::new(Acp::new(order))),
            ..Self::default()
        }
    }

    /// Für Codex mit Rückfragen (ADR-0086).
    pub fn codex(order: CodexOrder) -> Self {
        Self {
            dialog: Some(Box::new(Codex::new(order))),
            ..Self::default()
        }
    }

    /// Wie weit das Gespräch gekommen ist, falls es eines gibt.
    pub(super) fn reach(&self) -> Option<Reach> {
        self.dialog.as_ref().map(|dialog| dialog.reach())
    }

    /// Zeilen, die seit dem letzten Aufruf für den Agenten entstanden sind.
    pub fn take_replies(&mut self) -> Vec<String> {
        match &mut self.dialog {
            Some(dialog) => dialog.take_replies(),
            None => std::mem::take(&mut self.replies),
        }
    }

    /// Formt die Antwort auf eine Anfrage: die Zeilen für den Agenten und eine
    /// kurze Zusammenfassung.
    pub fn answer(
        &mut self,
        open: &OpenRequest,
        answer: &Answer,
    ) -> Result<(Vec<String>, String), AnswerError> {
        match &mut self.dialog {
            Some(dialog) => {
                let summary = dialog.answer(open, answer)?;
                Ok((dialog.take_replies(), summary))
            }
            None => control_response(open, answer).map(|(line, summary)| (vec![line], summary)),
        }
    }

    pub fn line(&mut self, line: &str) -> Vec<SessionEvent> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return vec![SessionEvent::Notice {
                message: shorten(line, 300),
            }];
        };
        if let Some(dialog) = &mut self.dialog {
            let mut events = dialog.line(&value);
            self.limited_until = dialog.limited_until();
            self.name_limit(&mut events);
            return events;
        }
        let mut events = match self.format {
            StreamFormat::Claude => self.claude_line(&value),
            StreamFormat::Codex => self.codex_line(&value),
            StreamFormat::Kimi => self.kimi_line(&value),
            StreamFormat::OpenCode => self.opencode_line(&value),
            StreamFormat::Gemini => self.gemini_line(&value),
            StreamFormat::Antigravity => self.antigravity_line(&value),
        };
        for event in &events {
            if let SessionEvent::Text { text } = event {
                self.last_text = Some(text.clone());
            }
        }
        if self.format == StreamFormat::Gemini {
            show_way_out(&mut events);
        }
        self.name_limit(&mut events);
        events
    }

    /// Schließt den Lauf ab, wenn das Harness selbst kein Schlussereignis
    /// geschrieben hat (Kimi Code, OpenCode, Abbrüche). `exit_ok` ist der
    /// Exit-Code, `stderr` die Fehlerausgabe des Prozesses.
    pub fn finish(
        &mut self,
        exit_ok: bool,
        exit_code: Option<i32>,
        stderr: &str,
    ) -> Vec<SessionEvent> {
        let mut events = match &mut self.dialog {
            Some(dialog) => {
                self.session_id = dialog.session().map(str::to_string);
                self.cost_usd = dialog.cost_usd().unwrap_or_default();
                self.tokens = dialog.tokens();
                dialog.flush()
            }
            None => self.flush_pending(),
        };
        for event in &events {
            if let SessionEvent::Text { text } = event {
                self.last_text = Some(text.clone());
            }
        }
        // Ein Gespräch endet nie vor seinem Ergebnis.
        let success = exit_ok && self.error.is_none() && self.dialog.is_none();
        let summary = if success {
            self.last_text.clone().unwrap_or_default()
        } else if let Some(error) = &self.error {
            error.clone()
        } else if let Some(way_out) = retired::way_out(stderr) {
            way_out
        } else if !stderr.trim().is_empty() {
            shorten(stderr.trim(), 600)
        } else {
            match exit_code {
                Some(code) => format!("Der Agent wurde mit Code {code} beendet."),
                None => "Der Agent wurde beendet.".into(),
            }
        };
        events.push(SessionEvent::Finished {
            success,
            summary,
            session_id: self.session_id.clone(),
            cost_usd: (self.cost_usd > 0.0).then_some(self.cost_usd),
            tokens: self.tokens,
        });
        self.name_limit(&mut events);
        events
    }

    /// Stellt einem Ende wegen einer Nutzungsgrenze [`SessionEvent::Limit`]
    /// voran.
    fn name_limit(&self, events: &mut Vec<SessionEvent>) {
        let now = chrono::Utc::now().timestamp();
        let found = events.iter().enumerate().find_map(|(at, e)| match e {
            SessionEvent::Finished {
                success: false,
                summary,
                ..
            } => Some((at, limit::recognize(summary, now)?)),
            _ => None,
        });
        if let Some((at, limit)) = found {
            let told = self.limited_until.and_then(|t| limit::plausible(t, now));
            let until = told.or(limit.until);
            events.insert(at, SessionEvent::Limit { until });
        }
    }

    /// Anfragen, die seit dem letzten Aufruf dazugekommen sind, mit ihrer
    /// vollständigen Eingabe (siehe [`OpenRequest`]).
    pub fn take_requests(&mut self) -> Vec<OpenRequest> {
        match &mut self.dialog {
            Some(dialog) => dialog.take_requests(),
            None => std::mem::take(&mut self.requests),
        }
    }

    // ---------- Claude Code / Qwen Code ----------

    fn claude_line(&mut self, value: &Value) -> Vec<SessionEvent> {
        match value.get("type").and_then(Value::as_str) {
            Some("rate_limit_event") => {
                let info = value.get("rate_limit_info").unwrap_or(&Value::Null);
                let refused = info.get("status").and_then(Value::as_str) == Some("rejected");
                self.limited_until = info
                    .get("resetsAt")
                    .and_then(Value::as_i64)
                    .filter(|_| refused);
                Vec::new()
            }
            Some("control_request") => self.control_request(value).into_iter().collect(),
            Some("control_cancel_request") => str_field(value, "request_id")
                .map(|request_id| SessionEvent::Answered {
                    request_id,
                    summary: "Vom Agenten zurückgezogen".into(),
                })
                .into_iter()
                .collect(),
            Some("user") if value.get("isReplay").and_then(Value::as_bool) == Some(true) => {
                str_field(value, "uuid")
                    .map(|id| SessionEvent::Heard { id })
                    .into_iter()
                    .collect()
            }
            _ => claude_line(value),
        }
    }

    /// `can_use_tool` aus dem Steuerprotokoll: Freigabe oder Frage.
    fn control_request(&mut self, value: &Value) -> Option<SessionEvent> {
        let request_id = str_field(value, "request_id")?;
        let request = value.get("request")?;
        if request.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
            return None;
        }
        let tool = str_field(request, "tool_name").unwrap_or_else(|| "Werkzeug".into());
        let input = request.get("input").cloned().unwrap_or(Value::Null);
        let event = if tool == QUESTION_TOOL {
            let questions: Vec<Question> = input
                .get("questions")
                .cloned()
                .and_then(|q| serde_json::from_value(q).ok())
                .unwrap_or_default();
            SessionEvent::Question {
                request_id: request_id.clone(),
                questions,
            }
        } else {
            SessionEvent::Approval {
                request_id: request_id.clone(),
                tool: tool.clone(),
                detail: approval_detail(&tool, &input),
                reason: str_field(request, "decision_reason")
                    .or_else(|| str_field(request, "description"))
                    .map(|r| shorten(&r, 300)),
            }
        };
        self.requests.push(OpenRequest {
            request_id,
            tool,
            input,
        });
        Some(event)
    }

    fn count(&mut self, tokens: Option<Tokens>) {
        if let Some(tokens) = tokens {
            self.tokens.get_or_insert_default().add(tokens);
        }
    }

    fn start_once(&mut self, session_id: &str, model: Option<String>) -> Option<SessionEvent> {
        if session_id.is_empty() {
            return None;
        }
        self.session_id = Some(session_id.to_string());
        if self.started {
            return None;
        }
        self.started = true;
        Some(SessionEvent::Started {
            session_id: session_id.to_string(),
            model,
        })
    }

    fn flush_pending(&mut self) -> Vec<SessionEvent> {
        let text = std::mem::take(&mut self.pending);
        let text = text.trim();
        if text.is_empty() {
            Vec::new()
        } else {
            vec![SessionEvent::Text {
                text: text.to_string(),
            }]
        }
    }

    // ---------- Codex ----------

    fn codex_line(&mut self, value: &Value) -> Vec<SessionEvent> {
        match value.get("type").and_then(Value::as_str) {
            Some("thread.started") => {
                let id = str_field(value, "thread_id").unwrap_or_default();
                self.start_once(&id, None).into_iter().collect()
            }
            Some("item.started") => value
                .get("item")
                .and_then(codex_item_started)
                .into_iter()
                .collect(),
            Some("item.completed") => value
                .get("item")
                .map(|item| self.codex_item_completed(item))
                .unwrap_or_default(),
            Some("error") => str_field(value, "message")
                .map(|message| SessionEvent::Notice {
                    message: shorten(&message, 300),
                })
                .into_iter()
                .collect(),
            Some("turn.completed") => {
                self.count(value.get("usage").map(|u| Tokens {
                    input: u64_at(u, "/input_tokens"),
                    output: u64_at(u, "/output_tokens"),
                }));
                vec![SessionEvent::Finished {
                    success: true,
                    summary: self.last_text.clone().unwrap_or_default(),
                    session_id: self.session_id.clone(),
                    cost_usd: None,
                    tokens: self.tokens,
                }]
            }
            Some("turn.failed") => {
                let message = value
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Der Agent ist gescheitert.");
                vec![SessionEvent::Finished {
                    success: false,
                    summary: shorten(message, 600),
                    session_id: self.session_id.clone(),
                    cost_usd: None,
                    tokens: self.tokens,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn codex_item_completed(&mut self, item: &Value) -> Vec<SessionEvent> {
        match item.get("type").and_then(Value::as_str) {
            Some("agent_message") => text_event(str_field(item, "text")),
            Some("command_execution") => {
                let failed = item.get("exit_code").and_then(Value::as_i64).unwrap_or(0) != 0
                    || item.get("status").and_then(Value::as_str) == Some("failed");
                if failed {
                    vec![SessionEvent::ToolFailed]
                } else {
                    Vec::new()
                }
            }
            // Dateiänderungen kommen nur als abgeschlossenes Element.
            Some("file_change") => {
                let paths: Vec<&str> = item
                    .get("changes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|c| c.get("path").and_then(Value::as_str))
                    .collect();
                let mut events = vec![SessionEvent::Tool {
                    name: "edit".into(),
                    detail: shorten(&paths.join(", "), MAX_DETAIL),
                }];
                if item.get("status").and_then(Value::as_str) == Some("failed") {
                    events.push(SessionEvent::ToolFailed);
                }
                events
            }
            Some("mcp_tool_call") => {
                if item.get("status").and_then(Value::as_str) == Some("failed") {
                    vec![SessionEvent::ToolFailed]
                } else {
                    Vec::new()
                }
            }
            Some("error") => {
                // Warnungen (z. B. zu Modell-Metadaten oder zur Länge der
                // Skill-Liste) betreffen Codex selbst und bleiben im Hintergrund.
                let message = str_field(item, "message").unwrap_or_default();
                let warning = item.get("severity").and_then(Value::as_str) == Some("warning");
                if warning || message.is_empty() {
                    Vec::new()
                } else {
                    vec![SessionEvent::Notice {
                        message: shorten(&message, 300),
                    }]
                }
            }
            _ => Vec::new(),
        }
    }

    // ---------- Kimi Code ----------

    fn kimi_line(&mut self, value: &Value) -> Vec<SessionEvent> {
        match value.get("role").and_then(Value::as_str) {
            Some("assistant") => {
                let mut events = text_event(kimi_content(value));
                for call in value
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let name = call
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .unwrap_or("Werkzeug");
                    let input = call
                        .pointer("/function/arguments")
                        .and_then(Value::as_str)
                        .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
                    events.push(SessionEvent::Tool {
                        name: name.to_string(),
                        detail: input.as_ref().map(tool_detail).unwrap_or_default(),
                    });
                }
                events
            }
            Some("meta") => match value.get("type").and_then(Value::as_str) {
                Some("session.resume_hint") => {
                    let id = str_field(value, "session_id").unwrap_or_default();
                    self.start_once(&id, None).into_iter().collect()
                }
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    // ---------- OpenCode ----------

    fn opencode_line(&mut self, value: &Value) -> Vec<SessionEvent> {
        let mut events: Vec<SessionEvent> = str_field(value, "sessionID")
            .and_then(|id| self.start_once(&id, None))
            .into_iter()
            .collect();
        let part = value.get("part").unwrap_or(&Value::Null);
        match value.get("type").and_then(Value::as_str) {
            Some("text") => events.extend(text_event(str_field(part, "text"))),
            Some("tool_use") => {
                let state = part.get("state").unwrap_or(&Value::Null);
                let detail = state
                    .get("input")
                    .map(tool_detail)
                    .filter(|d| !d.is_empty())
                    .or_else(|| str_field(state, "title").map(|t| shorten(&t, MAX_DETAIL)))
                    .unwrap_or_default();
                events.push(SessionEvent::Tool {
                    name: str_field(part, "tool").unwrap_or_else(|| "Werkzeug".into()),
                    detail,
                });
                if state.get("status").and_then(Value::as_str) == Some("error") {
                    events.push(SessionEvent::ToolFailed);
                }
            }
            Some("step_finish") => {
                self.cost_usd += part.get("cost").and_then(Value::as_f64).unwrap_or(0.0);
                self.count(part.get("tokens").map(|t| Tokens {
                    input: u64_at(t, "/input")
                        + u64_at(t, "/cache/read")
                        + u64_at(t, "/cache/write"),
                    output: u64_at(t, "/output") + u64_at(t, "/reasoning"),
                }));
            }
            // Version 2 versucht es minutenlang erneut; einmal melden reicht.
            Some("retry") if u64_at(value, "/attempt") <= 2 => {
                if let Some(message) = value.pointer("/error/message").and_then(Value::as_str) {
                    events.push(SessionEvent::Notice {
                        message: shorten(message, 300),
                    });
                }
            }
            Some("error") => {
                let message = value
                    .pointer("/error/data/message")
                    .or_else(|| value.pointer("/error/message"))
                    .or_else(|| value.pointer("/error/name"))
                    .and_then(Value::as_str)
                    .unwrap_or("Der Agent meldet einen Fehler.")
                    .to_string();
                self.error = Some(shorten(&message, 600));
                events.push(SessionEvent::Notice {
                    message: shorten(&message, 300),
                });
            }
            _ => {}
        }
        events
    }

    // ---------- Gemini CLI ----------

    fn gemini_line(&mut self, value: &Value) -> Vec<SessionEvent> {
        match value.get("type").and_then(Value::as_str) {
            Some("init") => {
                let id = str_field(value, "session_id").unwrap_or_default();
                self.start_once(&id, str_field(value, "model"))
                    .into_iter()
                    .collect()
            }
            Some("message") if value.get("role").and_then(Value::as_str) == Some("assistant") => {
                let content = str_field(value, "content").unwrap_or_default();
                if value.get("delta").and_then(Value::as_bool) == Some(true) {
                    self.pending.push_str(&content);
                    Vec::new()
                } else {
                    let mut events = self.flush_pending();
                    events.extend(text_event(Some(content)));
                    events
                }
            }
            Some("tool_use") => {
                let mut events = self.flush_pending();
                events.push(SessionEvent::Tool {
                    name: str_field(value, "tool_name").unwrap_or_else(|| "Werkzeug".into()),
                    detail: value.get("parameters").map(tool_detail).unwrap_or_default(),
                });
                events
            }
            Some("tool_result") => {
                if value.get("status").and_then(Value::as_str) == Some("error") {
                    vec![SessionEvent::ToolFailed]
                } else {
                    Vec::new()
                }
            }
            Some("error") => {
                let message = str_field(value, "message").unwrap_or_default();
                if value.get("severity").and_then(Value::as_str) == Some("error") {
                    self.error = Some(shorten(&message, 600));
                }
                vec![SessionEvent::Notice {
                    message: shorten(&message, 300),
                }]
            }
            Some("result") => {
                let mut events = self.flush_pending();
                if let Some(SessionEvent::Text { text }) = events.last() {
                    self.last_text = Some(text.clone());
                }
                let success = value.get("status").and_then(Value::as_str) == Some("success");
                let summary = if success {
                    self.last_text.clone().unwrap_or_default()
                } else {
                    value
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| self.error.clone())
                        .unwrap_or_else(|| "Der Agent ist gescheitert.".into())
                };
                self.count(value.get("stats").map(|stats| Tokens {
                    input: u64_at(stats, "/input_tokens"),
                    output: u64_at(stats, "/output_tokens"),
                }));
                events.push(SessionEvent::Finished {
                    success,
                    summary,
                    session_id: self.session_id.clone(),
                    cost_usd: None,
                    tokens: self.tokens,
                });
                events
            }
            _ => Vec::new(),
        }
    }

    // ---------- Antigravity CLI ----------

    fn antigravity_line(&mut self, value: &Value) -> Vec<SessionEvent> {
        match value["event"].as_str() {
            Some("init") => {
                let id = str_field(value, "conversation_id").unwrap_or_default();
                self.start_once(&id, None).into_iter().collect()
            }
            Some("step_update") => self.antigravity_step(&value["step_update"]),
            Some("result") => self.antigravity_result(&value["result"]),
            _ => Vec::new(),
        }
    }

    fn antigravity_step(&mut self, step: &Value) -> Vec<SessionEvent> {
        // Die Summe am Ende zählt frühere Aufträge der Unterhaltung mit.
        // Zwischengespeicherte Eingaben stehen gesondert, Gedanken nicht.
        self.count(step.get("usage").map(|usage| Tokens {
            input: u64_at(usage, "/input_tokens") + u64_at(usage, "/cache_read_tokens"),
            output: u64_at(usage, "/output_tokens"),
        }));
        let state = step["state"].as_str().unwrap_or_default();
        match step["step_type"].as_str() {
            Some("agent_response") => {
                self.pending
                    .push_str(step["text_delta"].as_str().unwrap_or_default());
                match state {
                    "ACTIVE" => Vec::new(),
                    _ => self.flush_pending(),
                }
            }
            Some("tool") => {
                let mut events = self.flush_pending();
                match state {
                    "ACTIVE" => events.push(SessionEvent::Tool {
                        name: str_field(step, "tool_name").unwrap_or_else(|| "Werkzeug".into()),
                        detail: tool_detail(&step["tool_info"]["parameters"]),
                    }),
                    "ERROR" => events.push(SessionEvent::ToolFailed),
                    _ => {}
                }
                events
            }
            _ => Vec::new(),
        }
    }

    fn antigravity_result(&mut self, result: &Value) -> Vec<SessionEvent> {
        let mut events = self.flush_pending();
        if let Some(SessionEvent::Text { text }) = events.last() {
            self.last_text = Some(text.clone());
        }
        let done = result["status"] == "SUCCESS";
        let silent = result["response"]
            .as_str()
            .is_none_or(|text| text.trim().is_empty());
        let denied = result["denied_actions"]
            .as_array()
            .is_some_and(|list| !list.is_empty());
        // Nach einem Schritt, für den er fragen müsste, hört der Agent auf und
        // nennt das trotzdem Erfolg.
        let stuck = done && silent && denied;
        if stuck && self.nudges < super::answer::MAX_NUDGES {
            self.nudges += 1;
            self.replies
                .push(antigravity::user_message(super::answer::DENIED));
            return events;
        }
        let summary = if stuck {
            "Der Agent hat aufgehört, weil ihm ein Schritt nicht erlaubt war.".into()
        } else if done {
            self.last_text.clone().unwrap_or_default()
        } else {
            match str_field(result, "error").filter(|error| !error.trim().is_empty()) {
                Some(error) if antigravity::is_login_error(&error) => antigravity::not_logged_in(),
                Some(error) => shorten(&error, 600),
                None => "Der Agent ist gescheitert.".into(),
            }
        };
        events.push(SessionEvent::Finished {
            success: done && !stuck,
            summary,
            session_id: self.session_id.clone(),
            cost_usd: None,
            tokens: self.tokens,
        });
        events
    }
}

/// Nennt statt der Meldung von Gemini CLI den Ausweg für Privatkonten.
fn show_way_out(events: &mut [SessionEvent]) {
    for event in events {
        if let SessionEvent::Finished {
            success: false,
            summary,
            ..
        } = event
            && let Some(way_out) = retired::way_out(summary)
        {
            *summary = way_out;
        }
    }
}

fn claude_line(value: &Value) -> Vec<SessionEvent> {
    match value.get("type").and_then(Value::as_str) {
        Some("system") => system_event(value).into_iter().collect(),
        Some("assistant") => content_blocks(value).filter_map(assistant_block).collect(),
        Some("user") => content_blocks(value)
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
            .filter(|b| b.get("is_error").and_then(Value::as_bool) == Some(true))
            .map(|_| SessionEvent::ToolFailed)
            .collect(),
        Some("result") => vec![result_event(value)],
        _ => Vec::new(),
    }
}

fn text_event(text: Option<String>) -> Vec<SessionEvent> {
    match text.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() => vec![SessionEvent::Text {
            text: text.to_string(),
        }],
        _ => Vec::new(),
    }
}

/// Codex meldet Befehle und Werkzeuge schon beim Start.
fn codex_item_started(item: &Value) -> Option<SessionEvent> {
    match item.get("type").and_then(Value::as_str) {
        Some("command_execution") => {
            let command = str_field(item, "command").unwrap_or_default();
            Some(SessionEvent::Tool {
                name: "bash".into(),
                detail: shorten(strip_shell_wrapper(&command), MAX_DETAIL),
            })
        }
        Some("mcp_tool_call") => Some(SessionEvent::Tool {
            name: str_field(item, "tool").unwrap_or_else(|| "Werkzeug".into()),
            detail: str_field(item, "server").unwrap_or_default(),
        }),
        Some("web_search") => Some(SessionEvent::Tool {
            name: "web_search".into(),
            detail: str_field(item, "query")
                .map(|q| shorten(&q, MAX_DETAIL))
                .unwrap_or_default(),
        }),
        _ => None,
    }
}

/// `/bin/bash -lc ls` → `ls`
fn strip_shell_wrapper(command: &str) -> &str {
    for prefix in [
        "/bin/bash -lc ",
        "bash -lc ",
        "/bin/zsh -lc ",
        "/bin/sh -c ",
    ] {
        if let Some(rest) = command.strip_prefix(prefix) {
            let rest = rest.trim();
            return rest
                .strip_prefix('\'')
                .and_then(|r| r.strip_suffix('\''))
                .unwrap_or(rest);
        }
    }
    command
}

/// Kimi schreibt `content` als Text oder als Liste von Teilen.
fn kimi_content(value: &Value) -> Option<String> {
    match value.get("content")? {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => Some(
            parts
                .iter()
                .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    }
}

fn str_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn system_event(value: &Value) -> Option<SessionEvent> {
    match value.get("subtype").and_then(Value::as_str) {
        Some("init" | "session_start") => Some(SessionEvent::Started {
            session_id: str_field(value, "session_id").unwrap_or_default(),
            model: str_field(value, "model"),
        }),
        Some("api_retry") => {
            let attempt = value.get("attempt").and_then(Value::as_u64).unwrap_or(0);
            let max = value
                .get("max_retries")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let error = str_field(value, "error").unwrap_or_else(|| "unbekannt".into());
            Some(SessionEvent::Notice {
                message: format!("Verbindung wird erneut versucht ({attempt}/{max}): {error}"),
            })
        }
        Some("permission_denied") => Some(SessionEvent::Notice {
            message: "Ein Schritt wurde nicht erlaubt und übersprungen.".into(),
        }),
        _ => None,
    }
}

fn content_blocks(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn assistant_block(block: &Value) -> Option<SessionEvent> {
    match block.get("type").and_then(Value::as_str) {
        Some("text") => {
            let text = block.get("text").and_then(Value::as_str)?.trim();
            (!text.is_empty()).then(|| SessionEvent::Text {
                text: text.to_string(),
            })
        }
        // Fragen erscheinen als eigene Karte (ADR-0026), nicht als Arbeitsschritt.
        Some("tool_use") if str_field(block, "name").as_deref() == Some(QUESTION_TOOL) => None,
        Some("tool_use") => Some(SessionEvent::Tool {
            name: str_field(block, "name").unwrap_or_else(|| "Werkzeug".into()),
            detail: block.get("input").map(tool_detail).unwrap_or_default(),
        }),
        _ => None,
    }
}

/// Was bei einer Freigabe gezeigt wird: beim Plan der Plan, sonst Befehl
/// oder Pfad in längerer Form als im Verlauf.
fn approval_detail(tool: &str, input: &Value) -> String {
    if tool == "ExitPlanMode"
        && let Some(plan) = input.get("plan").and_then(Value::as_str)
    {
        let plan = plan.trim();
        return if plan.chars().count() > MAX_PLAN {
            let mut cut: String = plan.chars().take(MAX_PLAN).collect();
            cut.push('…');
            cut
        } else {
            plan.to_string()
        };
    }
    detail_from(input, MAX_APPROVAL_DETAIL)
}

/// Das aussagekräftigste Feld der Werkzeug-Eingabe, z. B. Pfad oder Befehl.
pub(crate) fn tool_detail(input: &Value) -> String {
    detail_from(input, MAX_DETAIL)
}

pub(super) fn detail_from(input: &Value, max: usize) -> String {
    const KEYS: [&str; 14] = [
        "command",
        "CommandLine",
        "Path",
        "Prompt",
        "file_path",
        "filePath",
        "absolute_path",
        "path",
        "dir_path",
        "pattern",
        "url",
        "query",
        "description",
        "title",
    ];
    KEYS.iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .map(|s| shorten(s, max))
        .unwrap_or_default()
}

/// Claude Code meldet so Schritte, die im Auto-Modus niemand prüfen konnte.
fn unchecked_steps(value: &Value) -> bool {
    value
        .get("errors")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|error| error.contains("[auto_mode_unchecked]"))
}

/// Grund eines Fehlers ohne Antwort: Qwen Code nennt ihn unter `error`,
/// Claude Code unter `errors`.
fn failure_reason(value: &Value) -> Option<String> {
    value
        .pointer("/error/message")
        .or_else(|| value.pointer("/errors/0"))
        .and_then(Value::as_str)
        .map(|text| shorten(text, 600))
}

fn result_event(value: &Value) -> SessionEvent {
    let is_error = value
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let subtype_ok = value.get("subtype").and_then(Value::as_str) == Some("success");
    SessionEvent::Finished {
        success: subtype_ok && !is_error,
        summary: match unchecked_steps(value) {
            true => format!(
                "{}\n\nClaude Code konnte einige Befehle nicht prüfen und hat sie weggelassen. \
                 Der Zugang zu deinem Modell reicht diese Prüfung nicht weiter. Nutze „Vorsichtig“ \
                 oder die Anmeldung bei Anthropic.",
                str_field(value, "result").unwrap_or_default()
            )
            .trim()
            .to_string(),
            false => str_field(value, "result")
                .filter(|text| !text.trim().is_empty())
                .or_else(|| failure_reason(value))
                .unwrap_or_default(),
        },
        session_id: str_field(value, "session_id"),
        cost_usd: value.get("total_cost_usd").and_then(Value::as_f64),
        tokens: value.get("usage").map(|u| Tokens {
            input: u64_at(u, "/input_tokens")
                + u64_at(u, "/cache_creation_input_tokens")
                + u64_at(u, "/cache_read_input_tokens"),
            output: u64_at(u, "/output_tokens"),
        }),
    }
}

impl SessionEvent {
    /// Ersetzt gemeldete Kosten durch die dieses Laufs, siehe [`own_cost`].
    pub fn with_own_cost(mut self, sums: bool, earlier: Option<f64>) -> Self {
        if let SessionEvent::Finished { cost_usd, .. } = &mut self {
            *cost_usd = own_cost(sums, earlier, *cost_usd);
        }
        self
    }
}

/// Was ein Lauf selbst gekostet hat. Mit `sums` meldet der Agent die Summe der
/// ganzen Unterhaltung ([`HarnessKind::sums_cost`]), `earlier` ist deren Stand
/// davor. Meldet er weniger als bisher, zählte er nur diesen Lauf (ältere
/// Versionen).
pub fn own_cost(sums: bool, earlier: Option<f64>, reported: Option<f64>) -> Option<f64> {
    let reported = reported.filter(|c| c.is_finite() && *c >= 0.0)?;
    match earlier.filter(|e| e.is_finite() && *e >= 0.0) {
        Some(earlier) if sums && reported >= earlier => Some(reported - earlier),
        _ => Some(reported),
    }
}

fn u64_at(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

pub(crate) fn shorten(text: &str, max: usize) -> String {
    let single: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max {
        single
    } else {
        let mut cut: String = single.chars().take(max).collect();
        cut.push('…');
        cut
    }
}
