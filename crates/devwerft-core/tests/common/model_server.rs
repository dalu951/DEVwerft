//! Nachgebauter Modell-Server mit beiden APIs. Er rechnet nichts, kürzt aber
//! wie Ollama und macht auf Wunsch die Fehler, die echte Server machen.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tools {
    Good,
    /// Ab dem dritten Aufruf „Read.Read“ statt „Read“.
    DoubledName,
    AsText,
    Ignored,
    Rejected,
    BadArguments,
    Endless,
    GivesUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Images {
    Seen,
    /// Der Server lässt das Bild still weg.
    Dropped,
    Rejected,
}

#[derive(Clone, Debug)]
pub struct Behavior {
    /// Kontext in Tokens, ein Wort zählt als eines.
    pub context: usize,
    /// Zu lange Texte ablehnen (vLLM) statt still kürzen (Ollama).
    pub reject: bool,
    pub stream: bool,
    pub tools: Tools,
    pub images: Images,
    /// Pause vor jeder Antwort.
    pub delay: Duration,
    /// Auskunft des Servers, Pfad und Antwort.
    pub facts: Option<(&'static str, Value)>,
}

impl Default for Behavior {
    fn default() -> Self {
        Self {
            context: 65_536,
            reject: false,
            stream: true,
            tools: Tools::Good,
            images: Images::Seen,
            delay: Duration::ZERO,
            facts: None,
        }
    }
}

pub struct ModelServer {
    pub address: String,
    /// Alle Aufträge an das Modell.
    pub requests: Arc<Mutex<Vec<Value>>>,
}

impl ModelServer {
    pub fn start(behavior: Behavior) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (behavior, seen) = (behavior.clone(), Arc::clone(&seen));
                std::thread::spawn(move || {
                    let _ = serve(stream, &behavior, &seen);
                });
            }
        });
        Self { address, requests }
    }
}

fn serve(stream: TcpStream, behavior: &Behavior, seen: &Mutex<Vec<Value>>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let line = line.trim().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let path = first
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let mut out = stream;
    if first.starts_with("GET") {
        return match &behavior.facts {
            Some((known, answer)) if path == *known => {
                respond(&mut out, 200, "application/json", &answer.to_string())
            }
            _ => respond(&mut out, 404, "application/json", "{}"),
        };
    }
    let request: Value = serde_json::from_slice(&body)?;
    seen.lock().unwrap().push(request.clone());
    std::thread::sleep(behavior.delay);
    let anthropic = path.ends_with("/messages");
    let (status, answer) = answer(behavior, &request);
    if status != 200 {
        return respond(
            &mut out,
            status,
            "application/json",
            r#"{"error":{"message":"nein"}}"#,
        );
    }
    if behavior.stream {
        let events = if anthropic {
            messages_events(&answer)
        } else {
            chat_events(&answer)
        };
        respond(&mut out, 200, "text/event-stream", &events)
    } else {
        respond(
            &mut out,
            200,
            "application/json",
            &whole(&answer, anthropic).to_string(),
        )
    }
}

struct Answer {
    text: String,
    call: Option<(String, Value)>,
    prompt: usize,
    cut_off: bool,
}

fn answer(behavior: &Behavior, request: &Value) -> (u16, Answer) {
    let messages = request["messages"].as_array().cloned().unwrap_or_default();
    let prompt = messages[0]["content"].as_str().unwrap_or_default();
    let words: Vec<&str> = prompt.split_whitespace().collect();
    let output = request["max_tokens"].as_u64().unwrap_or(0) as usize;
    let mut result = Answer {
        text: String::new(),
        call: None,
        prompt: words.len().min(behavior.context),
        cut_off: false,
    };
    if behavior.reject && words.len() + output > behavior.context {
        return (400, result);
    }
    if messages[0]["content"].is_array() {
        match behavior.images {
            Images::Seen => result.text = "The number is 4 7 2 9.".into(),
            Images::Dropped => result.text = "none".into(),
            Images::Rejected => return (500, result),
        }
        return (200, result);
    }
    // Wie Ollama: Der Anfang fällt weg, eine Fehlermeldung gibt es nicht.
    let kept = &words[words.len().saturating_sub(behavior.context)..];

    if request["tools"].is_array() {
        let turn = messages.iter().filter(|m| m["role"] == "assistant").count();
        let steps = [
            ("Read", json!({ "file_path": "notes/plan.txt" })),
            ("Bash", json!({ "command": "ls notes" })),
            ("Grep", json!({ "pattern": "milestone" })),
        ];
        let (name, arguments) = steps[turn % 3].clone();
        let mut call = |name: &str, arguments| result.call = Some((name.into(), arguments));
        match behavior.tools {
            Tools::Rejected => return (400, result),
            Tools::DoubledName if turn >= 2 => call(&format!("{name}.{name}"), arguments),
            Tools::BadArguments => call(name, json!({ "wrong": 1 })),
            Tools::AsText => {
                result.text = r#"<tool_call>{"name":"Read","arguments":{}}</tool_call>"#.into();
            }
            Tools::Ignored => result.text = "I cannot do that.".into(),
            Tools::GivesUp if turn >= 2 => result.text = "finished".into(),
            Tools::Endless => {
                result.text = "</parameter>".into();
                result.cut_off = true;
            }
            _ => call(name, arguments),
        }
    } else if prompt.contains("room number") {
        result.text = kept
            .iter()
            .map(|word| word.trim_end_matches('.'))
            .filter(|word| word.len() == 5 && word.chars().all(|c| c.is_ascii_digit()))
            .collect::<Vec<_>>()
            .join(", ");
        if result.text.is_empty() {
            result.text = "I do not know.".into();
        }
    } else {
        result.text = "one, two, three, four, five, six, seven, eight".into();
    }
    (200, result)
}

