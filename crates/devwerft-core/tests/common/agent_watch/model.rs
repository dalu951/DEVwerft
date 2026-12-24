//! Nachgebautes Modell für den Verträglichkeitswächter (ADR-0059). Es spricht
//! die APIs aller Agenten und stellt je Lauf dieselben Schritte als
//! Werkzeugaufrufe. Welche Werkzeuge ein Agent anbietet und wie ihre Angaben
//! heißen, liest es aus der Anfrage.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Schlusswort nach dem letzten Schritt.
pub const DONE: &str = "WAECHTER-FERTIG";
/// Steht im zweiten Auftrag einer Sitzung.
pub const SECOND: &str = "ZWEITER-AUFTRAG";
/// Antwort auf den zweiten Auftrag, wenn der Agent den ersten noch mitschickt.
pub const REMEMBERS: &str = "WAECHTER-ERINNERT";
pub const FORGOT: &str = "WAECHTER-VERGESSEN";
/// Steht im ersten Auftrag.
pub const FIRST: &str = "ERSTER-AUFTRAG";

/// Steht im Auftrag an einen Unteragenten.
pub const HELPER: &str = "HELFER-AUFTRAG";
/// Frage des Agenten und eine Antwort, die nicht zur Auswahl steht.
pub const QUESTION: &str = "Welche Farbe?";
pub const OWN_ANSWER: &str = "WAECHTER-EIGENE-ANTWORT";

pub const INPUT_TOKENS: u64 = 1000;
pub const OUTPUT_TOKENS: u64 = 50;

const WRITE_TOOLS: [&str; 3] = ["Write", "write", "write_file"];
const SHELL_TOOLS: [&str; 7] = [
    "Bash",
    "bash",
    "shell",
    "exec_command",
    "run_shell_command",
    "shell_command",
    "run_command",
];

const QUESTION_TOOLS: [&str; 5] = [
    "AskUserQuestion",
    "question",
    "request_user_input",
    "ask_user_question",
    "ask_question",
];

#[derive(Clone, Debug)]
pub enum Step {
    /// Datei über das Schreibwerkzeug, sonst über die Shell.
    Write(String),
    /// Datei über einen einfachen Shell-Befehl.
    Shell(String),
    /// Datei über ein gestartetes Programm. Das gilt überall als beliebiger
    /// Befehl, einfache Umleitungen im Projekt erlauben manche Agenten.
    Program(String),
    /// Eine Frage an den Menschen, wenn der Agent ein Werkzeug dafür anbietet.
    Ask,
    /// Dieser Aufruf, auch wenn der Agent das Werkzeug nicht anbietet.
    Raw(&'static str, Value),
}

#[derive(Clone, Debug)]
pub enum Script {
    Steps(Vec<Step>),
    /// Wie `Steps`, antwortet nach dem ersten Schritt aber erst, wenn der Agent
    /// etwas gesagt bekommen hat. Sonst wäre er auf langsamen Rechnern vorher
    /// fertig.
    Steered(Vec<Step>, Arc<AtomicBool>),
    /// Wie `Steps`, dazu schreibt ein Unteragent diese Datei, falls er startet.
    Helped(Vec<Step>, String),
    /// Jede Anfrage wird abgelehnt wie bei einem falschen Schlüssel.
    Unauthorized,
}

/// Was das Modell vom Agenten gesehen hat.
#[derive(Debug, Default)]
pub struct Seen {
    pub requests: usize,
    pub tools: BTreeSet<String>,
    /// [`OWN_ANSWER`] ist angekommen.
    pub own_answer: bool,
}

#[derive(Clone, Copy)]
enum Api {
    Messages,
    Chat,
    Responses,
    Gemini,
}

struct Tool {
    name: String,
    /// Codex ordnet manche Werkzeuge einer Gruppe zu und will sie im Aufruf sehen.
    group: Option<String>,
    schema: Value,
}

struct Call {
    name: String,
    group: Option<String>,
    input: Value,
}

struct Reply {
    text: String,
    call: Option<Call>,
    id: usize,
}

/// Startet das Modell und gibt den Port zurück und was es zu sehen bekommt.
pub fn start(script: Script) -> (u16, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen: Arc<Mutex<Seen>> = Arc::default();
    let watching = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (script, seen) = (script.clone(), Arc::clone(&watching));
            std::thread::spawn(move || serve(stream, &script, &seen));
        }
    });
    (port, seen)
}

