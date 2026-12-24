//! Agenten, die je Unterhaltung eine Datei schreiben: Claude Code, Codex,
//! Gemini CLI, Kimi Code und Qwen Code.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{Draft, detail_of, same_folder, str_at, text_of};
use crate::harness::{HarnessKind, shorten};

/// Eine Zeile kann eingebettete Bilder enthalten. Größere werden übergangen.
const MAX_LINE: usize = 32 * 1024 * 1024;
/// So viele Zeilen reichen, um den ersten Auftrag zu finden.
const HEAD_LINES: usize = 400;
/// Codex sortiert nach Tagen, nicht nach Projekten. Ältere bleiben außen vor.
const MAX_CODEX_FILES: usize = 4_000;

/// Dateien, die zu `project` gehören können.
pub fn places(home: &Path, project: &Path, harness: HarnessKind) -> Vec<PathBuf> {
    match harness {
        HarnessKind::Claude => by_slug(&home.join(".claude/projects"), project)
            .iter()
            .flat_map(|dir| files_in(dir, &["jsonl"]))
            .collect(),
        HarnessKind::Qwen => by_slug(&home.join(".qwen/projects"), project)
            .iter()
            .flat_map(|dir| files_in(&dir.join("chats"), &["jsonl"]))
            .collect(),
        HarnessKind::Codex => codex_files(&home.join(".codex/sessions"), project),
        HarnessKind::Gemini => gemini_files(&home.join(".gemini/tmp"), project),
        HarnessKind::Kimi => kimi_files(&home.join(".kimi-code"), project),
        // Antigravity CLI legt Unterhaltungen in einem eigenen, nicht
        // beschriebenen Format ab.
        HarnessKind::OpenCode | HarnessKind::Antigravity => Vec::new(),
    }
}

/// Die zuletzt geänderten Dateien mit dem Zeitpunkt der Änderung.
pub fn newest(files: Vec<PathBuf>, limit: usize) -> Vec<(PathBuf, i64)> {
    let mut files: Vec<(PathBuf, i64)> = files
        .into_iter()
        .filter_map(|path| {
            let at = modified(&path)?;
            Some((path, at))
        })
        .collect();
    files.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
    files.truncate(limit);
    files
}

fn modified(path: &Path) -> Option<i64> {
    let at = fs::metadata(path).ok()?.modified().ok()?;
    Some(at.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

fn files_in(dir: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| extensions.contains(&x))
        })
        .collect()
}

fn folders_in(dir: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    folders
}

/// Der Pfad, auch ohne Verweise. Agenten legen mal den einen, mal den anderen ab.
fn spellings(project: &Path) -> Vec<String> {
    let mut all = vec![project.to_string_lossy().into_owned()];
    if let Ok(real) = dunce::canonicalize(project) {
        let real = real.to_string_lossy().into_owned();
        if !all.contains(&real) {
            all.push(real);
        }
    }
    all
}

/// Claude Code und Qwen Code benennen den Ordner nach dem Projektpfad, mit `-`
/// für alles außer Buchstaben und Ziffern. Der genaue Pfad steht in der Datei.
fn by_slug(root: &Path, project: &Path) -> Vec<PathBuf> {
    let slugs: Vec<String> = spellings(project)
        .iter()
        .map(|p| {
            p.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect()
        })
        .collect();
    folders_in(root)
        .into_iter()
        .filter(|dir| {
            let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
            slugs.iter().any(|slug| slug.eq_ignore_ascii_case(name))
        })
        .collect()
}

fn codex_files(root: &Path, project: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    'days: for year in folders_in(root).iter().rev() {
        for month in folders_in(year).iter().rev() {
            for day in folders_in(month).iter().rev() {
                let mut files = files_in(day, &["jsonl"]);
                files.sort();
                all.extend(files.into_iter().rev());
                if all.len() >= MAX_CODEX_FILES {
                    break 'days;
                }
            }
        }
    }
    all.truncate(MAX_CODEX_FILES);
    all.retain(|path| {
        let mut here = false;
        lines(path, |value| {
            here =
                str_at(value, "/payload/cwd").is_some_and(|c| same_folder(Path::new(c), project));
            false
        });
        here
    });
    all
}

