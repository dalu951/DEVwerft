//! Übersetzt eine kleine Unterhaltung in die beiden APIs (Chat Completions und
//! Messages) und liest ihre gestreamten Antworten.

use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

use super::client::TalkError;
use crate::models::profile::ApiKind;

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// Der eine Pflichtwert, immer ein Text.
    pub argument: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub id: String,
    pub name: String,
    /// JSON, wie es ankam.
    pub arguments: String,
}

pub enum Message {
    User(String),
    /// Ein PNG und die Frage dazu.
    Picture {
        png: &'static [u8],
        question: &'static str,
    },
    Assistant {
        text: String,
        calls: Vec<Call>,
    },
    /// Ergebnisse von Werkzeugen: Kennung des Aufrufs und Text.
    Results(Vec<(String, String)>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    /// Nachdenken, das manche Modelle getrennt schicken.
    pub reasoning: String,
    pub calls: Vec<Call>,
    /// Der Server hat Ereignisse geschickt statt einer Antwort am Stück.
    pub streamed: bool,
    /// Zahl der Teile mit Inhalt.
    pub parts: u32,
    pub first: Duration,
    pub total: Duration,
    pub prompt_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    /// Am Ausgabelimit abgeschnitten.
    pub cut_off: bool,
}

pub fn path(api: ApiKind) -> &'static str {
    match api {
        ApiKind::OpenAi => "/chat/completions",
        ApiKind::Anthropic => "/v1/messages",
    }
}

pub fn body(
    api: ApiKind,
    model: &str,
    messages: &[Message],
    tools: &[Tool],
    max_tokens: u32,
) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": max_tokens,
        "stream": true,
        "messages": messages.iter().flat_map(|m| message(api, m)).collect::<Vec<_>>(),
    });
    if api == ApiKind::OpenAi {
        body["stream_options"] = json!({ "include_usage": true });
    }
    if !tools.is_empty() {
        body["tools"] = tools.iter().map(|t| tool(api, t)).collect();
    }
    body
}

fn tool(api: ApiKind, tool: &Tool) -> Value {
    let schema = json!({
        "type": "object",
        "properties": { tool.argument: { "type": "string" } },
        "required": [tool.argument],
    });
    match api {
        ApiKind::OpenAi => json!({
            "type": "function",
            "function": { "name": tool.name, "description": tool.description, "parameters": schema },
        }),
        ApiKind::Anthropic => json!({
            "name": tool.name, "description": tool.description, "input_schema": schema,
        }),
    }
}

fn message(api: ApiKind, message: &Message) -> Vec<Value> {
    match (api, message) {
        (_, Message::User(text)) => vec![json!({ "role": "user", "content": text })],
        (_, Message::Picture { png, question }) => {
            let data = BASE64.encode(png);
            let image = match api {
                ApiKind::OpenAi => json!({
                    "type": "image_url",
                    "image_url": { "url": format!("data:image/png;base64,{data}") },
                }),
                ApiKind::Anthropic => json!({
                    "type": "image",
                    "source": { "type": "base64", "media_type": "image/png", "data": data },
                }),
            };
            let text = json!({ "type": "text", "text": question });
            vec![json!({ "role": "user", "content": [image, text] })]
        }
        (ApiKind::OpenAi, Message::Assistant { text, calls }) => {
            let calls: Vec<_> = calls
                .iter()
                .map(|c| {
                    json!({
                        "id": c.id,
                        "type": "function",
                        "function": { "name": c.name, "arguments": c.arguments },
                    })
                })
                .collect();
            vec![json!({ "role": "assistant", "content": text, "tool_calls": calls })]
        }
        (ApiKind::OpenAi, Message::Results(results)) => results
            .iter()
            .map(|(id, text)| json!({ "role": "tool", "tool_call_id": id, "content": text }))
            .collect(),
        (ApiKind::Anthropic, Message::Assistant { text, calls }) => {
            let mut content = Vec::new();
            if !text.is_empty() {
                content.push(json!({ "type": "text", "text": text }));
            }
            content.extend(calls.iter().map(|c| {
                let input: Value = serde_json::from_str(&c.arguments).unwrap_or_else(|_| json!({}));
                json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": input })
            }));
            vec![json!({ "role": "assistant", "content": content })]
        }
        (ApiKind::Anthropic, Message::Results(results)) => {
            let content: Vec<_> = results
                .iter()
                .map(|(id, text)| json!({ "type": "tool_result", "tool_use_id": id, "content": text }))
                .collect();
            vec![json!({ "role": "user", "content": content })]
        }
    }
}

