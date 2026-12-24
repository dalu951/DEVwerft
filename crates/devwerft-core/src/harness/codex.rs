//! Codex über seinen App Server (ADR-0086): JSON-RPC-Nachrichten über stdin und
//! stdout, eine je Zeile, wie sie auch die eigenen Oberflächen von Codex nutzen.
//! `codex exec` kann dagegen nicht nachfragen.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::answer::{Answer, AnswerError, Decision, decide};
use super::command::{Autonomy, SessionRequest, WORKFLOW_PROMPT};
use super::dialog::{Dialog, Reach, Wire, not_logged_in, notice, request_key, withdrawn};
use super::form::{filled, form, questions};
use super::harmless;
use super::stream::{
    MAX_APPROVAL_DETAIL, OpenRequest, QUESTION_TOOL, Question, QuotaWindow, SessionEvent, Tokens,
    shorten,
};
use crate::attachments::Kind;
use crate::models::HarnessEnv;

const MAX_DETAIL: usize = 120;

/// Was in einer Sitzung zu tun ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexOrder {
    pub workdir: PathBuf,
    /// Frühere Sitzung, die weitergeht.
    pub resume: Option<String>,
    /// Ordner außerhalb des Projekts, den der Agent lesen darf.
    pub reads: Option<PathBuf>,
    /// Eigene Sandbox von Codex.
    pub sandbox: &'static str,
    /// Wann Codex nachfragt.
    pub policy: &'static str,
    pub input: Vec<Value>,
    /// Freigaben an den Menschen weitergeben, sonst gelten sie als abgelehnt.
    pub approve: bool,
    /// Ein eigenes Modell statt der Anmeldung bei Codex.
    pub own_model: bool,
}

/// Argumente und Auftrag für einen Lauf, in dem Codex nachfragt.
pub(super) fn args(
    req: &SessionRequest,
    task: &str,
    backend: &HarnessEnv,
) -> (Vec<String>, CodexOrder) {
    let mut args: Vec<String> = vec!["app-server".into()];
    for option in [
        "features.default_mode_request_user_input=true",
        "suppress_unstable_features_warning=true",
    ] {
        args.extend(["-c".into(), option.into()]);
    }
    let mut given = backend.args.iter();
    while let Some(arg) = given.next() {
        // Der App Server kennt nur `-c`.
        match (arg.as_str(), &backend.model) {
            ("--model", Some(model)) => {
                given.next();
                args.extend([
                    "-c".into(),
                    format!("model={}", super::command::toml_string(model)),
                ]);
            }
            _ => args.push(arg.clone()),
        }
    }
    let mut input = vec![text(task)];
    for image in req.attachments.fresh(|kind| kind == Kind::Image) {
        input.push(json!({ "type": "localImage", "path": image.display().to_string() }));
    }
    let (sandbox, policy) = match req.autonomy {
        Autonomy::ReadOnly => ("read-only", "never"),
        // Fragt vor allem. Was in „Vorsichtig“ ohnehin erlaubt ist, nimmt die
        // App selbst an, siehe [`harmless`].
        Autonomy::Careful => ("workspace-write", "untrusted"),
        // Fragt nur, wenn etwas aus der Sandbox heraus muss.
        Autonomy::Autonomous => ("workspace-write", "on-request"),
    };
    let order = CodexOrder {
        workdir: req.workdir.clone(),
        resume: req.resume.clone(),
        reads: req.attachments.dir().map(PathBuf::from),
        sandbox,
        policy,
        input,
        approve: req.autonomy != Autonomy::ReadOnly,
        own_model: backend.model.is_some(),
    };
    (args, order)
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text, "text_elements": [] })
}

/// Worauf die Antwort von Codex noch aussteht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Hello,
    Thread,
    Turn,
}

/// Verbrauch einer Unterhaltung. Codex zählt frühere Läufe mit.
#[derive(Debug, Default, Clone, Copy)]
struct Count {
    before: Tokens,
    now: Tokens,
}

