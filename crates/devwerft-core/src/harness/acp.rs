//! Agent Client Protocol, Fassung 1 (ADR-0082): JSON-RPC-Nachrichten über
//! stdin und stdout, eine je Zeile. Kimi Code und OpenCode fragen darüber nach.
//!
//! [`Acp`] startet keine Programme und schreibt selbst nichts: Es bekommt
//! Zeilen des Agenten und liefert Ereignisse sowie Zeilen, die an ihn gehen.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::answer::{Answer, AnswerError, Decision, decide};
use super::command::HarnessKind;
use super::stream::{
    MAX_APPROVAL_DETAIL, OpenRequest, QUESTION_TOOL, Question, QuestionOption, SessionEvent,
    Tokens, detail_from, shorten, tool_detail,
};

const PROTOCOL: u64 = 1;
/// Fehlernummer für „nicht angemeldet“.
const AUTH_REQUIRED: i64 = -32000;
/// So oft geht es nach einer Ablehnung ohne den Menschen weiter, falls der
/// Agent dafür seinen Durchgang abbricht. Danach versucht er nur noch dasselbe.
const MAX_NUDGES: usize = 5;
/// Zusatz, unter dem OpenCode eine eigene Antwort erwartet.
const CUSTOM: &str = "_custom";
/// So beginnt bei Kimi Code eine Kurzfassung, die nicht alles nennt.
const KIMI_SHORT: &str = "Requesting approval to ";

/// Was in einer Sitzung zu tun ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcpOrder {
    pub harness: HarnessKind,
    pub workdir: PathBuf,
    /// Frühere Sitzung, die weitergeht.
    pub resume: Option<String>,
    /// Ordner außerhalb des Projekts, den der Agent lesen darf.
    pub reads: Option<PathBuf>,
    /// Modus des Agenten für diesen Lauf. Scheitert das Umstellen, beginnt die
    /// Arbeit nicht.
    pub mode: Option<&'static str>,
    pub prompt: Vec<Value>,
    /// Fragen des Agenten an den Menschen weitergeben.
    pub ask: bool,
    /// Freigaben an den Menschen weitergeben, sonst gelten sie als abgelehnt.
    pub approve: bool,
}

/// Worauf die Antwort des Agenten noch aussteht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Hello,
    Session,
    Mode,
    Turn,
}

/// Ein Arbeitsschritt des Agenten.
#[derive(Debug, Default)]
struct Call {
    name: String,
    input: Value,
    told: bool,
}

#[derive(Debug)]
pub(super) struct Acp {
    order: AcpOrder,
    waiting: Option<(u64, Stage)>,
    last_id: u64,
    session: Option<String>,
    /// Der Agent liest Zusätze während der Arbeit. OpenCode 2 kann das auch,
    /// bricht nach einer Ablehnung aber ab, und der Zusatz ginge verloren.
    steerable: bool,
    extra_folders: bool,
    /// Gesagtes, dessen Empfang der Agent noch nicht bestätigt hat.
    steering: BTreeMap<u64, String>,
    /// Was der Agent nach diesem Durchgang noch erfahren muss.
    notes: Vec<String>,
    denied: bool,
    nudges: usize,
    message: Option<String>,
    text: String,
    last_text: String,
    calls: HashMap<String, Call>,
    open: Vec<String>,
    tokens: Option<Tokens>,
    cost_usd: Option<f64>,
    replies: Vec<String>,
    requests: Vec<OpenRequest>,
}

impl Acp {
    pub fn new(order: AcpOrder) -> Self {
        let mut acp = Self {
            order,
            waiting: None,
            last_id: 0,
            session: None,
            steerable: false,
            extra_folders: false,
            steering: BTreeMap::new(),
            notes: Vec::new(),
            denied: false,
            nudges: 0,
            message: None,
            text: String::new(),
            last_text: String::new(),
            calls: HashMap::new(),
            open: Vec::new(),
            tokens: None,
            cost_usd: None,
            replies: Vec::new(),
            requests: Vec::new(),
        };
        let mut capabilities = json!({
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false,
            "session": { "notices": {} },
        });
        if acp.order.ask {
            capabilities["elicitation"] = json!({ "form": {} });
        }
        acp.ask(
            Stage::Hello,
            "initialize",
            json!({
                "protocolVersion": PROTOCOL,
                "clientCapabilities": capabilities,
                "clientInfo": { "name": "devwerft", "version": env!("CARGO_PKG_VERSION") },
            }),
        );
        acp
    }

