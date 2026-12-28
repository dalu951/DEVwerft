//! Agent Client Protocol, Fassung 1 (ADR-0082): JSON-RPC-Nachrichten über
//! stdin und stdout, eine je Zeile. Kimi Code, OpenCode, Qwen Code, Gemini CLI
//! und Antigravity CLI fragen darüber nach.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::answer::{Answer, AnswerError, Decision, MAX_NUDGES, decide};
use super::antigravity;
use super::command::HarnessKind;
use super::dialog::{Dialog, Reach, Wire, not_logged_in, notice, request_key, withdrawn};
use super::form::{filled, form, questions};
use super::harmless::may_edit;
use super::retired;
use super::stream::{
    MAX_APPROVAL_DETAIL, OpenRequest, QUESTION_TOOL, Question, SessionEvent, Tokens, detail_from,
    shorten, tool_detail,
};

const PROTOCOL: u64 = 1;
/// Damit schickt Qwen Code seine Fragen als Ganzes und nimmt eigene Antworten an.
const QWEN_QUESTIONS: &str = "qwen.structuredQuestions";
/// Fehlernummer für „nicht angemeldet“.
const AUTH_REQUIRED: i64 = -32000;
/// So meldet Gemini CLI als Antwort, dass sich sein Modus geändert hat.
const GEMINI_MODE: &str = "[MODE_UPDATE] ";
/// So meldet Gemini CLI als Gedanken, dass es auf das Modell wartet.
const GEMINI_RETRY: &str = "[Retry 1/";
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
    /// Änderungen an Dateien im Projekt erlaubt die App selbst. Gemini CLI
    /// bittet dafür auch dann um Erlaubnis, wenn es sonst frei schreiben darf.
    pub edits: bool,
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
    wire: Wire,
    reach: Reach,
    waiting: Option<(u64, Stage)>,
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
    /// Der abgelehnte Schritt, seit dem vom Agenten nichts mehr kam.
    refused: Option<String>,
    nudges: usize,
    message: Option<String>,
    text: String,
    last_text: String,
    calls: HashMap<String, Call>,
    open: Vec<String>,
    tokens: Option<Tokens>,
    cost_usd: Option<f64>,
    requests: Vec<OpenRequest>,
}