fn stop_reason(answer: &Answer, anthropic: bool) -> &'static str {
    match (answer.cut_off, answer.call.is_some(), anthropic) {
        (true, _, true) => "max_tokens",
        (true, _, false) => "length",
        (_, true, true) => "tool_use",
        (_, true, false) => "tool_calls",
        (_, _, true) => "end_turn",
        _ => "stop",
    }
}

fn chat_events(answer: &Answer) -> String {
    let mut events: Vec<Value> = answer
        .text
        .split_inclusive(' ')
        .map(|part| json!({ "choices": [{ "delta": { "content": part } }] }))
        .collect();
    if let Some((name, arguments)) = &answer.call {
        let function = json!({ "name": name, "arguments": arguments.to_string() });
        events.push(json!({ "choices": [{ "delta": { "tool_calls": [
            { "index": 0, "id": "call_a", "type": "function", "function": function }
        ] } }] }));
    }
    events
        .push(json!({ "choices": [{ "delta": {}, "finish_reason": stop_reason(answer, false) }] }));
    events.push(json!({ "choices": [], "usage": { "prompt_tokens": answer.prompt, "completion_tokens": 60 } }));
    let mut text: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    text.push_str("data: [DONE]\n\n");
    text
}

fn messages_events(answer: &Answer) -> String {
    let mut events = vec![
        json!({ "type": "message_start", "message": { "usage": { "input_tokens": answer.prompt } } }),
    ];
    if let Some((name, arguments)) = &answer.call {
        let block = json!({ "type": "tool_use", "id": "t1", "name": name, "input": {} });
        let delta = json!({ "type": "input_json_delta", "partial_json": arguments.to_string() });
        events.push(json!({ "type": "content_block_start", "index": 0, "content_block": block }));
        events.push(json!({ "type": "content_block_delta", "index": 0, "delta": delta }));
    } else {
        for part in answer.text.split_inclusive(' ') {
            let delta = json!({ "type": "text_delta", "text": part });
            events.push(json!({ "type": "content_block_delta", "index": 0, "delta": delta }));
        }
    }
    let delta = json!({ "stop_reason": stop_reason(answer, true) });
    events
        .push(json!({ "type": "message_delta", "delta": delta, "usage": { "output_tokens": 60 } }));
    events.push(json!({ "type": "message_stop" }));
    events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
        .collect()
}

fn whole(answer: &Answer, anthropic: bool) -> Value {
    let reason = stop_reason(answer, anthropic);
    match (&answer.call, anthropic) {
        (Some((name, arguments)), true) => json!({ "stop_reason": reason, "content": [
            { "type": "tool_use", "id": "t1", "name": name, "input": arguments }
        ] }),
        (None, true) => {
            json!({ "stop_reason": reason, "content": [{ "type": "text", "text": answer.text }] })
        }
        (Some((name, arguments)), false) => {
            let function = json!({ "name": name, "arguments": arguments.to_string() });
            json!({ "choices": [{ "finish_reason": reason, "message": { "tool_calls": [
                { "id": "call_a", "type": "function", "function": function }
            ] } }] })
        }
        (None, false) => {
            json!({ "choices": [{ "finish_reason": reason, "message": { "content": answer.text } }] })
        }
    }
}

fn respond(out: &mut TcpStream, status: u16, kind: &str, body: &str) -> std::io::Result<()> {
    write!(
        out,
        "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    out.flush()
}