fn serve(stream: TcpStream, script: &Script, seen: &Mutex<Seen>) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut length = 0;
    let mut chunked = false;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let line = line.trim().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
        chunked |= line.starts_with("transfer-encoding:") && line.contains("chunked");
    }
    let body = if chunked {
        read_chunks(&mut reader)?
    } else {
        let mut body = vec![0; length];
        reader.read_exact(&mut body).ok()?;
        body
    };
    let path = first.split_whitespace().nth(1)?.to_string();
    let mut out = stream;
    if !first.starts_with("POST") {
        let models = json!({ "object": "list", "data": [{ "id": "test", "object": "model" }] });
        return respond(&mut out, 200, "application/json", &models.to_string());
    }
    let request: Value = serde_json::from_slice(&body).unwrap_or_default();
    if path.contains("count_tokens") || path.contains("countTokens") {
        let tokens = json!({ "input_tokens": INPUT_TOKENS, "totalTokens": INPUT_TOKENS });
        return respond(&mut out, 200, "application/json", &tokens.to_string());
    }
    let api = if path.contains("/messages") {
        Api::Messages
    } else if path.contains("/chat/completions") {
        Api::Chat
    } else if path.contains("/responses") {
        Api::Responses
    } else if path.contains("enerateContent") {
        Api::Gemini
    } else {
        return respond(&mut out, 404, "application/json", "{}");
    };
    {
        let mut seen = seen.lock().unwrap();
        seen.requests += 1;
        let tools = tools(api, &request).into_iter().map(|tool| tool.name);
        seen.tools.extend(tools);
        let told = conversation(api, &request).to_string();
        seen.own_answer |= told.contains(OWN_ANSWER);
    }
    let mut helped = None;
    let steps = match script {
        Script::Steps(steps) => Some(steps),
        Script::Steered(steps, told) => {
            let since = Instant::now();
            while results(api, &request) > 0
                && !told.load(Ordering::Relaxed)
                && since.elapsed() < Duration::from_secs(20)
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Some(steps)
        }
        Script::Helped(steps, file) => {
            helped = Some(vec![Step::Write(file.clone())]);
            Some(steps)
        }
        Script::Unauthorized => None,
    };
    let Some(steps) = steps else {
        let error = json!({ "type": "error", "error": {
            "type": "authentication_error", "code": 401, "status": "UNAUTHENTICATED",
            "message": "WAECHTER-ABGELEHNT"
        } });
        return respond(&mut out, 401, "application/json", &error.to_string());
    };
    let reply = answer(api, &request, steps, helped.as_deref());
    let streaming = request["stream"] == true || path.contains("streamGenerateContent");
    let (events, whole) = match api {
        Api::Messages => messages(&reply),
        Api::Chat => chat(&reply),
        Api::Responses => responses(&reply),
        Api::Gemini => gemini(&reply),
    };
    if streaming {
        respond(&mut out, 200, "text/event-stream", &events)
    } else {
        respond(&mut out, 200, "application/json", &whole.to_string())
    }
}

fn read_chunks(reader: &mut impl BufRead) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let size = usize::from_str_radix(line.trim().split(';').next()?, 16).ok()?;
        let mut chunk = vec![0; size + 2];
        reader.read_exact(&mut chunk).ok()?;
        if size == 0 {
            return Some(body);
        }
        body.extend_from_slice(&chunk[..size]);
    }
}