    /// Zeilen, die an den Agenten gehen.
    pub fn take_replies(&mut self) -> Vec<String> {
        std::mem::take(&mut self.replies)
    }

    pub fn take_requests(&mut self) -> Vec<OpenRequest> {
        std::mem::take(&mut self.requests)
    }

    pub fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    pub fn tokens(&self) -> Option<Tokens> {
        self.tokens
    }

    pub fn cost_usd(&self) -> Option<f64> {
        self.cost_usd
    }

    pub fn line(&mut self, value: &Value) -> Vec<SessionEvent> {
        let id = value.get("id").filter(|id| !id.is_null());
        match (value.get("method").and_then(Value::as_str), id) {
            (Some(method), Some(id)) => self.request(method, id, &value["params"]),
            (Some("session/update"), None) if self.in_turn() => {
                self.update(&value["params"]["update"])
            }
            (Some("$/cancel_request"), None) => {
                let key = request_key(&value["params"]["requestId"]);
                self.open.retain(|open| *open != key);
                vec![withdrawn(key)]
            }
            (None, Some(id)) => self.response(id.as_u64(), value),
            _ => Vec::new(),
        }
    }

    /// Text, der noch nicht als Ganzes gemeldet ist.
    pub fn flush(&mut self) -> Vec<SessionEvent> {
        self.message = None;
        let text = std::mem::take(&mut self.text).trim().to_string();
        if text.is_empty() {
            return Vec::new();
        }
        self.last_text.clone_from(&text);
        vec![SessionEvent::Text { text }]
    }

    fn in_turn(&self) -> bool {
        matches!(self.waiting, Some((_, Stage::Turn)))
    }

    // ---------- Nachrichten an den Agenten ----------

    fn send(&mut self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        self.replies.push(message.to_string());
    }

    fn call(&mut self, method: &str, params: Value) -> u64 {
        self.last_id += 1;
        let id = self.last_id;
        self.send(json!({ "id": id, "method": method, "params": params }));
        id
    }

    fn ask(&mut self, stage: Stage, method: &str, params: Value) {
        let id = self.call(method, params);
        self.waiting = Some((id, stage));
    }

    fn reply(&mut self, id: &Value, result: Value) {
        self.send(json!({ "id": id, "result": result }));
    }

    fn prompt(&mut self, blocks: Vec<Value>) {
        let session = self.session.clone();
        self.ask(
            Stage::Turn,
            "session/prompt",
            json!({ "sessionId": session, "prompt": blocks }),
        );
    }

    // ---------- Antworten des Agenten ----------

    fn response(&mut self, id: Option<u64>, value: &Value) -> Vec<SessionEvent> {
        let Some(id) = id else {
            return Vec::new();
        };
        if let Some(text) = self.steering.remove(&id) {
            if value.pointer("/result/outcome").and_then(Value::as_str) != Some("injected") {
                self.notes.push(text);
            }
            return Vec::new();
        }
        let Some((_, stage)) = self.waiting.take_if(|(expected, _)| *expected == id) else {
            return Vec::new();
        };
        if let Some(error) = value.get("error") {
            let mut events = self.flush();
            events.push(self.failed(self.reason(error)));
            return events;
        }
        let result = &value["result"];
        match stage {
            Stage::Hello => self.greeted(result),
            Stage::Session => self.opened(result),
            Stage::Mode => {
                self.prompt(self.order.prompt.clone());
                Vec::new()
            }
            Stage::Turn => self.turned(result),
        }
    }