impl Acp {
    pub fn new(order: AcpOrder) -> Self {
        let mut acp = Self {
            order,
            wire: Wire::default(),
            reach: Reach::Silent,
            waiting: None,
            session: None,
            steerable: false,
            extra_folders: false,
            steering: BTreeMap::new(),
            notes: Vec::new(),
            denied: false,
            refused: None,
            nudges: 0,
            message: None,
            text: String::new(),
            last_text: String::new(),
            calls: HashMap::new(),
            open: Vec::new(),
            tokens: None,
            cost_usd: None,
            requests: Vec::new(),
        };
        let mut capabilities = json!({
            "fs": { "readTextFile": false, "writeTextFile": false },
            "terminal": false,
            "session": { "notices": {} },
        });
        if acp.order.ask && acp.order.harness == HarnessKind::Qwen {
            // Formulare nimmt Qwen Code nur mit vorgegebenen Antworten an.
            capabilities["_meta"] = json!({ QWEN_QUESTIONS: true });
        } else if acp.order.ask {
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

    fn in_turn(&self) -> bool {
        matches!(self.waiting, Some((_, Stage::Turn)))
    }

    // ---------- Nachrichten an den Agenten ----------

    fn ask(&mut self, stage: Stage, method: &str, params: Value) {
        let id = self.wire.call(method, params);
        self.waiting = Some((id, stage));
    }

    fn prompt(&mut self, blocks: Vec<Value>) {
        self.reach = Reach::Working;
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
            // Gemini CLI übersieht hier die Anmeldung aus der Umgebung. Ob sie
            // wirklich fehlt, zeigt erst der andere Weg (ADR-0113).
            if self.order.harness != HarnessKind::Gemini
                && self.reach != Reach::Working
                && error["code"].as_i64() == Some(AUTH_REQUIRED)
            {
                self.reach = Reach::LockedOut;
            }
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
        self.reach = Reach::Greeted;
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
                // Gemini CLI kennt nur das Laden und wiederholt dabei das
                // Gespräch. Das endet erst, wenn auch der Modus steht.
                match self.order.harness {
                    HarnessKind::Gemini => "session/load",
                    _ => "session/resume",
                }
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
        events.extend(self.model(result));
        self.notes
            .extend(std::mem::take(&mut self.steering).into_values());
        let reason = result["stopReason"].as_str().unwrap_or_default();
        let denied = std::mem::take(&mut self.denied);
        // OpenCode 2, Qwen Code und Antigravity CLI hören nach einer Ablehnung
        // auf, statt anders weiterzumachen. Die beiden letzten nennen das
        // trotzdem ein gewöhnliches Ende.
        let stuck = match self.order.harness {
            HarnessKind::Qwen | HarnessKind::Antigravity => self.refused.take().is_some(),
            _ => denied && reason == "cancelled",
        };
        if stuck && self.notes.is_empty() && self.nudges < MAX_NUDGES {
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

    /// Gemini CLI nennt das Modell erst mit dem Verbrauch.
    fn model(&self, result: &Value) -> Option<SessionEvent> {
        let used = result.pointer("/_meta/quota/model_usage")?.as_array()?;
        let most = used.iter().max_by_key(|m| {
            m.pointer("/token_count/input_tokens")
                .and_then(Value::as_u64)
        })?;
        Some(SessionEvent::Started {
            session_id: self.session.clone()?,
            model: Some(most["model"].as_str()?.to_string()),
        })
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
        if let Some(way_out) = error["message"].as_str().and_then(retired::way_out) {
            return way_out;
        }
        if error["code"].as_i64() == Some(AUTH_REQUIRED) {
            return match self.order.harness {
                HarnessKind::Kimi => not_logged_in("Kimi Code", "kimi login"),
                HarnessKind::Qwen => {
                    "Qwen Code ist nicht angemeldet. Führe im Terminal einmal „qwen“ aus und \
                     melde dich dort mit /auth an oder wähle ein eigenes Modell."
                        .into()
                }
                HarnessKind::Gemini => "Gemini CLI ist nicht angemeldet. Mit einem privaten \
                                        Google-Konto geht das nicht mehr. Nimm dafür Antigravity \
                                        CLI. Sonst führe im Terminal einmal „gemini“ aus und melde \
                                        dich dort mit einem API-Schlüssel oder Firmenkonto an."
                    .into(),
                HarnessKind::Antigravity => antigravity::not_logged_in(),
                _ => not_logged_in("OpenCode", "opencode auth login"),
            };
        }
        let message = innermost(error["message"].as_str().unwrap_or_default());
        let message = message.trim();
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
        total.input += match self.order.harness {
            // Hier steckt das Zwischengespeicherte schon in der Eingabe.
            HarnessKind::Gemini => sum(&["inputTokens"]),
            _ => sum(&["inputTokens", "cachedReadTokens", "cachedWriteTokens"]),
        };
        total.output += match self.order.harness {
            // Hier stecken die Gedanken schon in der Ausgabe.
            HarnessKind::Antigravity => sum(&["outputTokens"]),
            _ => sum(&["outputTokens", "thoughtTokens"]),
        };
    }

    // ---------- Meldungen während der Arbeit ----------

    fn update(&mut self, update: &Value) -> Vec<SessionEvent> {
        let child = update.pointer("/_meta/opencode~1child-session").is_some();
        let gemini = self.order.harness == HarnessKind::Gemini;
        match update["sessionUpdate"].as_str() {
            // Was ein Helfer schreibt, geht an den Agenten, nicht an den Menschen.
            Some("agent_message_chunk") if !child => {
                self.count(&update["_meta"]["usage"]);
                let text = update["content"]["text"].as_str().unwrap_or_default();
                if text.is_empty() || (gemini && text.starts_with(GEMINI_MODE)) {
                    return Vec::new();
                }
                self.refused = None;
                let message = update["messageId"].as_str().map(str::to_string);
                let events = if message != self.message {
                    self.flush()
                } else {
                    Vec::new()
                };
                self.message = message;
                self.text.push_str(text);
                events
            }
            Some("agent_thought_chunk") if gemini => {
                match update["content"]["text"].as_str() {
                    // Es folgen viele Versuche; einmal melden reicht.
                    Some(text) if text.starts_with(GEMINI_RETRY) => notice(&innermost(
                        text.split_once("] ").map_or(text, |(_, rest)| rest),
                    )),
                    _ => Vec::new(),
                }
            }
            Some("tool_call" | "tool_call_update") if gemini => {
                self.step(&spelled_out(update), child)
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
        if self.refused.as_deref().is_some_and(|refused| refused != id) {
            self.refused = None;
        }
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
            call.name = own_name(update).unwrap_or(title).to_string();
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
                self.wire.refuse(id);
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
        if self.order.harness == HarnessKind::Qwen
            && own_name(&params["toolCall"]) == Some(QWEN_ASKS)
        {
            return self.asked(id, params, option("allow_once"), option("reject_once"));
        }
        // Nie eine Freigabe auf Dauer: Danach fragte der Agent nicht mehr.
        let allow = option("allow_once").filter(|_| self.in_turn());
        if let Some(allow) = allow.clone().filter(|_| self.own_edit(&params["toolCall"])) {
            let outcome = json!({ "outcome": "selected", "optionId": allow });
            self.wire.reply(id, json!({ "outcome": outcome }));
            return Vec::new();
        }
        let allow = allow.filter(|_| self.order.approve);
        let reject = match option("reject_once") {
            Some(id) => json!({ "outcome": "selected", "optionId": id }),
            None => json!({ "outcome": "cancelled" }),
        };
        let Some(allow) = allow else {
            self.deny(params["toolCall"]["toolCallId"].as_str());
            self.wire.reply(id, json!({ "outcome": reject }));
            return Vec::new();
        };
        let mut events = self.flush();
        let asked = &match self.order.harness {
            HarnessKind::Gemini => spelled_out(&params["toolCall"]),
            _ => params["toolCall"].clone(),
        };
        let known = asked["toolCallId"]
            .as_str()
            .and_then(|id| self.calls.get(id));
        let name = known
            .map(|call| call.name.as_str())
            .filter(|name| !name.is_empty())
            .or_else(|| own_name(asked))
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
                "call": asked["toolCallId"],
                "allow": { "outcome": "selected", "optionId": allow },
                "reject": reject,
            }),
        });
        events
    }

    /// Ob der Agent nur Dateien im Projekt ändern will und das hier darf.
    fn own_edit(&self, call: &Value) -> bool {
        let places = call["locations"].as_array().map_or(&[][..], Vec::as_slice);
        self.order.edits
            && call["kind"] == "edit"
            && !places.is_empty()
            && places.iter().all(|place| {
                place["path"]
                    .as_str()
                    .is_some_and(|path| may_edit(Path::new(path), &self.order.workdir))
            })
    }

    fn deny(&mut self, call: Option<&str>) {
        self.denied = true;
        self.refused = Some(call.unwrap_or_default().to_string());
    }

    /// Qwen Code stellt seine Fragen in einer Freigabe. Die Antworten stehen
    /// neben der Entscheidung, unter der Nummer der Frage.
    fn asked(
        &mut self,
        id: &Value,
        params: &Value,
        allow: Option<Value>,
        reject: Option<Value>,
    ) -> Vec<SessionEvent> {
        let questions = questions(&params["toolCall"]["rawInput"]["questions"]);
        let allow = allow.filter(|_| self.order.ask && self.in_turn() && !questions.is_empty());
        let Some(allow) = allow else {
            self.deny(params["toolCall"]["toolCallId"].as_str());
            let outcome = match reject {
                Some(id) => json!({ "outcome": "selected", "optionId": id }),
                None => json!({ "outcome": "cancelled" }),
            };
            self.wire.reply(id, json!({ "outcome": outcome }));
            return Vec::new();
        };
        self.put(id, questions, json!({ "submit": allow }))
    }

    /// Legt dem Menschen Fragen vor. `how` sagt, wie die Antwort zurückgeht.
    fn put(&mut self, id: &Value, questions: Vec<Question>, how: Value) -> Vec<SessionEvent> {
        let mut events = self.flush();
        let key = request_key(id);
        self.open.push(key.clone());
        let mut input = json!({ "id": id, "questions": questions });
        for (name, value) in how.as_object().into_iter().flatten() {
            input[name] = value.clone();
        }
        self.requests.push(OpenRequest {
            request_id: key.clone(),
            tool: QUESTION_TOOL.into(),
            input,
        });
        events.push(SessionEvent::Question {
            request_id: key,
            questions,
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
            self.wire.reply(id, json!({ "action": "decline" }));
            return Vec::new();
        }
        self.put(id, questions, json!({ "fields": fields }))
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
            let id = self.wire.call(
                "_session/steering",
                json!({ "sessionId": session, "prompt": [text_block(&text)] }),
            );
            self.steering.insert(id, text);
        } else {
            self.notes.push(text);
        }
    }
}

impl Dialog for Acp {
    fn line(&mut self, value: &Value) -> Vec<SessionEvent> {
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

    fn flush(&mut self) -> Vec<SessionEvent> {
        self.message = None;
        let text = std::mem::take(&mut self.text).trim().to_string();
        if text.is_empty() {
            return Vec::new();
        }
        self.last_text.clone_from(&text);
        vec![SessionEvent::Text { text }]
    }

    fn answer(&mut self, open: &OpenRequest, answer: &Answer) -> Result<String, AnswerError> {
        let (decision, summary) = decide(open, answer)?;
        let id = &open.input["id"];
        let result = match decision {
            Decision::Allow => json!({ "outcome": open.input["allow"] }),
            Decision::Deny { text, .. } if !open.input["submit"].is_null() => {
                // Eine abgewiesene Frage hielte Qwen Code an.
                let asked = open.input["questions"].as_array().map_or(0, Vec::len);
                submitted(open, (0..asked).map(|_| json!(text)))
            }
            Decision::Choose(chosen) if !open.input["submit"].is_null() => {
                let asked = open.input["questions"].as_array().into_iter().flatten();
                let answers = asked.filter_map(|q| chosen.get(q["question"].as_str()?).cloned());
                submitted(open, answers)
            }
            Decision::Deny { text, noted } => {
                if open.is_question() {
                    self.skip_question(open, text, noted)
                } else {
                    self.deny(open.input["call"].as_str());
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
        self.wire.reply(id, result);
        self.open.retain(|key| *key != open.request_id);
        Ok(summary)
    }

    fn take_replies(&mut self) -> Vec<String> {
        self.wire.take()
    }

    fn take_requests(&mut self) -> Vec<OpenRequest> {
        std::mem::take(&mut self.requests)
    }

    fn reach(&self) -> Reach {
        self.reach
    }

    fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    fn tokens(&self) -> Option<Tokens> {
        self.tokens
    }

    fn cost_usd(&self) -> Option<f64> {
        self.cost_usd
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

/// Antworten auf Fragen von Qwen Code, in der Reihenfolge der Fragen.
fn submitted(open: &OpenRequest, answers: impl Iterator<Item = Value>) -> Value {
    let answers: Map<String, Value> = answers
        .enumerate()
        .map(|(at, answer)| (at.to_string(), answer))
        .collect();
    json!({
        "outcome": { "outcome": "selected", "optionId": open.input["submit"] },
        "answers": answers,
    })
}

const QWEN_ASKS: &str = "ask_user_question";

/// Gemini CLI nennt Werkzeug und Eingabe nicht gesondert. Der Name steckt in
/// der Nummer des Aufrufs (`write_file__write_file_1798_0`), Befehl oder Ziel
/// im Titel. Ergänzt beides so, wie andere Agenten es schicken.
fn spelled_out(call: &Value) -> Value {
    let mut call = call.clone();
    if let Some((name, _)) = call["toolCallId"]
        .as_str()
        .and_then(|id| id.split_once("__"))
    {
        call["name"] = json!(name);
    }
    let place = call.pointer("/locations/0/path").cloned();
    if call["rawInput"].is_null()
        && let Some(title) = call["title"].as_str().filter(|title| !title.is_empty())
    {
        call["rawInput"] = match (call["kind"].as_str(), place) {
            (Some("execute"), _) => json!({ "command": title }),
            (_, Some(path)) => json!({ "file_path": path }),
            _ => json!({ "description": title }),
        };
    }
    call
}

fn is_question(name: &str) -> bool {
    [QUESTION_TOOL, "question", QWEN_ASKS, "ask_question"].contains(&name)
}

/// Der Name des Werkzeugs, wo der Agent ihn neben dem Titel nennt.
fn own_name(call: &Value) -> Option<&str> {
    call["name"]
        .as_str()
        .or_else(|| call.pointer("/_meta/toolName").and_then(Value::as_str))
}

/// Manche Agenten reichen Fehler des Modells als JSON im Text weiter, auch
/// mehrfach verpackt. Liefert die eigentliche Meldung.
fn innermost(message: &str) -> String {
    let parsed = message.find('{').and_then(|at| {
        let mut values = serde_json::Deserializer::from_str(&message[at..]).into_iter::<Value>();
        values.next()?.ok()
    });
    let inner = parsed.as_ref().and_then(|value| {
        value
            .pointer("/error/message")
            .or_else(|| value.get("message"))
            .and_then(Value::as_str)
    });
    match inner {
        Some(inner) if !inner.is_empty() => innermost(inner),
        _ => message.to_string(),
    }
}

fn content_text(from: &Value) -> Option<&str> {
    from.pointer("/content/0/content/text")
        .and_then(Value::as_str)
}

/// Die Namen, unter denen die Oberfläche Freigaben kennt.
fn common_name(name: &str, kind: Option<&str>) -> String {
    match (name.to_ascii_lowercase().as_str(), kind) {
        ("bash" | "shell", _) | (_, Some("execute")) => "Bash",
        ("write" | "write_file", _) => "Write",
        ("edit" | "patch" | "apply_patch", _) | (_, Some("edit")) => "Edit",
        ("webfetch" | "web_fetch" | "fetchurl", _) => "WebFetch",
        ("websearch", _) => "WebSearch",
        ("exitplanmode" | "exit_plan_mode", _) => "ExitPlanMode",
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
        let fields = input.as_object().filter(|fields| !fields.is_empty())?;
        let only = (fields.len() == 1).then(|| fields.get("description")?.as_str());
        let text = only.flatten().map(str::to_string);
        Some(shorten(
            &text.unwrap_or_else(|| input.to_string()),
            MAX_APPROVAL_DETAIL,
        ))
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

#[cfg(test)]
#[path = "acp_tests.rs"]
mod tests;