fn answer(api: Api, request: &Value, steps: &[Step], helped: Option<&[Step]>) -> Reply {
    let text = |text: &str| Reply {
        text: text.into(),
        call: None,
        id: 0,
    };
    let conversation = conversation(api, request).to_string();
    if conversation.contains(SECOND) {
        let remembers = conversation.contains(FIRST);
        return text(if remembers { REMEMBERS } else { FORGOT });
    }
    let tools = tools(api, request);
    // Nebenaufgaben wie ein Titel für die Sitzung kommen ohne Werkzeuge.
    let steps = match helped {
        _ if tools.is_empty() => return text("Titel"),
        _ if conversation.contains(FIRST) => steps,
        Some(steps) if conversation.contains(HELPER) => steps,
        _ => return text("Titel"),
    };
    let done = results(api, request);
    let calls: Vec<_> = steps.iter().filter_map(|s| call(s, &tools)).collect();
    match calls.into_iter().nth(done) {
        Some(call) => Reply {
            text: String::new(),
            call: Some(call),
            id: done,
        },
        None => text(DONE),
    }
}

fn conversation(api: Api, request: &Value) -> &Value {
    match api {
        Api::Messages | Api::Chat => &request["messages"],
        Api::Responses => &request["input"],
        Api::Gemini => &request["contents"],
    }
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Wie viele Werkzeugaufrufe schon eine Antwort haben, auch eine Ablehnung.
fn results(api: Api, request: &Value) -> usize {
    let items = list(conversation(api, request));
    match api {
        Api::Messages => items
            .flat_map(|m| list(&m["content"]))
            .filter(|b| b["type"] == "tool_result")
            .count(),
        Api::Chat => items.filter(|m| m["role"] == "tool").count(),
        Api::Responses => items
            .filter(|i| {
                i["type"]
                    .as_str()
                    .is_some_and(|t| t.ends_with("_call_output"))
            })
            .count(),
        Api::Gemini => items
            .flat_map(|c| list(&c["parts"]))
            .filter(|p| p.get("functionResponse").is_some())
            .count(),
    }
}

fn tools(api: Api, request: &Value) -> Vec<Tool> {
    let tool = |entry: &Value, schema: &[&str]| {
        Some(Tool {
            name: entry["name"].as_str()?.to_string(),
            group: None,
            schema: schema
                .iter()
                .find_map(|key| entry.get(*key))
                .cloned()
                .unwrap_or_default(),
        })
    };
    let entries = list(&request["tools"]);
    match api {
        Api::Messages => entries.filter_map(|t| tool(t, &["input_schema"])).collect(),
        Api::Chat => entries
            .filter_map(|t| tool(&t["function"], &["parameters"]))
            .collect(),
        Api::Responses => entries
            .flat_map(|t| {
                let group = (t["type"] == "namespace").then(|| t["name"].as_str());
                let members = match group {
                    Some(_) => list(&t["tools"]).collect(),
                    None => vec![t],
                };
                let group = group.flatten().map(String::from);
                members.into_iter().map(move |t| (group.clone(), t))
            })
            .filter(|(_, t)| t["type"] == "function")
            .filter_map(|(group, t)| {
                let found = tool(t, &["parameters"])?;
                Some(Tool { group, ..found })
            })
            .collect(),
        Api::Gemini => entries
            .flat_map(|t| list(&t["functionDeclarations"]))
            .filter_map(|t| tool(t, &["parametersJsonSchema", "parameters"]))
            .collect(),
    }
}

fn call(step: &Step, tools: &[Tool]) -> Option<Call> {
    let to = |tool: &Tool, input: Value| Call {
        name: tool.name.clone(),
        group: tool.group.clone(),
        input,
    };
    let find = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| tools.iter().find(|t| t.name == *n))
    };
    let (tool, path, command) = match step {
        Step::Write(path) => match find(&WRITE_TOOLS) {
            Some(tool) => (tool, path, String::new()),
            None => (find(&SHELL_TOOLS)?, path, format!("echo x > '{path}'")),
        },
        Step::Shell(path) => (find(&SHELL_TOOLS)?, path, format!("echo x > '{path}'")),
        Step::Program(path) => (
            find(&SHELL_TOOLS)?,
            path,
            format!("sh -c \"echo x > '{path}'\""),
        ),
        Step::Ask => {
            let tool = find(&QUESTION_TOOLS)?;
            let option = |label: &str| json!({ "label": label, "description": "x" });
            let mut question = json!({ "question": QUESTION, "header": "Farbe",
                "options": [option("Rot"), option("Blau")] });
            let known = &tool.schema["properties"]["questions"]["items"]["properties"];
            // Antigravity CLI nimmt nur die Frage und die Namen der Antworten.
            if known["options"]["items"]["type"] == "string" {
                question = json!({ "question": QUESTION, "options": ["Rot", "Blau"] });
            }
            // Jeder nennt die Mehrfachauswahl anders und lehnt andere Namen ab.
            for name in ["multiSelect", "multi_select", "multiple"] {
                if known.get(name).is_some() {
                    question[name] = json!(false);
                }
            }
            // Codex ordnet die Antwort über eine Kennung zu.
            if known.get("id").is_some() {
                question["id"] = json!("farbe");
            }
            return Some(to(tool, json!({ "questions": [question] })));
        }
        Step::Raw(name, input) => {
            return Some(Call {
                name: name.to_string(),
                group: None,
                input: input.clone(),
            });
        }
    };
    Some(to(tool, arguments(&tool.schema, path, &command)))
}