fn gemini_files(root: &Path, project: &Path) -> Vec<PathBuf> {
    let hashes: Vec<String> = spellings(project)
        .iter()
        .map(|p| {
            Sha256::digest(p.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        })
        .collect();
    folders_in(root)
        .into_iter()
        .filter(|dir| {
            let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
            hashes.iter().any(|h| h == name)
                || fs::read_to_string(dir.join(".project_root"))
                    .is_ok_and(|root| same_folder(Path::new(root.trim()), project))
        })
        .flat_map(|dir| files_in(&dir.join("chats"), &["jsonl", "json"]))
        .collect()
}

fn kimi_files(root: &Path, project: &Path) -> Vec<PathBuf> {
    let sessions = root.join("sessions");
    let mut files = Vec::new();
    lines(&root.join("session_index.jsonl"), |value| {
        let here =
            str_at(value, "/workDir").is_some_and(|dir| same_folder(Path::new(dir), project));
        if let Some(dir) = str_at(value, "/sessionDir").map(PathBuf::from)
            && here
            && dir.starts_with(&sessions)
        {
            let file = dir.join("agents/main/wire.jsonl");
            if !files.contains(&file) {
                files.push(file);
            }
        }
        true
    });
    files
}

/// Gibt jede lesbare Zeile weiter, bis `each` `false` liefert.
fn lines(path: &Path, mut each: impl FnMut(&Value) -> bool) {
    let Ok(file) = fs::File::open(path) else {
        return;
    };
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.len() <= MAX_LINE
            && let Ok(value) = serde_json::from_slice::<Value>(&line)
            && !each(&value)
        {
            return;
        }
    }
}

/// Liest eine Unterhaltung. Mit `head` nur bis zum ersten Auftrag.
pub fn read(harness: HarnessKind, path: &Path, head: bool) -> Option<Draft> {
    let mut draft = Draft::default();
    if harness == HarnessKind::Gemini {
        gemini(path, &mut draft)?;
        return Some(draft);
    }
    if harness == HarnessKind::Kimi {
        // …/session_<id>/agents/main/wire.jsonl
        draft.id = path.ancestors().nth(3)?.file_name()?.to_str()?.to_string();
    }
    let mut seen = 0;
    lines(path, |value| {
        match harness {
            HarnessKind::Claude => claude(value, &mut draft),
            HarnessKind::Codex => codex(value, &mut draft),
            HarnessKind::Kimi => kimi(value, &mut draft),
            _ => qwen(value, &mut draft),
        }
        seen += 1;
        !head || (draft.title().is_none() && seen < HEAD_LINES)
    });
    Some(draft)
}

fn time(value: &Value) -> Option<i64> {
    let text = value.get("timestamp")?.as_str()?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp())
}

fn place(value: &Value, id: &str, draft: &mut Draft) {
    if draft.id.is_empty()
        && let Some(id) = str_at(value, id)
    {
        draft.id = id.to_string();
    }
    if draft.cwd.is_none() {
        draft.cwd = str_at(value, "/cwd").map(PathBuf::from);
    }
}

fn is_true(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool) == Some(true)
}

fn claude(value: &Value, draft: &mut Draft) {
    if let Some(cost) = value.get("totalCostUSD").and_then(Value::as_f64) {
        draft.cost_usd = Some(cost);
    }
    let kind = str_at(value, "/type").unwrap_or("");
    if !matches!(kind, "user" | "assistant") || is_true(value, "isSidechain") {
        return;
    }
    place(value, "/sessionId", draft);
    draft.at(time(value));
    if str_at(value, "/entrypoint").is_some_and(|e| e.starts_with("sdk")) {
        draft.headless = true;
    }
    if is_true(value, "isMeta") || is_true(value, "isCompactSummary") {
        return;
    }
    let Some(content) = value.pointer("/message/content") else {
        return;
    };
    if kind == "user" {
        for text in text_of(content) {
            draft.task(text);
        }
        for block in content.as_array().into_iter().flatten() {
            if is_true(block, "is_error") {
                draft.call_failed(str_at(block, "/tool_use_id"));
            }
        }
        return;
    }
    draft.uses(str_at(value, "/message/model"));
    for block in content.as_array().into_iter().flatten() {
        match str_at(block, "/type") {
            Some("text") => draft.text(str_at(block, "/text").unwrap_or("")),
            Some("tool_use") => draft.tool(
                str_at(block, "/id"),
                str_at(block, "/name").unwrap_or(""),
                block.get("input").map(detail_of).unwrap_or_default(),
            ),
            _ => {}
        }
    }
}