    fn greeted(&mut self, result: &Value) -> Vec<SessionEvent> {
        if result["protocolVersion"].as_u64() != Some(PROTOCOL) {
            return vec![self.failed(format!(
                "{} spricht eine andere Fassung des Protokolls für Rückfragen. Aktualisiere \
                 DEVwerft und den Agenten.",
                self.order.harness.label()
            ))];
        }
        self.steerable = self.order.harness == HarnessKind::Kimi
            && result.pointer("/_meta/steering/supported") == Some(&json!(true));
        self.extra_folders = result
            .pointer("/agentCapabilities/sessionCapabilities/additionalDirectories")
            .is_some_and(|c| !c.is_null());
        let mut params = json!({
            "cwd": self.order.workdir.display().to_string(),
            "mcpServers": [],
        });
        if let Some(dir) = self.order.reads.as_ref().filter(|_| self.extra_folders) {
            params["additionalDirectories"] = json!([dir.display().to_string()]);
        }
        let method = match &self.order.resume {
            Some(id) => {
                params["sessionId"] = json!(id);
                "session/resume"
            }
            None => "session/new",
        };
        self.ask(Stage::Session, method, params);
        Vec::new()
    }

    fn opened(&mut self, result: &Value) -> Vec<SessionEvent> {
        let id = result["sessionId"].as_str().map(str::to_string);
        let Some(id) = id
            .or_else(|| self.order.resume.clone())
            .filter(|id| !id.is_empty())
        else {
            return vec![self.failed("Der Agent hat keine Sitzung geöffnet.".into())];
        };
        self.session = Some(id.clone());
        match self.order.mode {
            Some(mode) => self.ask(
                Stage::Mode,
                "session/set_mode",
                json!({ "sessionId": id, "modeId": mode }),
            ),
            None => self.prompt(self.order.prompt.clone()),
        }
        vec![SessionEvent::Started {
            session_id: id,
            model: None,
        }]
    }

    fn turned(&mut self, result: &Value) -> Vec<SessionEvent> {
        let mut events = self.flush();
        // Was mit dem Durchgang offen blieb, wartet auf niemanden mehr.
        events.extend(std::mem::take(&mut self.open).into_iter().map(withdrawn));
        self.count(&result["usage"]);
        self.notes
            .extend(std::mem::take(&mut self.steering).into_values());
        let reason = result["stopReason"].as_str().unwrap_or_default();
        let denied = std::mem::take(&mut self.denied);
        if reason == "cancelled" && denied && self.notes.is_empty() && self.nudges < MAX_NUDGES {
            // OpenCode 2 bricht nach einer Ablehnung ab, statt anders weiterzumachen.
            self.nudges += 1;
            self.notes.push(super::answer::DENIED.into());
        }
        if !self.notes.is_empty() {
            let text = std::mem::take(&mut self.notes).join("\n\n");
            self.prompt(vec![text_block(&text)]);
            return events;
        }
        events.push(match reason {
            "end_turn" => SessionEvent::Finished {
                success: true,
                summary: self.last_text.clone(),
                session_id: self.session.clone(),
                cost_usd: self.cost_usd,
                tokens: self.tokens,
            },
            "max_tokens" => self.failed("Die Antwort des Modells wurde zu lang.".into()),
            "max_turn_requests" => {
                self.failed("Der Agent hat die Höchstzahl an Schritten erreicht.".into())
            }
            "refusal" => self.failed("Das Modell hat den Auftrag abgelehnt.".into()),
            _ => self.failed("Der Agent hat die Arbeit abgebrochen.".into()),
        });
        events
    }

    fn failed(&self, summary: String) -> SessionEvent {
        SessionEvent::Finished {
            success: false,
            summary,
            session_id: self.session.clone(),
            cost_usd: self.cost_usd,
            tokens: self.tokens,
        }
    }