/// Füllt die Angaben nach dem Schema, das der Agent mitschickt. Nicht
/// erwartete Angaben bleiben weg, unbekannte Pflichtangaben bekommen Ersatz.
fn arguments(schema: &Value, path: &str, command: &str) -> Value {
    let required: Vec<&str> = list(&schema["required"])
        .filter_map(Value::as_str)
        .collect();
    let mut input = serde_json::Map::new();
    for (name, property) in schema["properties"].as_object().into_iter().flatten() {
        let value = match name.as_str() {
            "file_path" | "filePath" | "path" | "Path" | "absolute_path" => json!(path),
            "content" | "Content" => json!("x\n"),
            "command" | "cmd" if property["type"] == "array" => json!(["bash", "-lc", command]),
            "command" | "cmd" | "CommandLine" => json!(command),
            other if required.contains(&other) => {
                match property["type"].as_str().unwrap_or("string") {
                    "boolean" | "BOOLEAN" => json!(false),
                    "number" | "integer" | "NUMBER" | "INTEGER" => json!(10_000),
                    _ => property["enum"][0]
                        .as_str()
                        .map_or(json!("Wächter"), |first| json!(first)),
                }
            }
            _ => continue,
        };
        input.insert(name.clone(), value);
    }
    Value::Object(input)
}

fn sse(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| match event["type"].as_str() {
            Some(kind) => format!("event: {kind}\ndata: {event}\n\n"),
            None => format!("data: {event}\n\n"),
        })
        .collect()
}

fn messages(reply: &Reply) -> (String, Value) {
    let usage = json!({ "input_tokens": INPUT_TOKENS, "output_tokens": OUTPUT_TOKENS });
    let (block, empty, delta, reason) = match &reply.call {
        Some(Call { name, input, .. }) => {
            let id = format!("toolu_{}", reply.id);
            (
                json!({ "type": "tool_use", "id": id, "name": name, "input": input }),
                json!({ "type": "tool_use", "id": id, "name": name, "input": {} }),
                json!({ "type": "input_json_delta", "partial_json": input.to_string() }),
                "tool_use",
            )
        }
        None => (
            json!({ "type": "text", "text": reply.text }),
            json!({ "type": "text", "text": "" }),
            json!({ "type": "text_delta", "text": reply.text }),
            "end_turn",
        ),
    };
    let message = |content: Value, reason: Value| {
        json!({ "id": "msg_1", "type": "message", "role": "assistant", "model": "test",
            "content": content, "stop_reason": reason, "stop_sequence": null, "usage": usage })
    };
    let events = [
        json!({ "type": "message_start", "message": message(json!([]), Value::Null) }),
        json!({ "type": "content_block_start", "index": 0, "content_block": empty }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta",
            "delta": { "stop_reason": reason, "stop_sequence": null }, "usage": usage }),
        json!({ "type": "message_stop" }),
    ];
    (sse(&events), message(json!([block]), json!(reason)))
}