/// Setzt eine Antwort Zeile für Zeile zusammen.
pub struct Collector {
    api: ApiKind,
    sent: Instant,
    reply: Reply,
    /// Aufrufe mit der Nummer, unter der ihre Teile ankommen.
    open: Vec<(u64, Call)>,
    /// Alles, was kein Ereignis ist: vielleicht eine Antwort am Stück.
    plain: String,
    error: bool,
}

impl Collector {
    pub fn new(api: ApiKind, sent: Instant) -> Self {
        Self {
            api,
            sent,
            reply: Reply::default(),
            open: Vec::new(),
            plain: String::new(),
            error: false,
        }
    }

    /// `true`: Die Antwort ist zu Ende, auch wenn die Verbindung offen bleibt.
    pub fn line(&mut self, line: &str) -> bool {
        let line = line.trim_end_matches(['\r', '\n']);
        let Some(data) = line.strip_prefix("data:") else {
            if !line.starts_with("event:") && !line.starts_with(':') {
                self.plain.push_str(line);
                self.plain.push('\n');
            }
            return false;
        };
        let data = data.trim();
        if data == "[DONE]" {
            return true;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return false;
        };
        self.reply.streamed = true;
        if event.get("error").is_some_and(|e| !e.is_null()) || event["type"] == "error" {
            self.error = true;
            return true;
        }
        match self.api {
            ApiKind::OpenAi => {
                self.usage(&event["usage"]);
                let choice = &event["choices"][0];
                self.openai(&choice["delta"]);
                self.end(&choice["finish_reason"]);
                false
            }
            ApiKind::Anthropic => self.anthropic(&event),
        }
    }

    pub fn finish(mut self) -> Result<Reply, TalkError> {
        if !self.reply.streamed
            && let Ok(whole) = serde_json::from_str::<Value>(self.plain.trim())
        {
            self.whole(&whole);
        }
        if self.error {
            // Fehler mitten im Strom kommen mit Status 200.
            return Err(TalkError::Status(400));
        }
        self.reply.total = self.sent.elapsed();
        self.reply.calls = self.open.into_iter().map(|(_, call)| call).collect();
        Ok(self.reply)
    }

    fn whole(&mut self, whole: &Value) {
        self.usage(&whole["usage"]);
        match self.api {
            ApiKind::OpenAi => {
                let choice = &whole["choices"][0];
                self.openai(&choice["message"]);
                self.end(&choice["finish_reason"]);
            }
            ApiKind::Anthropic => {
                for (index, block) in whole["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    self.block(index as u64, block);
                }
                self.end(&whole["stop_reason"]);
            }
        }
        self.error |= whole.get("error").is_some_and(|e| !e.is_null());
    }

    fn openai(&mut self, delta: &Value) {
        self.text(&delta["content"]);
        self.reasoning(&delta["reasoning_content"]);
        self.reasoning(&delta["reasoning"]);
        for (position, part) in delta["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let index = part["index"].as_u64().unwrap_or(position as u64);
            let function = &part["function"];
            let arguments = match &function["arguments"] {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            let call = self.call(index);
            if let Some(id) = part["id"].as_str().filter(|id| !id.is_empty()) {
                call.id = id.to_string();
            }
            if let Some(name) = function["name"].as_str() {
                call.name.push_str(name);
            }
            call.arguments.push_str(&arguments);
            self.part();
        }
    }

    fn anthropic(&mut self, event: &Value) -> bool {
        let index = event["index"].as_u64().unwrap_or_default();
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => self.usage(&event["message"]["usage"]),
            "content_block_start" => self.block(index, &event["content_block"]),
            "content_block_delta" => {
                let delta = &event["delta"];
                self.text(&delta["text"]);
                self.reasoning(&delta["thinking"]);
                if let Some(json) = delta["partial_json"].as_str() {
                    self.call(index).arguments.push_str(json);
                    self.part();
                }
            }
            "message_delta" => {
                self.usage(&event["usage"]);
                self.end(&event["delta"]["stop_reason"]);
            }
            "message_stop" => return true,
            _ => {}
        }
        false
    }

    fn block(&mut self, index: u64, block: &Value) {
        self.text(&block["text"]);
        self.reasoning(&block["thinking"]);
        if block["type"] == "tool_use" {
            let call = self.call(index);
            call.id = block["id"].as_str().unwrap_or_default().to_string();
            call.name = block["name"].as_str().unwrap_or_default().to_string();
            // Im Strom steht hier ein leeres Objekt, der Inhalt folgt in Teilen.
            if block["input"].as_object().is_some_and(|o| !o.is_empty()) {
                call.arguments = block["input"].to_string();
            }
            self.part();
        }
    }

    fn call(&mut self, index: u64) -> &mut Call {
        let position = self
            .open
            .iter()
            .position(|(i, _)| *i == index)
            .unwrap_or_else(|| {
                let call = Call {
                    id: format!("call_{index}"),
                    name: String::new(),
                    arguments: String::new(),
                };
                self.open.push((index, call));
                self.open.len() - 1
            });
        &mut self.open[position].1
    }