    fn reason(&self, error: &Value) -> String {
        if error["code"].as_i64() == Some(AUTH_REQUIRED) {
            let login = match self.order.harness {
                HarnessKind::Kimi => "kimi login",
                _ => "opencode auth login",
            };
            return format!(
                "{} ist nicht angemeldet. Führe im Terminal einmal „{login}“ aus oder wähle ein \
                 eigenes Modell.",
                self.order.harness.label()
            );
        }
        let message = error["message"].as_str().unwrap_or_default().trim();
        let detail = ["/data/message", "/data/details", "/data/error"]
            .iter()
            .find_map(|at| error.pointer(at).and_then(Value::as_str))
            .map(str::trim)
            .filter(|detail| !detail.is_empty() && !message.contains(detail));
        let text = match detail {
            Some(detail) if message.is_empty() => detail.to_string(),
            Some(detail) => format!("{message}: {detail}"),
            None if message.is_empty() => "Der Agent meldet einen Fehler.".into(),
            None => message.to_string(),
        };
        shorten(&text, 600)
    }

    fn count(&mut self, usage: &Value) {
        if !usage.is_object() {
            return;
        }
        let sum = |keys: &[&str]| keys.iter().filter_map(|k| usage[*k].as_u64()).sum::<u64>();
        let total = self.tokens.get_or_insert_default();
        total.input += sum(&["inputTokens", "cachedReadTokens", "cachedWriteTokens"]);
        total.output += sum(&["outputTokens", "thoughtTokens"]);
    }

    // ---------- Meldungen während der Arbeit ----------