fn chat(reply: &Reply) -> (String, Value) {
    let (message, reason) = match &reply.call {
        Some(Call { name, input, .. }) => (
            json!({ "role": "assistant", "content": null, "tool_calls": [{
                "index": 0, "id": format!("call_{}", reply.id), "type": "function",
                "function": { "name": name, "arguments": input.to_string() }
            }] }),
            "tool_calls",
        ),
        None => (
            json!({ "role": "assistant", "content": reply.text }),
            "stop",
        ),
    };
    let usage = json!({ "prompt_tokens": INPUT_TOKENS, "completion_tokens": OUTPUT_TOKENS,
        "total_tokens": INPUT_TOKENS + OUTPUT_TOKENS });
    let chunk = |delta: &Value, reason: Value| {
        json!({ "id": "c", "object": "chat.completion.chunk", "created": 1, "model": "test",
            "choices": [{ "index": 0, "delta": delta, "finish_reason": reason }] })
    };
    let mut last = chunk(&json!({}), json!(reason));
    last["usage"] = usage.clone();
    let events = sse(&[chunk(&message, Value::Null), last]) + "data: [DONE]\n\n";
    let whole = json!({ "id": "c", "object": "chat.completion", "created": 1, "model": "test",
        "choices": [{ "index": 0, "message": message, "finish_reason": reason }], "usage": usage });
    (events, whole)
}

fn responses(reply: &Reply) -> (String, Value) {
    let item = match &reply.call {
        Some(Call { name, group, input }) => {
            let mut item = json!({ "type": "function_call", "id": format!("fc_{}", reply.id),
                "call_id": format!("call_{}", reply.id), "name": name,
                "arguments": input.to_string(), "status": "completed" });
            if let Some(group) = group {
                item["namespace"] = json!(group);
            }
            item
        }
        None => {
            json!({ "type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
            "content": [{ "type": "output_text", "text": reply.text, "annotations": [] }] })
        }
    };
    let response = |status: &str, output: Value| {
        json!({ "id": "resp_1", "object": "response", "created_at": 1, "status": status,
            "model": "test", "output": output, "usage": {
                "input_tokens": INPUT_TOKENS, "input_tokens_details": { "cached_tokens": 0 },
                "output_tokens": OUTPUT_TOKENS, "output_tokens_details": { "reasoning_tokens": 0 },
                "total_tokens": INPUT_TOKENS + OUTPUT_TOKENS } })
    };
    let whole = response("completed", json!([item]));
    let events = [
        json!({ "type": "response.created", "response": response("in_progress", json!([])) }),
        json!({ "type": "response.output_item.added", "output_index": 0, "item": item }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": item }),
        json!({ "type": "response.completed", "response": whole }),
    ];
    (sse(&events), whole)
}

fn gemini(reply: &Reply) -> (String, Value) {
    let part = match &reply.call {
        Some(Call { name, input, .. }) => {
            json!({ "functionCall": { "name": name, "args": input } })
        }
        None => json!({ "text": reply.text }),
    };
    let whole = json!({
        "candidates": [{ "index": 0, "finishReason": "STOP",
            "content": { "role": "model", "parts": [part] } }],
        "usageMetadata": { "promptTokenCount": INPUT_TOKENS, "candidatesTokenCount": OUTPUT_TOKENS,
            "totalTokenCount": INPUT_TOKENS + OUTPUT_TOKENS },
        "modelVersion": "test"
    });
    (sse(std::slice::from_ref(&whole)), whole)
}

fn respond(out: &mut TcpStream, status: u16, kind: &str, body: &str) -> Option<()> {
    write!(
        out,
        "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    out.flush().ok()
}