#[derive(Debug)]
pub(super) struct Codex {
    order: CodexOrder,
    wire: Wire,
    reach: Reach,
    waiting: Option<(u64, Stage)>,
    thread: Option<String>,
    /// Der laufende Durchgang, solange er Zusätze annimmt.
    turn: Option<String>,
    /// Gesagtes, dessen Empfang Codex noch nicht bestätigt hat.
    steering: HashMap<u64, String>,
    /// Was Codex nach diesem Durchgang noch erfahren muss.
    notes: Vec<String>,
    /// Dateien, die ein angekündigter Schritt ändern will.
    changes: HashMap<String, Vec<String>>,
    open: Vec<String>,
    last_text: String,
    retrying: bool,
    counts: HashMap<String, Count>,
    asked_quota: Option<u64>,
    quota: [Option<QuotaWindow>; 2],
    requests: Vec<OpenRequest>,
}

impl Codex {
    pub fn new(order: CodexOrder) -> Self {
        let mut codex = Self {
            order,
            wire: Wire::default(),
            reach: Reach::Silent,
            waiting: None,
            thread: None,
            turn: None,
            steering: HashMap::new(),
            notes: Vec::new(),
            changes: HashMap::new(),
            open: Vec::new(),
            last_text: String::new(),
            retrying: false,
            counts: HashMap::new(),
            asked_quota: None,
            quota: [None, None],
            requests: Vec::new(),
        };
        codex.ask(
            Stage::Hello,
            "initialize",
            json!({
                "clientInfo": {
                    "name": "devwerft",
                    "title": "DEVwerft",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": { "experimentalApi": true, "requestAttestation": false },
            }),
        );
        codex
    }

    fn ask(&mut self, stage: Stage, method: &str, params: Value) {
        let id = self.wire.call(method, params);
        self.waiting = Some((id, stage));
    }

    fn begin(&mut self, input: Vec<Value>) {
        self.reach = Reach::Working;
        let thread = self.thread.clone();
        self.ask(
            Stage::Turn,
            "turn/start",
            json!({ "threadId": thread, "input": input }),
        );
    }

    fn is_main(&self, params: &Value) -> bool {
        self.thread.is_some() && params["threadId"].as_str() == self.thread.as_deref()
    }

    // ---------- Antworten von Codex ----------

    fn response(&mut self, id: Option<u64>, value: &Value) -> Vec<SessionEvent> {
        let Some(id) = id else {
            return Vec::new();
        };
        if self.asked_quota == Some(id) {
            // Ohne Anmeldung gibt es kein Kontingent, das ist kein Fehler.
            return self.measure(&value["result"]["rateLimits"]);
        }
        if let Some(said) = self.steering.remove(&id) {
            if value.get("error").is_some() {
                self.notes.push(said);
            }
            return Vec::new();
        }
        let Some((_, stage)) = self.waiting.take_if(|(expected, _)| *expected == id) else {
            return Vec::new();
        };
        if let Some(error) = value.get("error") {
            let message = error["message"].as_str().unwrap_or_default();
            return vec![self.failed(self.reason(message, &Value::Null))];
        }
        let result = &value["result"];
        match stage {
            Stage::Hello => {
                self.reach = Reach::Greeted;
                self.wire.send(json!({ "method": "initialized" }));
                let mut params = json!({
                    "cwd": self.order.workdir.display().to_string(),
                    "approvalPolicy": self.order.policy,
                    "approvalsReviewer": "user",
                    "sandbox": self.order.sandbox,
                    "developerInstructions": WORKFLOW_PROMPT,
                });
                let method = match &self.order.resume {
                    Some(id) => {
                        params["threadId"] = json!(id);
                        params["excludeTurns"] = json!(true);
                        "thread/resume"
                    }
                    None => "thread/start",
                };
                self.ask(Stage::Thread, method, params);
                Vec::new()
            }
            Stage::Thread => {
                let id = result["thread"]["id"].as_str().unwrap_or_default();
                if id.is_empty() {
                    return vec![self.failed("Der Agent hat keine Sitzung geöffnet.".into())];
                }
                self.thread = Some(id.to_string());
                self.begin(self.order.input.clone());
                if !self.order.own_model {
                    self.asked_quota = Some(self.wire.call("account/rateLimits/read", Value::Null));
                }
                vec![SessionEvent::Started {
                    session_id: id.to_string(),
                    model: result["model"].as_str().map(str::to_string),
                }]
            }
            Stage::Turn => {
                self.turn = result["turn"]["id"].as_str().map(str::to_string);
                Vec::new()
            }
        }
    }

    fn failed(&self, summary: String) -> SessionEvent {
        self.finished(false, summary)
    }

    fn finished(&self, success: bool, summary: String) -> SessionEvent {
        SessionEvent::Finished {
            success,
            summary,
            session_id: self.thread.clone(),
            cost_usd: None,
            tokens: self.tokens(),
        }
    }

    fn reason(&self, message: &str, info: &Value) -> String {
        let refused = info == "unauthorized"
            || info
                .as_object()
                .into_iter()
                .flat_map(|info| info.values())
                .any(|info| info["httpStatusCode"] == 401);
        if refused && !self.order.own_model {
            return not_logged_in("Codex", "codex login");
        }
        match message.trim() {
            "" => "Der Agent meldet einen Fehler.".into(),
            message => shorten(message, 600),
        }
    }

    // ---------- Meldungen während der Arbeit ----------

    fn told(&mut self, method: &str, params: &Value) -> Vec<SessionEvent> {
        match method {
            "item/started" => self.item_started(&params["item"]),
            "item/completed" => self.item_completed(params),
            "turn/completed" if self.is_main(params) => self.turn_completed(&params["turn"]),
            "error" if params["willRetry"] == true => {
                // Es folgen mehrere Versuche; einmal melden reicht.
                if std::mem::replace(&mut self.retrying, true) {
                    return Vec::new();
                }
                let error = &params["error"];
                let message = error["additionalDetails"]
                    .as_str()
                    .or_else(|| error["message"].as_str());
                notice(message.unwrap_or_default())
            }
            "thread/tokenUsage/updated" => {
                self.count(params);
                Vec::new()
            }
            "account/rateLimits/updated" => self.measure(&params["rateLimits"]),
            "serverRequest/resolved" => {
                let key = request_key(&params["requestId"]);
                let waiting = self.open.contains(&key);
                self.open.retain(|open| *open != key);
                waiting.then(|| withdrawn(key)).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    fn item_started(&mut self, item: &Value) -> Vec<SessionEvent> {
        self.retrying = false;
        let (name, detail) = match item["type"].as_str() {
            Some("commandExecution") => ("bash", plain(&item["command"])),
            Some("mcpToolCall") => (
                item["tool"].as_str().unwrap_or("Werkzeug"),
                field(item, "server"),
            ),
            Some("webSearch") => ("web_search", field(item, "query")),
            Some("fileChange") => {
                // Gemeldet wird die Änderung, wenn sie geschehen ist.
                self.changes.insert(field(item, "id"), changed(item));
                return Vec::new();
            }
            _ => return Vec::new(),
        };
        vec![SessionEvent::Tool {
            name: name.to_string(),
            detail: shorten(&detail, MAX_DETAIL),
        }]
    }

    fn item_completed(&mut self, params: &Value) -> Vec<SessionEvent> {
        let item = &params["item"];
        let status = item["status"].as_str().unwrap_or_default();
        let failed = matches!(status, "failed" | "declined");
        let mut events = Vec::new();
        match item["type"].as_str() {
            // Was ein Helfer schreibt, geht an den Agenten, nicht an den Menschen.
            Some("agentMessage") if self.is_main(params) => {
                let text = field(item, "text").trim().to_string();
                if !text.is_empty() {
                    self.last_text.clone_from(&text);
                    events.push(SessionEvent::Text { text });
                }
            }
            Some("commandExecution") => {
                if failed || item["exitCode"].as_i64().unwrap_or(0) != 0 {
                    events.push(SessionEvent::ToolFailed);
                }
            }
            Some("mcpToolCall") if failed => events.push(SessionEvent::ToolFailed),
            Some("fileChange") => {
                self.changes.remove(&field(item, "id"));
                events.push(SessionEvent::Tool {
                    name: "edit".into(),
                    detail: shorten(&changed(item).join(", "), MAX_DETAIL),
                });
                if failed {
                    events.push(SessionEvent::ToolFailed);
                }
            }
            _ => {}
        }
        events
    }

    fn turn_completed(&mut self, turn: &Value) -> Vec<SessionEvent> {
        self.turn = None;
        self.waiting = None;
        // Was mit dem Durchgang offen blieb, wartet auf niemanden mehr.
        let mut events: Vec<_> = std::mem::take(&mut self.open)
            .into_iter()
            .map(withdrawn)
            .collect();
        self.notes
            .extend(std::mem::take(&mut self.steering).into_values());
        match turn["status"].as_str() {
            Some("completed") if !self.notes.is_empty() => {
                let notes = std::mem::take(&mut self.notes).join("\n\n");
                self.begin(vec![text(&notes)]);
            }
            Some("completed") => events.push(self.finished(true, self.last_text.clone())),
            Some("interrupted") => {
                events.push(self.failed("Der Agent hat die Arbeit abgebrochen.".into()));
            }
            _ => {
                let error = &turn["error"];
                let message = error["message"].as_str().unwrap_or_default();
                events.push(self.failed(self.reason(message, &error["codexErrorInfo"])));
            }
        }
        events
    }

    fn count(&mut self, params: &Value) {
        let Some(thread) = params["threadId"].as_str() else {
            return;
        };
        let read = |which: &str| {
            let usage = &params["tokenUsage"][which];
            Tokens {
                input: usage["inputTokens"].as_u64().unwrap_or(0),
                output: usage["outputTokens"].as_u64().unwrap_or(0),
            }
        };
        let (now, last) = (read("total"), read("last"));
        let working = self.reach == Reach::Working;
        let count = self.counts.entry(thread.to_string()).or_insert(Count {
            before: Tokens {
                input: now.input.saturating_sub(last.input),
                output: now.output.saturating_sub(last.output),
            },
            now,
        });
        count.now = now;
        if !working {
            count.before = now;
        }
    }

    /// Meldet das Kontingent, wenn sich daran etwas geändert hat. Codex nennt
    /// oft nur einen Teil, der Rest gilt weiter.
    fn measure(&mut self, limits: &Value) -> Vec<SessionEvent> {
        // Daneben gibt es Kontingente einzelner Modelle.
        if limits["limitId"].as_str().is_some_and(|id| id != "codex") {
            return Vec::new();
        }
        let before = self.quota.clone();
        for (at, name) in ["primary", "secondary"].iter().enumerate() {
            let window = &limits[*name];
            if let Some(used) = window["usedPercent"].as_f64() {
                self.quota[at] = Some(QuotaWindow {
                    left: (100.0 - used).clamp(0.0, 100.0).round() as u8,
                    minutes: window["windowDurationMins"].as_u64(),
                    until: window["resetsAt"].as_i64(),
                });
            }
        }
        if self.quota == before {
            return Vec::new();
        }
        vec![SessionEvent::Quota {
            windows: self.quota.iter().flatten().cloned().collect(),
        }]
    }

    // ---------- Anfragen von Codex ----------

    fn request(&mut self, method: &str, id: &Value, params: &Value) -> Vec<SessionEvent> {
        match method {
            "item/commandExecution/requestApproval" => self.command(id, params),
            "item/fileChange/requestApproval" => self.file_change(id, params),
            "item/tool/requestUserInput" => self.question(id, params),
            "mcpServer/elicitation/request" => self.server_asks(id, params),
            // Mehr Rechte für den ganzen Lauf vergibt die App nicht.
            "item/permissions/requestApproval" => {
                self.wire
                    .reply(id, json!({ "permissions": {}, "scope": "turn" }));
                Vec::new()
            }
            _ => {
                self.wire.refuse(id);
                Vec::new()
            }
        }
    }

    fn command(&mut self, id: &Value, params: &Value) -> Vec<SessionEvent> {
        if !self.order.approve {
            return self.decide_alone(id, false);
        }
        let workdir = self.order.workdir.clone();
        let cwd = PathBuf::from(field(params, "cwd"));
        let network = &params["networkApprovalContext"];
        // Mit Begründung oder eigener Nummer geht es um mehr als den Befehl,
        // etwa um einen zweiten Versuch ohne Sandbox.
        let plain_run = network.is_null()
            && params["reason"].is_null()
            && params["approvalId"].is_null()
            && params["kind"].as_str().is_none_or(|kind| kind == "command");
        let harmless = plain_run
            && params["command"]
                .as_str()
                .and_then(harmless::script)
                .is_some_and(|script| {
                    let mut roots = vec![workdir.as_path()];
                    roots.extend(self.order.reads.as_deref());
                    harmless::only_reads(&script, &cwd, &roots)
                });
        if harmless {
            return self.decide_alone(id, true);
        }
        let reason = params["reason"].as_str().map(|r| shorten(r, 300));
        let (tool, detail) = match network["host"].as_str() {
            Some(host) => ("WebFetch", host.to_string()),
            None => ("Bash", plain(&params["command"])),
        };
        let away = !cwd.as_os_str().is_empty() && !harmless::lies_in(&cwd, &workdir);
        let reason = reason.or_else(|| away.then(|| outside(&cwd.display().to_string())));
        self.approval(id, tool, detail, reason, decision(true), decision(false))
    }

    fn file_change(&mut self, id: &Value, params: &Value) -> Vec<SessionEvent> {
        if !self.order.approve {
            return self.decide_alone(id, false);
        }
        let paths = self
            .changes
            .get(&field(params, "itemId"))
            .cloned()
            .unwrap_or_default();
        let workdir = &self.order.workdir;
        let inside = |path: &String| harmless::may_edit(Path::new(path), workdir);
        if params["grantRoot"].is_null() && !paths.is_empty() && paths.iter().all(inside) {
            return self.decide_alone(id, true);
        }
        let away = paths.iter().find(|path| {
            let path = Path::new(path);
            path.is_absolute() && !harmless::lies_in(path, workdir)
        });
        let reason = params["reason"].as_str().map(|r| shorten(r, 300));
        let reason = reason.or_else(|| away.map(|path| outside(path)));
        let detail = paths.join(", ");
        self.approval(id, "Edit", detail, reason, decision(true), decision(false))
    }

    /// Beantwortet eine Anfrage, für die niemand gefragt werden muss.
    fn decide_alone(&mut self, id: &Value, accept: bool) -> Vec<SessionEvent> {
        self.wire.reply(id, decision(accept));
        Vec::new()
    }

    fn approval(
        &mut self,
        id: &Value,
        tool: &str,
        detail: String,
        reason: Option<String>,
        allow: Value,
        reject: Value,
    ) -> Vec<SessionEvent> {
        let key = request_key(id);
        self.open.push(key.clone());
        self.requests.push(OpenRequest {
            request_id: key.clone(),
            tool: tool.to_string(),
            input: json!({ "id": id, "allow": allow, "reject": reject }),
        });
        vec![SessionEvent::Approval {
            request_id: key,
            tool: tool.to_string(),
            detail: shorten(&detail, MAX_APPROVAL_DETAIL),
            reason,
        }]
    }

    fn question(&mut self, id: &Value, params: &Value) -> Vec<SessionEvent> {
        let raw = &params["questions"];
        let shown = questions(raw);
        let ids: Vec<&Value> = raw
            .as_array()
            .into_iter()
            .flatten()
            .map(|q| &q["id"])
            .collect();
        let secret = raw
            .as_array()
            .into_iter()
            .flatten()
            .any(|q| q["isSecret"] == true);
        // Ein Geheimnis stünde danach im Verlauf.
        if shown.is_empty() || shown.len() != ids.len() || secret {
            self.wire.reply(id, json!({ "answers": {} }));
            return Vec::new();
        }
        let how = json!({ "ids": ids });
        self.put(id, shown, how)
    }

    /// Ein MCP-Server fragt nach, oder Codex fragt, ob es ihn nutzen darf.
    fn server_asks(&mut self, id: &Value, params: &Value) -> Vec<SessionEvent> {
        let decline = json!({ "action": "decline", "content": null, "_meta": null });
        let (shown, fields) = form(params, None);
        if params["mode"] == "url" || (shown.is_empty() && !self.order.approve) {
            self.wire.reply(id, decline);
            return Vec::new();
        }
        if !shown.is_empty() {
            return self.put(id, shown, json!({ "fields": fields }));
        }
        let server = field(params, "serverName");
        let message = field(params, "message");
        let meta = &params["_meta"];
        // Ältere Versionen nennen das Werkzeug nur im Text.
        let tool = meta["tool_name"]
            .as_str()
            .or_else(|| message.split('"').nth(1))
            .unwrap_or("?");
        let detail = match meta["tool_params"].as_object() {
            Some(given) if !given.is_empty() => meta["tool_params"].to_string(),
            _ => message.clone(),
        };
        let allow = json!({ "action": "accept", "content": {}, "_meta": null });
        let tool = format!("mcp__{server}__{tool}");
        self.approval(id, &tool, detail, None, allow, decline)
    }

    /// Legt dem Menschen Fragen vor. `how` sagt, wie die Antwort zurückgeht.
    fn put(&mut self, id: &Value, shown: Vec<Question>, how: Value) -> Vec<SessionEvent> {
        let key = request_key(id);
        self.open.push(key.clone());
        let mut input = json!({ "id": id, "questions": shown });
        for (name, value) in how.as_object().into_iter().flatten() {
            input[name] = value.clone();
        }
        self.requests.push(OpenRequest {
            request_id: key.clone(),
            tool: QUESTION_TOOL.into(),
            input,
        });
        vec![SessionEvent::Question {
            request_id: key,
            questions: shown,
        }]
    }

    /// Sagt Codex etwas dazu, solange es arbeitet, sonst nach dem Durchgang.
    fn tell(&mut self, said: String) {
        let Some(turn) = self.turn.clone() else {
            self.notes.push(said);
            return;
        };
        let thread = self.thread.clone();
        let id = self.wire.call(
            "turn/steer",
            json!({ "threadId": thread, "expectedTurnId": turn, "input": [text(&said)] }),
        );
        self.steering.insert(id, said);
    }
}

impl Dialog for Codex {
    fn line(&mut self, value: &Value) -> Vec<SessionEvent> {
        let id = value.get("id").filter(|id| !id.is_null());
        let params = &value["params"];
        match (value["method"].as_str(), id) {
            (Some(method), Some(id)) => self.request(method, id, params),
            (Some(method), None) => self.told(method, params),
            (None, Some(id)) => self.response(id.as_u64(), value),
            _ => Vec::new(),
        }
    }

    fn flush(&mut self) -> Vec<SessionEvent> {
        // Codex meldet Texte erst, wenn sie fertig sind.
        Vec::new()
    }

    fn answer(&mut self, open: &OpenRequest, answer: &Answer) -> Result<String, AnswerError> {
        let (decision, summary) = decide(open, answer)?;
        let input = &open.input;
        let by_id = |answer: &dyn Fn(&Value) -> Value| {
            let ids = input["ids"].as_array().into_iter().flatten();
            let asked = input["questions"].as_array().into_iter().flatten();
            let answers = ids.zip(asked).filter_map(|(id, question)| {
                let given = answer(&question["question"]);
                Some((id.as_str()?.to_string(), json!({ "answers": [given] })))
            });
            json!({ "answers": answers.collect::<serde_json::Map<_, _>>() })
        };
        let result = match decision {
            Decision::Allow => input["allow"].clone(),
            Decision::Deny { text, .. } if !input["ids"].is_null() => by_id(&|_| json!(text)),
            Decision::Choose(chosen) if !input["ids"].is_null() => by_id(&|question| {
                let question = question.as_str().unwrap_or_default();
                chosen.get(question).cloned().unwrap_or_default()
            }),
            Decision::Deny { text, noted } => {
                if noted {
                    self.tell(text);
                }
                match open.is_question() {
                    true => json!({ "action": "decline", "content": null, "_meta": null }),
                    false => input["reject"].clone(),
                }
            }
            Decision::Choose(chosen) => {
                let (content, own) = filled(&input["fields"], &chosen);
                if !own.is_empty() {
                    self.tell(own.join("\n"));
                }
                let action = if content.is_empty() {
                    "decline"
                } else {
                    "accept"
                };
                json!({ "action": action, "content": content, "_meta": null })
            }
        };
        self.wire.reply(&input["id"], result);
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
        self.thread.as_deref()
    }

    fn tokens(&self) -> Option<Tokens> {
        let mut total = Tokens::default();
        for count in self.counts.values() {
            total.input += count.now.input.saturating_sub(count.before.input);
            total.output += count.now.output.saturating_sub(count.before.output);
        }
        (total.total() > 0).then_some(total)
    }

    fn limited_until(&self) -> Option<i64> {
        let empty = self.quota.iter().flatten().filter(|w| w.left == 0);
        empty.filter_map(|window| window.until).max()
    }
}

fn decision(accept: bool) -> Value {
    json!({ "decision": if accept { "accept" } else { "decline" } })
}

fn field(from: &Value, name: &str) -> String {
    from[name].as_str().unwrap_or_default().to_string()
}

/// Der Befehl, wie ihn der Agent geschrieben hat.
fn plain(command: &Value) -> String {
    let command = command.as_str().unwrap_or_default();
    harmless::script(command).unwrap_or_else(|| command.to_string())
}

/// Alle Pfade einer Dateiänderung, auch das Ziel beim Umbenennen.
fn changed(item: &Value) -> Vec<String> {
    item["changes"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|change| [&change["path"], &change["kind"]["move_path"]])
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn outside(path: &str) -> String {
    format!("Außerhalb des Projekts: {}", shorten(path, 200))
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