    fn update(&mut self, update: &Value) -> Vec<SessionEvent> {
        let child = update.pointer("/_meta/opencode~1child-session").is_some();
        match update["sessionUpdate"].as_str() {
            // Was ein Helfer schreibt, geht an den Agenten, nicht an den Menschen.
            Some("agent_message_chunk") if !child => {
                let message = update["messageId"].as_str().map(str::to_string);
                let events = if message != self.message {
                    self.flush()
                } else {
                    Vec::new()
                };
                self.message = message;
                self.text
                    .push_str(update["content"]["text"].as_str().unwrap_or_default());
                events
            }
            Some("tool_call" | "tool_call_update") => self.step(update, child),
            Some("notice") => {
                let parts = ["title", "description"].map(|k| update[k].as_str().unwrap_or(""));
                notice(parts.join(" ").trim())
            }
            Some("session_info_update") => {
                let retry = &update["_meta"]["opencode/retry"];
                // Es folgen viele Versuche; einmal melden reicht.
                match retry["attempt"].as_u64() {
                    Some(1) => notice(retry["error"]["message"].as_str().unwrap_or_default()),
                    _ => Vec::new(),
                }
            }
            Some("usage_update") => {
                let cost = &update["cost"];
                if cost["currency"] == "USD"
                    && let Some(amount) = cost["amount"].as_f64()
                {
                    self.cost_usd = (amount > 0.0).then_some(amount);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn step(&mut self, update: &Value, child: bool) -> Vec<SessionEvent> {
        let Some(id) = update["toolCallId"].as_str() else {
            return Vec::new();
        };
        let mut events = self.flush();
        if update["sessionUpdate"] == "tool_call" && update["status"] == "pending" {
            // Nennt das Modell eine Nummer doppelt, gilt nichts vom ersten Mal.
            self.calls.remove(id);
        }
        let call = self.calls.entry(id.to_string()).or_default();
        if call.name.is_empty() {
            let title = update["title"].as_str().unwrap_or_default();
            // Davor steht der Titel der Untersitzung.
            let title = match title.rsplit_once(": ") {
                Some((_, own)) if child => own,
                _ => title,
            };
            call.name = update["name"].as_str().unwrap_or(title).to_string();
        }
        if update["rawInput"]
            .as_object()
            .is_some_and(|i| !i.is_empty())
        {
            call.input = update["rawInput"].clone();
        } else if update["status"] == "pending"
            && let Some(input) = content_text(update).and_then(|t| serde_json::from_str(t).ok())
        {
            // Kimi Code zeigt die Eingabe vor der Freigabe nur als Text.
            call.input = input;
        }
        let status = update["status"].as_str().unwrap_or_default();
        if !matches!(status, "in_progress" | "completed" | "failed") || is_question(&call.name) {
            return events;
        }
        if !std::mem::replace(&mut call.told, true) {
            events.push(SessionEvent::Tool {
                name: match call.name.as_str() {
                    "" => "Werkzeug".into(),
                    name => name.to_string(),
                },
                detail: tool_detail(&call.input),
            });
        }
        if status == "failed" {
            events.push(SessionEvent::ToolFailed);
        }
        events
    }

    // ---------- Anfragen des Agenten ----------

    fn request(&mut self, method: &str, id: &Value, params: &Value) -> Vec<SessionEvent> {
        match method {
            "session/request_permission" => self.permission(id, params),
            "elicitation/create" => self.question(id, params),
            _ => {
                self.send(json!({
                    "id": id,
                    "error": { "code": -32601, "message": "Method not found" },
                }));
                Vec::new()
            }
        }
    }

    fn permission(&mut self, id: &Value, params: &Value) -> Vec<SessionEvent> {
        let option = |wanted: &str| {
            params["options"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|o| o["kind"] == wanted)
                .map(|o| o["optionId"].clone())
        };
        // Nie eine Freigabe auf Dauer: Danach fragte der Agent nicht mehr.
        let allow = option("allow_once").filter(|_| self.order.approve && self.in_turn());
        let reject = match option("reject_once") {
            Some(id) => json!({ "outcome": "selected", "optionId": id }),
            None => json!({ "outcome": "cancelled" }),
        };
        let Some(allow) = allow else {
            self.denied = true;
            self.reply(id, json!({ "outcome": reject }));
            return Vec::new();
        };
        let mut events = self.flush();
        let asked = &params["toolCall"];
        let known = asked["toolCallId"]
            .as_str()
            .and_then(|id| self.calls.get(id));
        let name = known
            .map(|call| call.name.as_str())
            .filter(|name| !name.is_empty())
            .or_else(|| asked["name"].as_str())
            .or_else(|| asked["title"].as_str())
            .unwrap_or("Werkzeug");
        let tool = common_name(name, asked["kind"].as_str());
        let key = request_key(id);
        events.push(SessionEvent::Approval {
            request_id: key.clone(),
            detail: approval_detail(&tool, asked, known.map(|call| &call.input)),
            reason: outside(&asked["rawInput"]),
            tool: tool.clone(),
        });
        self.open.push(key.clone());
        self.requests.push(OpenRequest {
            request_id: key,
            tool,
            input: json!({
                "id": id,
                "allow": { "outcome": "selected", "optionId": allow },
                "reject": reject,
            }),
        });
        events
    }

    fn question(&mut self, id: &Value, params: &Value) -> Vec<SessionEvent> {
        let raw = params["toolCallId"]
            .as_str()
            .and_then(|id| self.calls.get(id))
            .map(|call| &call.input["questions"]);
        let (questions, fields) = form(params, raw);
        if !self.order.ask || !self.in_turn() || params["mode"] != "form" || questions.is_empty() {
            self.denied = true;
            self.reply(id, json!({ "action": "decline" }));
            return Vec::new();
        }
        let mut events = self.flush();
        let key = request_key(id);
        self.open.push(key.clone());
        self.requests.push(OpenRequest {
            request_id: key.clone(),
            tool: QUESTION_TOOL.into(),
            input: json!({ "id": id, "questions": questions, "fields": fields }),
        });
        events.push(SessionEvent::Question {
            request_id: key,
            questions,
        });
        events
    }

    /// Gibt die Antwort des Menschen weiter und fasst sie zusammen.
    pub fn answer(&mut self, open: &OpenRequest, answer: &Answer) -> Result<String, AnswerError> {
        let (decision, summary) = decide(open, answer)?;
        let id = &open.input["id"];
        let result = match decision {
            Decision::Allow => json!({ "outcome": open.input["allow"] }),
            Decision::Deny { text, noted } => {
                if open.is_question() {
                    self.skip_question(open, text, noted)
                } else {
                    self.denied = true;
                    if noted {
                        // Für eine Begründung hat die Antwort keinen Platz.
                        self.tell(text);
                    }
                    json!({ "outcome": open.input["reject"] })
                }
            }
            Decision::Choose(chosen) => {
                let (content, own) = filled(&open.input["fields"], &chosen);
                if !own.is_empty() {
                    self.tell(own.join("\n"));
                }
                if content.is_empty() {
                    json!({ "action": "decline" })
                } else {
                    json!({ "action": "accept", "content": content })
                }
            }
        };
        self.reply(id, result);
        self.open.retain(|key| *key != open.request_id);
        Ok(summary)
    }

    /// OpenCode bricht nach einer abgewiesenen Frage den ganzen Durchgang ab.
    /// Wo eine eigene Antwort möglich ist, steht deshalb dort, was gilt.
    fn skip_question(&mut self, open: &OpenRequest, text: String, noted: bool) -> Value {
        let customs: Map<String, Value> = open.input["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| field["custom"].as_str())
            .map(|custom| (custom.to_string(), json!(text)))
            .collect();
        if customs.is_empty() {
            self.denied = true;
            if noted {
                self.tell(text);
            }
            json!({ "action": "decline" })
        } else {
            json!({ "action": "accept", "content": customs })
        }
    }

    /// Sagt dem Agenten etwas dazu: gleich, wenn er das kann, sonst nach
    /// diesem Durchgang.
    fn tell(&mut self, text: String) {
        if self.steerable {
            let session = self.session.clone();
            let id = self.call(
                "_session/steering",
                json!({ "sessionId": session, "prompt": [text_block(&text)] }),
            );
            self.steering.insert(id, text);
        } else {
            self.notes.push(text);
        }
    }
}

pub(super) fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

/// Nennt dem Agenten eine Datei, die er zum Auftrag lesen soll.
pub(super) fn file_block(path: &std::path::Path) -> Value {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    json!({ "type": "resource_link", "name": name, "uri": file_uri(&path.display().to_string()) })
}

fn file_uri(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut uri = String::from(if path.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/:-._~".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

fn request_key(id: &Value) -> String {
    match id.as_str() {
        Some(id) => format!("acp-{id}"),
        None => format!("acp-{id}"),
    }
}

fn withdrawn(request_id: String) -> SessionEvent {
    SessionEvent::Answered {
        request_id,
        summary: "Vom Agenten zurückgezogen".into(),
    }
}

fn notice(message: &str) -> Vec<SessionEvent> {
    if message.is_empty() {
        return Vec::new();
    }
    vec![SessionEvent::Notice {
        message: shorten(message, 300),
    }]
}

fn is_question(name: &str) -> bool {
    name == QUESTION_TOOL || name == "question"
}

fn content_text(from: &Value) -> Option<&str> {
    from.pointer("/content/0/content/text")
        .and_then(Value::as_str)
}

/// Die Namen, unter denen die Oberfläche Freigaben kennt.
fn common_name(name: &str, kind: Option<&str>) -> String {
    match (name.to_ascii_lowercase().as_str(), kind) {
        ("bash" | "shell", _) | (_, Some("execute")) => "Bash",
        ("write", _) => "Write",
        ("edit" | "patch" | "apply_patch", _) | (_, Some("edit")) => "Edit",
        ("webfetch" | "fetchurl", _) => "WebFetch",
        ("websearch", _) => "WebSearch",
        ("exitplanmode", _) => "ExitPlanMode",
        _ => name,
    }
    .to_string()
}

/// Worum es bei der Freigabe geht. Was der Agent in der Anfrage selbst nennt,
/// gilt vor dem, was er vorher gemeldet hat.
fn approval_detail(tool: &str, asked: &Value, known: Option<&Value>) -> String {
    let raw = &asked["rawInput"];
    let known = known.unwrap_or(&Value::Null);
    let place = asked
        .pointer("/locations/0/path")
        .and_then(Value::as_str)
        .map(|path| shorten(path, MAX_APPROVAL_DETAIL));
    let from = |input: &Value| Some(detail_from(input, MAX_APPROVAL_DETAIL));
    let whole = |input: &Value| {
        let filled = input.as_object().is_some_and(|i| !i.is_empty());
        filled.then(|| shorten(&input.to_string(), MAX_APPROVAL_DETAIL))
    };
    let text = content_text(asked).map(|text| shorten(text, MAX_APPROVAL_DETAIL));
    // Kimi Code vor 2.11 kürzt den Befehl hier selbst.
    let said = text.clone().filter(|text| !text.starts_with(KIMI_SHORT));
    let choices = match tool {
        "Bash" => [from(raw), said, from(known), place, text],
        "Write" | "Edit" => [place, from(raw), said, from(known), text],
        _ => [whole(raw), whole(known), place, said, text],
    };
    choices
        .into_iter()
        .flatten()
        .find(|detail| !detail.is_empty())
        .unwrap_or_default()
}

/// OpenCode 1 fragt für Ordner neben dem Projekt eigens nach.
fn outside(raw: &Value) -> Option<String> {
    let folder = raw["parentDir"]
        .as_str()
        .or_else(|| raw.pointer("/directories/0").and_then(Value::as_str))?;
    Some(format!("Außerhalb des Projekts: {}", shorten(folder, 200)))
}

/// Macht aus einem Formular Fragen für die Oberfläche. `raw` sind die Fragen,
/// wie das Modell sie gestellt hat; Kimi Code lässt sie im Formular weg. Die
/// Felder daneben sagen, wie die Antworten zurück ins Formular kommen.
fn form(params: &Value, raw: Option<&Value>) -> (Vec<Question>, Vec<Value>) {
    let empty = Map::new();
    let properties = params
        .pointer("/requestedSchema/properties")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut shown: Vec<_> = properties
        .iter()
        .filter(|(key, _)| {
            !key.strip_suffix(CUSTOM)
                .is_some_and(|base| properties.contains_key(base))
        })
        .collect();
    // Die Felder heißen q0, q1 und so weiter; q10 kommt nach q9.
    shown.sort_by_key(|(key, _)| (key.len(), *key));
    let message = params["message"].as_str().unwrap_or_default();
    let raw = raw
        .and_then(Value::as_array)
        .filter(|raw| raw.len() == shown.len());
    let mut questions: Vec<Question> = Vec::new();
    let mut fields = Vec::new();
    for (at, (key, schema)) in shown.iter().enumerate() {
        let title = schema["title"].as_str().unwrap_or_default();
        let text = raw
            .and_then(|raw| raw[at]["question"].as_str())
            .or_else(|| schema["description"].as_str())
            .or_else(|| Some(message).filter(|m| shown.len() == 1 && !m.is_empty()))
            .unwrap_or(if title.is_empty() { key } else { title });
        // Antworten kommen unter ihrer Frage zurück, sie muss eindeutig sein.
        let text = match questions.iter().any(|q| q.question == text) {
            true => format!("{text} ({})", at + 1),
            false => text.to_string(),
        };
        let multiple = schema["type"] == "array";
        let from = if multiple { &schema["items"] } else { *schema };
        let options = options(from);
        let custom = format!("{key}{CUSTOM}");
        fields.push(json!({
            "key": key,
            "question": text,
            "multiple": multiple,
            "type": from["type"],
            "custom": properties.contains_key(&custom).then_some(custom),
            "options": options
                .iter()
                .map(|(option, value)| json!({ "label": option.label, "value": value }))
                .collect::<Vec<_>>(),
        }));
        questions.push(Question {
            question: text,
            header: title.to_string(),
            options: options.into_iter().map(|(option, _)| option).collect(),
            multi_select: multiple,
        });
    }
    (questions, fields)
}

fn options(schema: &Value) -> Vec<(QuestionOption, Value)> {
    let option = |label: &str, description: &str, value: Value| {
        let (label, description) = (label.to_string(), description.to_string());
        (QuestionOption { label, description }, value)
    };
    let titled = schema["oneOf"].as_array().or(schema["anyOf"].as_array());
    if let Some(titled) = titled {
        return titled
            .iter()
            .filter_map(|o| {
                let value = o["const"].as_str()?;
                let label = o["title"].as_str().unwrap_or(value);
                let description = o["description"].as_str().unwrap_or_default();
                Some(option(label, description, json!(value)))
            })
            .collect();
    }
    if let Some(plain) = schema["enum"].as_array() {
        return plain
            .iter()
            .filter_map(Value::as_str)
            .map(|value| option(value, "", json!(value)))
            .collect();
    }
    if schema["type"] == "boolean" {
        return vec![
            option("Ja", "", json!(true)),
            option("Nein", "", json!(false)),
        ];
    }
    Vec::new()
}

/// Trägt die Antworten ins Formular ein. Eigener Text, für den es dort kein
/// Feld gibt, kommt gesondert zurück und muss dem Agenten gesagt werden.
fn filled(fields: &Value, chosen: &Map<String, Value>) -> (Map<String, Value>, Vec<String>) {
    let mut content = Map::new();
    let mut own = Vec::new();
    for field in fields.as_array().into_iter().flatten() {
        let question = field["question"].as_str().unwrap_or_default();
        let key = field["key"].as_str().unwrap_or_default().to_string();
        let answer = chosen
            .get(question)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let known: Vec<(&str, &Value)> = field["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| Some((o["label"].as_str()?, &o["value"])))
            .collect();
        let rest = if field["multiple"] == true {
            let (values, rest) = split(answer, &known);
            if !values.is_empty() {
                content.insert(key, json!(values));
            }
            rest
        } else if let Some((_, value)) = known.iter().find(|(label, _)| *label == answer) {
            content.insert(key, (*value).clone());
            String::new()
        } else if known.is_empty()
            && let Some(value) = typed(field["type"].as_str(), answer)
        {
            content.insert(key, value);
            String::new()
        } else {
            answer.to_string()
        };
        if rest.is_empty() {
            continue;
        }
        match field["custom"].as_str() {
            Some(custom) => {
                content.insert(custom.to_string(), json!(rest));
            }
            None => own.push(format!("The user's own answer to \"{question}\": {rest}")),
        }
    }
    (content, own)
}

/// Eine Antwort in ein Feld ohne Auswahl.
fn typed(kind: Option<&str>, answer: &str) -> Option<Value> {
    match kind {
        Some("integer") => answer.parse::<i64>().ok().map(|n| json!(n)),
        Some("number") => answer.parse::<f64>().ok().map(|n| json!(n)),
        _ => Some(json!(answer)),
    }
}

/// Mehrere Antworten stehen durch Komma getrennt in einem Text. Auch die
/// Auswahlmöglichkeiten selbst können Kommas enthalten.
fn split<'a>(answer: &str, known: &[(&str, &'a Value)]) -> (Vec<&'a Value>, String) {
    let mut values = Vec::new();
    let mut own: Vec<&str> = Vec::new();
    let mut left = answer;
    while !left.is_empty() {
        let hit = known
            .iter()
            .filter(|(label, _)| {
                left.strip_prefix(label)
                    .is_some_and(|after| after.is_empty() || after.starts_with(", "))
            })
            .max_by_key(|(label, _)| label.len());
        let part = match hit {
            Some((label, value)) => {
                values.push(*value);
                label.len()
            }
            None => {
                let end = left.find(", ").unwrap_or(left.len());
                own.push(&left[..end]);
                end
            }
        };
        left = left[part..].strip_prefix(", ").unwrap_or("");
    }
    (values, own.join(", "))
}

#[cfg(test)]
#[path = "acp_tests.rs"]
mod tests;