    fn text(&mut self, value: &Value) {
        if let Some(text) = value.as_str().filter(|t| !t.is_empty()) {
            self.reply.text.push_str(text);
            self.part();
        }
    }

    fn reasoning(&mut self, value: &Value) {
        if let Some(text) = value.as_str().filter(|t| !t.is_empty()) {
            self.reply.reasoning.push_str(text);
            self.part();
        }
    }

    fn part(&mut self) {
        if self.reply.parts == 0 {
            self.reply.first = self.sent.elapsed();
        }
        self.reply.parts += 1;
    }

    fn usage(&mut self, usage: &Value) {
        let number = |name: &str| usage[name].as_u64();
        let (prompt, output) = match self.api {
            ApiKind::OpenAi => (number("prompt_tokens"), number("completion_tokens")),
            ApiKind::Anthropic => (
                // Aus dem Zwischenspeicher gelesene Tokens zählt die API getrennt.
                number("input_tokens").map(|n| {
                    n + number("cache_read_input_tokens").unwrap_or_default()
                        + number("cache_creation_input_tokens").unwrap_or_default()
                }),
                number("output_tokens"),
            ),
        };
        self.reply.prompt_tokens = prompt.filter(|n| *n > 0).or(self.reply.prompt_tokens);
        self.reply.output_tokens = output.filter(|n| *n > 0).or(self.reply.output_tokens);
    }

    fn end(&mut self, reason: &Value) {
        self.reply.cut_off |= matches!(reason.as_str(), Some("length" | "max_tokens"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(api: ApiKind, lines: &[&str]) -> Result<Reply, TalkError> {
        let mut collector = Collector::new(api, Instant::now());
        for line in lines {
            if collector.line(line) {
                break;
            }
        }
        collector.finish()
    }

    #[test]
    fn setzt_werkzeugaufruf_aus_teilen_zusammen() {
        let reply = collect(
            ApiKind::OpenAi,
            &[
                r#"data: {"choices":[{"delta":{"reasoning_content":"hm"}}]}"#,
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"Read","arguments":"{\"file"}}]}}]}"#,
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"_path\":\"x\"}"}}]},"finish_reason":"tool_calls"}]}"#,
                r#"data: {"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":3}}"#,
                "data: [DONE]",
            ],
        )
        .unwrap();
        assert_eq!(reply.calls.len(), 1);
        assert_eq!(reply.calls[0].name, "Read");
        assert_eq!(reply.calls[0].arguments, r#"{"file_path":"x"}"#);
        assert_eq!(
            (reply.prompt_tokens, reply.output_tokens),
            (Some(12), Some(3))
        );
        assert_eq!(reply.reasoning, "hm");
        assert!(reply.streamed && !reply.cut_off);
    }

    #[test]
    fn liest_messages_mit_nachdenken_und_abbruch() {
        let reply = collect(
            ApiKind::Anthropic,
            &[
                "event: message_start",
                r#"data: {"type":"message_start","message":{"usage":{"input_tokens":5,"cache_read_input_tokens":7}}}"#,
                r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
                r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
                r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t","name":"Bash","input":{}}}"#,
                r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"ls\"}"}}"#,
                r#"data: {"type":"message_delta","delta":{"stop_reason":"max_tokens"},"usage":{"output_tokens":9}}"#,
                r#"data: {"type":"message_stop"}"#,
            ],
        )
        .unwrap();
        assert_eq!(reply.calls[0].name, "Bash");
        assert_eq!(reply.calls[0].arguments, r#"{"command":"ls"}"#);
        assert_eq!(
            (reply.prompt_tokens, reply.output_tokens),
            (Some(12), Some(9))
        );
        assert!(reply.cut_off);
    }

    #[test]
    fn antwort_am_stueck_ist_kein_strom() {
        for (api, text) in [
            (
                ApiKind::OpenAi,
                r#"{"choices":[{"message":{"content":"hi"},"finish_reason":"stop"}]}"#,
            ),
            (
                ApiKind::Anthropic,
                r#"{"content":[{"type":"text","text":"hi"}],"stop_reason":"end_turn"}"#,
            ),
        ] {
            let reply = collect(api, &[text]).unwrap();
            assert_eq!(reply.text, "hi");
            assert!(!reply.streamed);
        }
    }

    #[test]
    fn fehler_im_strom_gilt_als_abgelehnt() {
        assert_eq!(
            collect(
                ApiKind::OpenAi,
                &[r#"data: {"error":{"message":"zu lang"}}"#]
            ),
            Err(TalkError::Status(400))
        );
    }
}