fn codex(value: &Value, draft: &mut Draft) {
    let Some(payload) = value.get("payload") else {
        return;
    };
    draft.at(time(value));
    match str_at(value, "/type") {
        Some("session_meta") if draft.id.is_empty() => {
            place(payload, "/id", draft);
            // `exec` ist der Lauf ohne Oberfläche, ein Objekt ein Unteragent.
            draft.headless = payload
                .get("source")
                .is_some_and(|s| s == "exec" || s.is_object());
        }
        Some("turn_context") => draft.uses(str_at(payload, "/model")),
        Some("response_item") => {
            let call = str_at(payload, "/call_id");
            let name = str_at(payload, "/name").unwrap_or("");
            match (str_at(payload, "/type"), str_at(payload, "/role")) {
                (Some("message"), Some("user")) => {
                    for text in payload.get("content").map(text_of).unwrap_or_default() {
                        draft.task(text);
                    }
                }
                (Some("message"), Some("assistant")) => {
                    for text in payload.get("content").map(text_of).unwrap_or_default() {
                        draft.text(text);
                    }
                }
                (Some("function_call"), _) => {
                    let detail = str_at(payload, "/arguments")
                        .and_then(|a| serde_json::from_str::<Value>(a).ok())
                        .map(|a| detail_of(&a))
                        .unwrap_or_default();
                    draft.tool(call, codex_tool(name), detail);
                }
                (Some("local_shell_call"), _) => {
                    let detail = payload.get("action").map(detail_of).unwrap_or_default();
                    draft.tool(call, "Bash", detail);
                }
                (Some("custom_tool_call"), _) => {
                    let detail = patched(str_at(payload, "/input").unwrap_or(""));
                    draft.tool(call, codex_tool(name), detail);
                }
                (Some("function_call_output"), _) => {
                    let output = str_at(payload, "/output").unwrap_or("");
                    let code = output
                        .lines()
                        .find_map(|l| l.strip_prefix("Process exited with code "));
                    if code.is_some_and(|c| c.trim() != "0") {
                        draft.call_failed(call);
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// Namen, unter denen die Oberfläche die Werkzeuge kennt.
fn codex_tool(name: &str) -> &str {
    match name {
        "exec_command" | "shell_command" | "shell" => "Bash",
        "apply_patch" => "Edit",
        other => other,
    }
}

/// Die geänderten Dateien aus einem Patch von Codex.
fn patched(input: &str) -> String {
    let files: Vec<&str> = input
        .lines()
        .filter_map(|l| l.strip_prefix("*** "))
        .filter_map(|l| l.split_once(" File: "))
        .map(|(_, file)| file.trim())
        .collect();
    shorten(&files.join(", "), 160)
}

fn qwen(value: &Value, draft: &mut Draft) {
    place(value, "/sessionId", draft);
    draft.at(time(value));
    let parts = value.pointer("/message/parts").unwrap_or(&Value::Null);
    match str_at(value, "/type") {
        Some("user") => {
            for text in text_of(parts) {
                draft.task(text);
            }
        }
        Some("assistant") => {
            draft.uses(str_at(value, "/model"));
            for text in text_of(parts) {
                draft.text(text);
            }
            for call in parts.as_array().into_iter().flatten() {
                if let Some(name) = str_at(call, "/functionCall/name") {
                    let detail = call.pointer("/functionCall/args").map(detail_of);
                    draft.tool(
                        str_at(call, "/functionCall/id"),
                        name,
                        detail.unwrap_or_default(),
                    );
                }
            }
        }
        Some("tool_result") => {
            let ok = matches!(
                str_at(value, "/toolCallResult/status"),
                None | Some("success")
            );
            if !ok {
                draft.call_failed(str_at(value, "/toolCallResult/callId"));
            }
        }
        _ => {}
    }
}

fn kimi(value: &Value, draft: &mut Draft) {
    draft.at(value
        .get("time")
        .and_then(Value::as_i64)
        .map(|ms| ms / 1000));
    match str_at(value, "/type") {
        Some("turn.prompt") if str_at(value, "/origin/kind").is_none_or(|k| k == "user") => {
            for text in value.get("input").map(text_of).unwrap_or_default() {
                draft.task(text);
            }
        }
        Some("usage.record") => draft.uses(str_at(value, "/model")),
        Some("context.append_loop_event") => {
            let call = str_at(value, "/event/toolCallId");
            match str_at(value, "/event/type") {
                Some("content.part") if str_at(value, "/event/part/type") == Some("text") => {
                    draft.text(str_at(value, "/event/part/text").unwrap_or(""));
                }
                Some("tool.call") => {
                    let detail = value.pointer("/event/args").map(detail_of);
                    draft.tool(
                        call,
                        str_at(value, "/event/name").unwrap_or(""),
                        detail.unwrap_or_default(),
                    );
                }
                Some("tool.result")
                    if value.pointer("/event/result/isError") == Some(&Value::Bool(true)) =>
                {
                    draft.call_failed(call);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// Gemini schreibt eine Nachricht bei jeder Änderung neu, mit derselben ID. Es
/// gilt die letzte Fassung an der ersten Stelle. Ältere Versionen legen alles in
/// einem JSON-Objekt ab.
fn gemini(path: &Path, draft: &mut Draft) -> Option<()> {
    let mut messages: Vec<Value> = Vec::new();
    let mut head: Option<Value> = None;
    let mut take = |value: &Value| {
        let id = str_at(value, "/id");
        if let Some(target) = str_at(value, "/$rewindTo") {
            if let Some(at) = messages
                .iter()
                .position(|m| str_at(m, "/id") == Some(target))
            {
                messages.truncate(at);
            }
        } else if id.is_none() {
            if head.is_none() && value.get("sessionId").is_some() {
                head = Some(value.clone());
            }
        } else if let Some(old) = messages.iter_mut().find(|m| str_at(m, "/id") == id) {
            *old = value.clone();
        } else {
            messages.push(value.clone());
        }
    };
    if path.extension().is_some_and(|x| x == "json") {
        let whole: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        for message in whole.get("messages")?.as_array()? {
            take(message);
        }
        take(
            &serde_json::json!({ "sessionId": whole.get("sessionId"), "kind": whole.get("kind") }),
        );
    } else {
        lines(path, |value| {
            take(value);
            true
        });
    }
    let head = head?;
    draft.id = str_at(&head, "/sessionId")?.to_string();
    draft.headless = str_at(&head, "/kind").is_some_and(|k| k != "main");
    for message in &messages {
        draft.at(time(message));
        let content = message.get("content").map(text_of).unwrap_or_default();
        match str_at(message, "/type") {
            Some("user") => content.iter().for_each(|t| draft.task(t)),
            Some("gemini") => {
                draft.uses(str_at(message, "/model"));
                content.iter().for_each(|t| draft.text(t));
                let calls = message.get("toolCalls").and_then(Value::as_array);
                for call in calls.into_iter().flatten() {
                    let id = str_at(call, "/id");
                    draft.tool(
                        id,
                        str_at(call, "/name").unwrap_or(""),
                        call.get("args").map(detail_of).unwrap_or_default(),
                    );
                    if str_at(call, "/status") == Some("error") {
                        draft.call_failed(id);
                    }
                }
            }
            _ => {}
        }
    }
    Some(())
}
