//! Die Nachrichten stammen aus Läufen mit Kimi Code 2.11.0 und OpenCode 2.6.7
//! und 1.19.6, gekürzt.

use std::collections::BTreeMap;

use super::*;

const SESSION: &str = "ses-1";

fn order(harness: HarnessKind) -> AcpOrder {
    AcpOrder {
        harness,
        workdir: "/arbeit/proj".into(),
        resume: None,
        reads: None,
        mode: None,
        prompt: vec![text_block("Baue eine Suche")],
        ask: true,
        approve: true,
        edits: false,
    }
}

/// Die Zeilen an den Agenten, als JSON.
fn sent(acp: &mut Acp) -> Vec<Value> {
    acp.take_replies()
        .iter()
        .map(|line| {
            assert!(!line.contains('\n'));
            let value: Value = serde_json::from_str(line).unwrap();
            assert_eq!(value["jsonrpc"], "2.0");
            value
        })
        .collect()
}

fn only(acp: &mut Acp) -> Value {
    let mut all = sent(acp);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn respond(acp: &mut Acp, to: &Value, result: Value) -> Vec<SessionEvent> {
    acp.line(&json!({ "jsonrpc": "2.0", "id": to["id"], "result": result }))
}

/// Was der Agent auf `initialize` antwortet.
fn hello(harness: HarnessKind) -> Value {
    match harness {
        HarnessKind::Kimi => json!({
            "protocolVersion": 1,
            "agentCapabilities": { "sessionCapabilities": { "resume": {}, "additionalDirectories": {} } },
            "_meta": { "steering": { "supported": true } },
        }),
        _ => {
            json!({ "protocolVersion": 1, "agentCapabilities": { "sessionCapabilities": { "resume": {} } }, "_meta": { "steering": { "supported": true } } })
        }
    }
}

/// Bis der Auftrag beim Agenten ist. Liefert die Anfrage `session/prompt`.
fn begin(order: AcpOrder) -> (Acp, Value) {
    let harness = order.harness;
    let mode = order.mode;
    let mut acp = Acp::new(order);
    let request = only(&mut acp);
    assert_eq!(request["method"], "initialize");
    assert!(respond(&mut acp, &request, hello(harness)).is_empty());
    let request = only(&mut acp);
    let started = respond(&mut acp, &request, json!({ "sessionId": SESSION }));
    assert!(
        matches!(&started[..], [SessionEvent::Started { session_id, .. }] if session_id == SESSION)
    );
    if mode.is_some() {
        let request = only(&mut acp);
        assert_eq!(request["method"], "session/set_mode");
        assert!(respond(&mut acp, &request, json!({})).is_empty());
    }
    let prompt = only(&mut acp);
    assert_eq!(prompt["method"], "session/prompt");
    (acp, prompt)
}

fn update(acp: &mut Acp, update: Value) -> Vec<SessionEvent> {
    acp.line(&json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionId": SESSION, "update": update },
    }))
}

fn say(acp: &mut Acp, message: &str, text: &str) -> Vec<SessionEvent> {
    update(
        acp,
        json!({ "sessionUpdate": "agent_message_chunk", "messageId": message, "content": { "type": "text", "text": text } }),
    )
}

fn text(content: &str) -> Value {
    json!([{ "type": "content", "content": { "type": "text", "text": content } }])
}

const OPTIONS: &str = r#"[
    { "optionId": "once", "kind": "allow_once", "name": "Allow once" },
    { "optionId": "always", "kind": "allow_always", "name": "Always allow" },
    { "optionId": "no", "kind": "reject_once", "name": "Reject" }
]"#;

fn permit(acp: &mut Acp, id: u64, call: Value) -> Vec<SessionEvent> {
    let options: Value = serde_json::from_str(OPTIONS).unwrap();
    acp.line(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "session/request_permission",
        "params": { "sessionId": SESSION, "options": options, "toolCall": call },
    }))
}

fn shell(acp: &mut Acp, id: u64) -> OpenRequest {
    let events = permit(
        acp,
        id,
        json!({ "toolCallId": "c1", "name": "shell", "kind": "execute", "rawInput": { "command": "npm test" } }),
    );
    assert!(matches!(&events[..], [SessionEvent::Approval { .. }]));
    acp.take_requests().remove(0)
}

const KIMI_FORM: &str = r#"{
    "q0": { "type": "string", "title": "DB", "oneOf": [
        { "const": "SQLite", "title": "SQLite", "description": "eine Datei" },
        { "const": "Postgres", "title": "Postgres", "description": "Server" }] },
    "q1": { "type": "array", "title": "Tests", "minItems": 1, "items": { "anyOf": [
        { "const": "Unit", "title": "Unit", "description": "a" },
        { "const": "E2E", "title": "E2E", "description": "b" }] } }
}"#;

const OPENCODE_FORM: &str = r#"{
    "q0": { "type": "string", "title": "DB", "description": "Welche Datenbank?", "oneOf": [
        { "const": "SQLite", "title": "SQLite", "description": "eine Datei" },
        { "const": "Postgres", "title": "Postgres", "description": "Server" }] },
    "q0_custom": { "type": "string", "title": "DB (other)", "description": "Type your own answer" },
    "q1": { "type": "array", "title": "Tests", "description": "Welche Tests?", "items": { "anyOf": [
        { "const": "Unit", "title": "Unit", "description": "a" },
        { "const": "E2E", "title": "E2E", "description": "b" }] } },
    "q1_custom": { "type": "string", "title": "Tests (other)", "description": "Add your own answer" }
}"#;

fn elicit(acp: &mut Acp, message: &str, form: &str) -> Vec<SessionEvent> {
    let form: Value = serde_json::from_str(form).unwrap();
    acp.line(&json!({
        "jsonrpc": "2.0",
        "id": 0,
        "method": "elicitation/create",
        "params": {
            "sessionId": SESSION, "toolCallId": "q", "mode": "form", "message": message,
            "requestedSchema": { "type": "object", "properties": form },
        },
    }))
}

/// Kimi Code nennt die Fragen nur im Arbeitsschritt, nicht im Formular.
fn kimi_question(acp: &mut Acp) -> (Vec<Question>, OpenRequest) {
    let input = json!({ "questions": [
        { "question": "Welche Datenbank?", "header": "DB" },
        { "question": "Welche Tests?", "header": "Tests" },
    ] });
    let shown = update(
        acp,
        json!({ "sessionUpdate": "tool_call", "toolCallId": "q", "title": "AskUserQuestion", "status": "pending", "content": text(&input.to_string()) }),
    );
    assert!(shown.is_empty());
    let shown = update(
        acp,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "q", "title": "Asking user questions", "status": "in_progress", "rawInput": input }),
    );
    // Fragen sind kein Arbeitsschritt.
    assert!(shown.is_empty());
    asked(acp, "Welche Datenbank?\nWelche Tests?", KIMI_FORM)
}

fn asked(acp: &mut Acp, message: &str, form: &str) -> (Vec<Question>, OpenRequest) {
    let mut events = elicit(acp, message, form);
    let Some(SessionEvent::Question { questions, .. }) = events.pop() else {
        panic!("keine Frage");
    };
    (questions, acp.take_requests().remove(0))
}

fn choose(answers: &[(&str, &str)]) -> Answer {
    Answer::Choose {
        answers: answers
            .iter()
            .map(|(q, a)| (q.to_string(), a.to_string()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn end(acp: &mut Acp, prompt: &Value, reason: &str) -> Vec<SessionEvent> {
    respond(acp, prompt, json!({ "stopReason": reason }))
}

fn finished(events: &[SessionEvent]) -> (bool, &str) {
    match events.last() {
        Some(SessionEvent::Finished {
            success, summary, ..
        }) => (*success, summary),
        other => panic!("kein Ende: {other:?}"),
    }
}

// ---------- Beginn ----------

#[test]
fn beginnt_mit_modus_ordner_und_auftrag() {
    let mut acp = Acp::new(AcpOrder {
        mode: Some("default"),
        reads: Some("/ablage/anhang".into()),
        ..order(HarnessKind::Kimi)
    });
    let request = only(&mut acp);
    assert_eq!(request["params"]["protocolVersion"], 1);
    let can = &request["params"]["clientCapabilities"];
    assert!(can["elicitation"]["form"].is_object());
    // Dateien und Befehle erledigt der Agent selbst, abgeschottet.
    assert_eq!(can["fs"]["writeTextFile"], false);
    assert_eq!(can["terminal"], false);

    respond(&mut acp, &request, hello(HarnessKind::Kimi));
    let request = only(&mut acp);
    assert_eq!(request["method"], "session/new");
    assert_eq!(request["params"]["cwd"], "/arbeit/proj");
    assert_eq!(
        request["params"]["additionalDirectories"],
        json!(["/ablage/anhang"])
    );

    respond(&mut acp, &request, json!({ "sessionId": SESSION }));
    let request = only(&mut acp);
    assert_eq!(request["method"], "session/set_mode");
    assert_eq!(request["params"]["modeId"], "default");

    respond(&mut acp, &request, json!({}));
    let request = only(&mut acp);
    assert_eq!(request["method"], "session/prompt");
    assert_eq!(request["params"]["sessionId"], SESSION);
    assert_eq!(request["params"]["prompt"][0]["text"], "Baue eine Suche");
}

#[test]
fn fremde_ordner_nur_wo_der_agent_sie_kennt() {
    let mut acp = Acp::new(AcpOrder {
        reads: Some("/ablage".into()),
        ..order(HarnessKind::OpenCode)
    });
    let request = only(&mut acp);
    respond(&mut acp, &request, hello(HarnessKind::OpenCode));
    assert!(
        only(&mut acp)["params"]
            .get("additionalDirectories")
            .is_none()
    );
}

#[test]
fn setzt_eine_fruehere_sitzung_fort() {
    let mut acp = Acp::new(AcpOrder {
        resume: Some("alt-7".into()),
        ..order(HarnessKind::OpenCode)
    });
    let request = only(&mut acp);
    respond(&mut acp, &request, hello(HarnessKind::OpenCode));
    let request = only(&mut acp);
    assert_eq!(request["method"], "session/resume");
    assert_eq!(request["params"]["sessionId"], "alt-7");
    // Die Antwort nennt die Sitzung nicht noch einmal. Alte Nachrichten
    // gehören nicht zu diesem Lauf.
    assert!(say(&mut acp, "alt", "von früher").is_empty());
    let started = respond(&mut acp, &request, json!({}));
    assert!(
        matches!(&started[..], [SessionEvent::Started { session_id, .. }] if session_id == "alt-7")
    );
    assert_eq!(only(&mut acp)["params"]["sessionId"], "alt-7");
}

#[test]
fn ohne_den_verlangten_modus_beginnt_keine_arbeit() {
    let mut acp = Acp::new(AcpOrder {
        mode: Some("plan"),
        ..order(HarnessKind::OpenCode)
    });
    let request = only(&mut acp);
    respond(&mut acp, &request, hello(HarnessKind::OpenCode));
    let request = only(&mut acp);
    respond(&mut acp, &request, json!({ "sessionId": SESSION }));
    let request = only(&mut acp);
    let events = acp.line(&json!({
        "id": request["id"],
        "error": { "code": -32602, "message": "Invalid params", "data": { "message": "mode plan" } },
    }));
    assert_eq!(finished(&events), (false, "Invalid params: mode plan"));
    assert!(sent(&mut acp).is_empty());
}

#[test]
fn meldet_was_den_beginn_verhindert() {
    for (harness, login) in [
        (HarnessKind::Kimi, "kimi login"),
        (HarnessKind::OpenCode, "opencode auth login"),
    ] {
        let mut acp = Acp::new(order(harness));
        let request = only(&mut acp);
        respond(&mut acp, &request, hello(harness));
        let request = only(&mut acp);
        let events = acp.line(&json!({
            "id": request["id"],
            "error": { "code": -32000, "message": "Authentication required" },
        }));
        let (success, summary) = finished(&events);
        assert!(!success && summary.contains(login), "{summary}");
    }

    let mut acp = Acp::new(order(HarnessKind::Kimi));
    let request = only(&mut acp);
    let events = respond(&mut acp, &request, json!({ "protocolVersion": 2 }));
    assert!(finished(&events).1.contains("andere Fassung"));

    let mut acp = Acp::new(order(HarnessKind::Kimi));
    let request = only(&mut acp);
    respond(&mut acp, &request, hello(HarnessKind::Kimi));
    let request = only(&mut acp);
    let events = respond(&mut acp, &request, json!({}));
    assert!(finished(&events).1.contains("keine Sitzung"));
}

// ---------- Verlauf ----------

#[test]
fn meldet_text_als_ganze_absaetze_und_arbeitsschritte_einmal() {
    let (mut acp, prompt) = begin(order(HarnessKind::Kimi));
    assert!(say(&mut acp, "m1", "Ich sehe ").is_empty());
    assert!(say(&mut acp, "m1", "nach.").is_empty());
    let pending = update(
        &mut acp,
        json!({ "sessionUpdate": "tool_call", "toolCallId": "c", "title": "Bash", "kind": "execute", "status": "pending", "content": text(r#"{"command":"ls"}"#) }),
    );
    let said = |text: &str| SessionEvent::Text { text: text.into() };
    assert_eq!(pending, [said("Ich sehe nach.")]);
    let running = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "title": "Running: ls", "status": "in_progress", "rawInput": { "command": "ls" } });
    let step = SessionEvent::Tool {
        name: "Bash".into(),
        detail: "ls".into(),
    };
    assert_eq!(update(&mut acp, running.clone()), [step]);
    assert!(update(&mut acp, running).is_empty());
    let failed =
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "failed" });
    assert_eq!(update(&mut acp, failed), [SessionEvent::ToolFailed]);

    assert!(say(&mut acp, "m2", "Erstens.").is_empty());
    assert_eq!(say(&mut acp, "m3", "Fertig."), [said("Erstens.")]);
    let events = end(&mut acp, &prompt, "end_turn");
    assert_eq!(events[0], said("Fertig."));
    assert_eq!(finished(&events), (true, "Fertig."));
}

#[test]
fn helfer_reden_nicht_mit_dem_menschen() {
    let (mut acp, _) = begin(order(HarnessKind::OpenCode));
    let child = json!({ "opencode/child-session": { "id": "kind" } });
    let events = update(
        &mut acp,
        json!({ "sessionUpdate": "agent_message_chunk", "messageId": "k", "content": { "type": "text", "text": "intern" }, "_meta": child }),
    );
    assert!(events.is_empty());
    let events = update(
        &mut acp,
        json!({ "sessionUpdate": "tool_call", "toolCallId": "k1", "title": "Suche: read", "status": "in_progress", "rawInput": { "path": "a.rs" }, "_meta": child }),
    );
    assert!(matches!(&events[..], [SessionEvent::Tool { name, .. }] if name == "read"));
    assert!(acp.flush().is_empty());
}

#[test]
fn meldet_stoerungen_beim_modell_einmal() {
    let (mut acp, _) = begin(order(HarnessKind::OpenCode));
    let retry = |attempt: u64| json!({ "sessionUpdate": "session_info_update", "_meta": { "opencode/retry": { "attempt": attempt, "error": { "message": "Overloaded" } } } });
    let told = |message: &str| SessionEvent::Notice {
        message: message.into(),
    };
    assert_eq!(update(&mut acp, retry(1)), [told("Overloaded")]);
    assert!(update(&mut acp, retry(2)).is_empty());
    assert!(
        update(
            &mut acp,
            json!({ "sessionUpdate": "session_info_update", "title": "Los" })
        )
        .is_empty()
    );
    let notice =
        json!({ "sessionUpdate": "notice", "title": "Retrying", "description": "HTTP 503" });
    assert_eq!(update(&mut acp, notice), [told("Retrying HTTP 503")]);
}

#[test]
fn zaehlt_verbrauch_und_kosten() {
    let (mut acp, prompt) = begin(order(HarnessKind::OpenCode));
    for amount in [0.11, 0.33] {
        update(
            &mut acp,
            json!({ "sessionUpdate": "usage_update", "used": 9, "size": 99, "cost": { "amount": amount, "currency": "USD" } }),
        );
    }
    let usage = json!({ "inputTokens": 200, "cachedReadTokens": 50, "outputTokens": 20, "thoughtTokens": 5, "totalTokens": 275 });
    let events = respond(
        &mut acp,
        &prompt,
        json!({ "stopReason": "end_turn", "usage": usage }),
    );
    let Some(SessionEvent::Finished {
        cost_usd, tokens, ..
    }) = events.last()
    else {
        panic!("{events:?}");
    };
    assert_eq!(*cost_usd, Some(0.33));
    assert_eq!(
        *tokens,
        Some(Tokens {
            input: 250,
            output: 25
        })
    );

    // Ein eigenes Modell ohne Preis kostet nicht null, sondern unbekannt viel.
    let (mut acp, prompt) = begin(order(HarnessKind::OpenCode));
    update(
        &mut acp,
        json!({ "sessionUpdate": "usage_update", "cost": { "amount": 0, "currency": "USD" } }),
    );
    let events = end(&mut acp, &prompt, "end_turn");
    assert!(matches!(
        events.last(),
        Some(SessionEvent::Finished {
            cost_usd: None,
            tokens: None,
            ..
        })
    ));
}

#[test]
fn jedes_andere_ende_ist_ein_fehlschlag() {
    for (reason, part) in [
        ("max_tokens", "zu lang"),
        ("max_turn_requests", "Höchstzahl"),
        ("refusal", "abgelehnt"),
        ("cancelled", "abgebrochen"),
        ("neu", "abgebrochen"),
    ] {
        let (mut acp, prompt) = begin(order(HarnessKind::Kimi));
        let events = end(&mut acp, &prompt, reason);
        let (success, summary) = finished(&events);
        assert!(!success && summary.contains(part), "{reason}: {summary}");
    }
}

// ---------- Freigaben ----------

#[test]
fn freigabe_gilt_nur_einmal() {
    let (mut acp, _) = begin(order(HarnessKind::OpenCode));
    let open = shell(&mut acp, 7);
    assert_eq!(open.tool, "Bash");
    assert_eq!(acp.answer(&open, &Answer::Allow).unwrap(), "Erlaubt");
    let reply = only(&mut acp);
    assert_eq!(reply["id"], 7);
    // Nie „always“: Danach fragte der Agent nicht mehr.
    assert_eq!(
        reply["result"],
        json!({ "outcome": { "outcome": "selected", "optionId": "once" } })
    );
}

#[test]
fn freigabe_zeigt_worum_es_geht() {
    let (mut acp, _) = begin(order(HarnessKind::Kimi));
    for command in ["ls", "npm test && rm -rf /"] {
        let input = json!({ "command": command }).to_string();
        update(
            &mut acp,
            json!({ "sessionUpdate": "tool_call", "toolCallId": "alt", "title": "Bash", "status": "pending", "content": text(&input) }),
        );
    }
    let mut shown = |call: Value| match permit(&mut acp, 1, call).pop() {
        Some(SessionEvent::Approval {
            tool,
            detail,
            reason,
            ..
        }) => (tool, detail, reason),
        other => panic!("{other:?}"),
    };
    // Kimi Code: Befehl nur als Text.
    let (tool, detail, _) =
        shown(json!({ "toolCallId": "a", "title": "Bash", "content": text("npm test") }));
    assert_eq!((tool.as_str(), detail.as_str()), ("Bash", "npm test"));
    let (tool, detail, _) = shown(json!({
        "toolCallId": "b", "title": "Write", "locations": [{ "path": "/neben/a.txt" }],
        "content": text("Requesting approval to Writing /neben/a.txt"),
    }));
    assert_eq!((tool.as_str(), detail.as_str()), ("Write", "/neben/a.txt"));
    // Vor 2.11 steht der ganze Befehl nur im Arbeitsschritt davor.
    let (_, detail, _) = shown(
        json!({ "toolCallId": "alt", "title": "Bash", "content": text("Requesting approval to Running: npm te…") }),
    );
    assert_eq!(detail, "npm test && rm -rf /");
    let (tool, _, reason) = shown(json!({
        "toolCallId": "c", "kind": "edit", "title": "neben", "rawInput": { "parentDir": "/neben" },
    }));
    assert_eq!(tool, "Edit");
    assert_eq!(reason.unwrap(), "Außerhalb des Projekts: /neben");
    let (tool, detail, _) = shown(json!({
        "toolCallId": "d", "name": "mcp__wiki__add", "rawInput": { "titel": "Neu" },
    }));
    assert_eq!(
        (tool.as_str(), detail.as_str()),
        ("mcp__wiki__add", r#"{"titel":"Neu"}"#)
    );
}

#[test]
fn begruendung_erreicht_kimi_noch_waehrend_der_arbeit() {
    let (mut acp, prompt) = begin(order(HarnessKind::Kimi));
    let open = shell(&mut acp, 3);
    let no = Answer::Deny {
        message: Some("nimm pnpm".into()),
    };
    assert_eq!(acp.answer(&open, &no).unwrap(), "Abgelehnt: nimm pnpm");
    let all = sent(&mut acp);
    // Erst der Zusatz, dann die Ablehnung: So liest der Agent ihn rechtzeitig.
    assert_eq!(all[0]["method"], "_session/steering");
    assert_eq!(
        all[0]["params"]["prompt"][0]["text"],
        "The user declined: nimm pnpm"
    );
    assert_eq!(all[1]["result"]["outcome"]["optionId"], "no");
    respond(&mut acp, &all[0], json!({ "outcome": "injected" }));
    assert!(finished(&end(&mut acp, &prompt, "end_turn")).0);
    assert!(sent(&mut acp).is_empty());
}

#[test]
fn ungelesene_zusaetze_folgen_als_naechste_nachricht() {
    for heard in [Some("rejected"), None] {
        let (mut acp, prompt) = begin(order(HarnessKind::Kimi));
        let open = shell(&mut acp, 3);
        let no = Answer::Deny {
            message: Some("nimm pnpm".into()),
        };
        acp.answer(&open, &no).unwrap();
        let steering = sent(&mut acp).remove(0);
        if let Some(outcome) = heard {
            respond(&mut acp, &steering, json!({ "outcome": outcome }));
        }
        assert!(end(&mut acp, &prompt, "end_turn").is_empty());
        let next = only(&mut acp);
        assert_eq!(next["method"], "session/prompt");
        assert_eq!(
            next["params"]["prompt"][0]["text"],
            "The user declined: nimm pnpm"
        );
        assert!(finished(&end(&mut acp, &next, "end_turn")).0);
    }
}

#[test]
fn opencode_erfaehrt_die_begruendung_nach_dem_abbruch() {
    let (mut acp, prompt) = begin(order(HarnessKind::OpenCode));
    let open = shell(&mut acp, 3);
    let no = Answer::Deny {
        message: Some("nimm pnpm".into()),
    };
    acp.answer(&open, &no).unwrap();
    only(&mut acp);
    assert!(end(&mut acp, &prompt, "cancelled").is_empty());
    assert_eq!(
        only(&mut acp)["params"]["prompt"][0]["text"],
        "The user declined: nimm pnpm"
    );
}

#[test]
fn opencode_macht_nach_einer_ablehnung_weiter() {
    let (mut acp, prompt) = begin(order(HarnessKind::OpenCode));
    let open = shell(&mut acp, 3);
    acp.answer(&open, &Answer::Deny { message: None }).unwrap();
    only(&mut acp);
    assert!(end(&mut acp, &prompt, "cancelled").is_empty());
    let next = only(&mut acp);
    assert!(
        next["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Do not retry")
    );
    assert!(finished(&end(&mut acp, &next, "end_turn")).0);
}

#[test]
fn staendige_ablehnungen_enden_irgendwann() {
    let (mut acp, mut prompt) = begin(AcpOrder {
        approve: false,
        ..order(HarnessKind::OpenCode)
    });
    let mut rounds = 0;
    loop {
        assert!(permit(&mut acp, 1, json!({ "toolCallId": "c" })).is_empty());
        only(&mut acp);
        let events = end(&mut acp, &prompt, "cancelled");
        if !events.is_empty() {
            assert!(!finished(&events).0);
            break;
        }
        rounds += 1;
        prompt = only(&mut acp);
    }
    assert_eq!(rounds, MAX_NUDGES);
}

#[test]
fn wer_nicht_freigeben_darf_wird_nicht_gefragt() {
    let (mut acp, _) = begin(AcpOrder {
        approve: false,
        ..order(HarnessKind::Kimi)
    });
    assert!(permit(&mut acp, 5, json!({ "toolCallId": "c", "title": "Bash" })).is_empty());
    assert!(acp.take_requests().is_empty());
    assert_eq!(only(&mut acp)["result"]["outcome"]["optionId"], "no");

    // Ohne passende Auswahl gibt es keine Freigabe, auch keine auf Dauer.
    let (mut acp, _) = begin(order(HarnessKind::Kimi));
    let events = acp.line(&json!({
        "id": 6, "method": "session/request_permission",
        "params": { "toolCall": {}, "options": [{ "optionId": "a", "kind": "allow_always" }] },
    }));
    assert!(events.is_empty());
    assert_eq!(
        only(&mut acp)["result"],
        json!({ "outcome": { "outcome": "cancelled" } })
    );
}

#[test]
fn lehnt_unbekannte_anfragen_ab() {
    let (mut acp, _) = begin(order(HarnessKind::Kimi));
    let events = acp.line(&json!({ "id": "x", "method": "fs/write_text_file", "params": {} }));
    assert!(events.is_empty());
    let reply = only(&mut acp);
    assert_eq!(reply["id"], "x");
    assert_eq!(reply["error"]["code"], -32601);
}

#[test]
fn zurueckgezogene_anfragen_verschwinden() {
    let withdrawn = |events: &[SessionEvent], key: &str| {
        assert!(
            matches!(&events[0], SessionEvent::Answered { request_id, .. } if request_id == key),
            "{events:?}"
        );
    };
    let (mut acp, prompt) = begin(order(HarnessKind::Kimi));
    let open = shell(&mut acp, 0);
    let events = acp.line(&json!({ "method": "$/cancel_request", "params": { "requestId": 0 } }));
    withdrawn(&events, &open.request_id);
    let open = shell(&mut acp, 1);
    let events = end(&mut acp, &prompt, "end_turn");
    withdrawn(&events, &open.request_id);
    assert_eq!(events.len(), 2);
}

// ---------- Fragen ----------

#[test]
fn kimi_fragt_mit_den_worten_des_modells() {
    let (mut acp, _) = begin(order(HarnessKind::Kimi));
    let (questions, open) = kimi_question(&mut acp);
    assert_eq!(questions[0].question, "Welche Datenbank?");
    assert_eq!(questions[0].header, "DB");
    assert_eq!(questions[0].options[0].description, "eine Datei");
    assert!(!questions[0].multi_select);
    assert!(questions[1].multi_select);
    assert!(open.is_question());

    let answer = choose(&[
        ("Welche Datenbank?", "Postgres"),
        ("Welche Tests?", "Unit, E2E"),
    ]);
    assert_eq!(
        acp.answer(&open, &answer).unwrap(),
        "Antwort: Postgres · Unit, E2E"
    );
    let reply = only(&mut acp);
    assert_eq!(reply["id"], 0);
    assert_eq!(
        reply["result"],
        json!({ "action": "accept", "content": { "q0": "Postgres", "q1": ["Unit", "E2E"] } })
    );
}

#[test]
fn eigene_antwort_erreicht_kimi_als_zusatz() {
    let (mut acp, _) = begin(order(HarnessKind::Kimi));
    let (_, open) = kimi_question(&mut acp);
    let answer = choose(&[("Welche Datenbank?", "DuckDB"), ("Welche Tests?", "Unit")]);
    acp.answer(&open, &answer).unwrap();
    let all = sent(&mut acp);
    assert_eq!(all[0]["method"], "_session/steering");
    assert_eq!(
        all[0]["params"]["prompt"][0]["text"],
        "The user's own answer to \"Welche Datenbank?\": DuckDB"
    );
    assert_eq!(all[1]["result"]["content"], json!({ "q1": ["Unit"] }));

    // Nur eigene Worte: Das Formular bliebe leer.
    let (_, open) = kimi_question(&mut acp);
    let answer = choose(&[("Welche Datenbank?", "DuckDB"), ("Welche Tests?", "keine")]);
    acp.answer(&open, &answer).unwrap();
    let all = sent(&mut acp);
    assert_eq!(all[1]["result"], json!({ "action": "decline" }));
}

#[test]
fn opencode_nimmt_eigene_antworten_im_formular() {
    let (mut acp, _) = begin(order(HarnessKind::OpenCode));
    let (questions, open) = asked(&mut acp, "Questions", OPENCODE_FORM);
    let texts: Vec<_> = questions.iter().map(|q| q.question.as_str()).collect();
    assert_eq!(texts, ["Welche Datenbank?", "Welche Tests?"]);
    let answer = choose(&[
        ("Welche Datenbank?", "DuckDB"),
        ("Welche Tests?", "E2E, Last"),
    ]);
    acp.answer(&open, &answer).unwrap();
    assert_eq!(
        only(&mut acp)["result"]["content"],
        json!({ "q0_custom": "DuckDB", "q1": ["E2E"], "q1_custom": "Last" })
    );
}

#[test]
fn uebergangene_fragen_halten_opencode_nicht_an() {
    let (mut acp, _) = begin(order(HarnessKind::OpenCode));
    let (_, open) = asked(&mut acp, "Questions", OPENCODE_FORM);
    acp.answer(&open, &Answer::Deny { message: None }).unwrap();
    let result = only(&mut acp)["result"].clone();
    assert_eq!(result["action"], "accept");
    for field in ["q0_custom", "q1_custom"] {
        assert!(
            result["content"][field]
                .as_str()
                .unwrap()
                .contains("best judgment")
        );
    }

    let (mut acp, _) = begin(order(HarnessKind::Kimi));
    let (_, open) = kimi_question(&mut acp);
    acp.answer(&open, &Answer::Deny { message: None }).unwrap();
    assert_eq!(only(&mut acp)["result"], json!({ "action": "decline" }));
}

#[test]
fn ohne_rueckfragen_bleibt_eine_frage_unbeantwortet() {
    let (mut acp, _) = begin(AcpOrder {
        ask: false,
        ..order(HarnessKind::Kimi)
    });
    assert!(elicit(&mut acp, "Welche?", KIMI_FORM).is_empty());
    assert_eq!(only(&mut acp)["result"], json!({ "action": "decline" }));
}

#[test]
fn versteht_einfache_formulare() {
    let (mut acp, _) = begin(order(HarnessKind::OpenCode));
    let form = r#"{
        "a": { "type": "boolean", "title": "Weiter?" },
        "b": { "type": "integer", "title": "Anzahl" },
        "c": { "type": "string", "title": "Farbe", "enum": ["rot", "blau"] },
        "d": { "type": "number", "title": "Anzahl" },
        "e": { "type": "string" }
    }"#;
    let (questions, open) = asked(&mut acp, "", form);
    let texts: Vec<_> = questions.iter().map(|q| q.question.as_str()).collect();
    // Gleiche Fragen bekommen eine Nummer, sonst ginge eine Antwort verloren.
    assert_eq!(texts, ["Weiter?", "Anzahl", "Farbe", "Anzahl (4)", "e"]);
    let answer = choose(&[
        ("Weiter?", "Ja"),
        ("Anzahl", "3"),
        ("Farbe", "blau"),
        ("Anzahl (4)", "1.5"),
        ("e", "frei"),
    ]);
    acp.answer(&open, &answer).unwrap();
    assert_eq!(
        only(&mut acp)["result"]["content"],
        json!({ "a": true, "b": 3, "c": "blau", "d": 1.5, "e": "frei" })
    );
}

#[test]
fn dateien_werden_als_adresse_genannt() {
    assert_eq!(file_uri("/a b/ü#1.png"), "file:///a%20b/%C3%BC%231.png");
    assert_eq!(file_uri(r"C:\Bilder\a.png"), "file:///C:/Bilder/a.png");
    let block = file_block(std::path::Path::new("/a/b.png"));
    assert_eq!(block["type"], "resource_link");
    assert_eq!(block["name"], "b.png");
}

// ---------- Qwen Code (0.26.0 und 0.31.0) ----------

fn qwen() -> AcpOrder {
    AcpOrder {
        mode: Some("auto-edit"),
        ..order(HarnessKind::Qwen)
    }
}

const QWEN_ASKING: &str = r#"{
    "toolCallId": "call_0", "status": "pending", "title": "Ask user 1 question", "kind": "think",
    "rawInput": { "questions": [
        { "question": "Welche Farbe?", "header": "Farbe", "multiSelect": false,
          "options": [{ "label": "Rot", "description": "warm" }, { "label": "Blau", "description": "kalt" }] },
        { "question": "Welche Tests?", "header": "Tests", "multiSelect": true,
          "options": [{ "label": "Unit", "description": "" }] }
    ] },
    "_meta": { "toolName": "ask_user_question" }
}"#;

#[test]
fn qwen_fragt_in_einer_freigabe_und_nimmt_eigene_antworten() {
    let mut acp = Acp::new(qwen());
    let hello = only(&mut acp);
    let capabilities = &hello["params"]["clientCapabilities"];
    // Im Formular verwirft Qwen Code eigene Antworten.
    assert!(capabilities.get("elicitation").is_none());
    assert_eq!(capabilities["_meta"]["qwen.structuredQuestions"], true);

    let (mut acp, _) = begin(qwen());
    let events = permit(&mut acp, 7, serde_json::from_str(QWEN_ASKING).unwrap());
    let [SessionEvent::Question { questions, .. }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(questions[0].header, "Farbe");
    assert_eq!(questions[0].options[1].label, "Blau");
    assert!(questions[1].multi_select);
    let open = acp.take_requests().remove(0);
    acp.answer(
        &open,
        &choose(&[("Welche Farbe?", "Lila"), ("Welche Tests?", "Unit, E2E")]),
    )
    .unwrap();
    let answer = only(&mut acp);
    assert_eq!(
        answer["result"],
        json!({
            "outcome": { "outcome": "selected", "optionId": "once" },
            "answers": { "0": "Lila", "1": "Unit, E2E" },
        })
    );
}

#[test]
fn eine_uebergangene_frage_haelt_qwen_nicht_an() {
    let (mut acp, _) = begin(qwen());
    permit(&mut acp, 7, serde_json::from_str(QWEN_ASKING).unwrap());
    let open = acp.take_requests().remove(0);
    acp.answer(&open, &Answer::Deny { message: None }).unwrap();
    let answer = only(&mut acp);
    assert_eq!(answer["result"]["outcome"]["outcome"], "selected");
    assert!(
        answer["result"]["answers"]["1"]
            .as_str()
            .unwrap()
            .contains("best judgment")
    );
}

#[test]
fn unverstaendliche_fragen_von_qwen_gelten_nie_als_freigabe() {
    let (mut acp, _) = begin(qwen());
    let call = json!({ "toolCallId": "call_0", "kind": "think", "_meta": { "toolName": "ask_user_question" } });
    assert!(permit(&mut acp, 7, call).is_empty());
    assert_eq!(only(&mut acp)["result"]["outcome"]["optionId"], "no");
}

#[test]
fn qwen_macht_nach_einer_ablehnung_weiter() {
    let refused = |acp: &mut Acp| {
        permit(
            acp,
            1,
            json!({ "toolCallId": "call_2", "title": "npm test (d)", "kind": "execute",
                "rawInput": { "command": "npm test" }, "_meta": { "toolName": "run_shell_command" } }),
        );
        let open = acp.take_requests().remove(0);
        acp.answer(&open, &Answer::Deny { message: None }).unwrap();
        only(acp);
        update(
            acp,
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call_2", "status": "failed",
                "_meta": { "toolName": "run_shell_command" } }),
        );
    };
    let (mut acp, prompt) = begin(qwen());
    refused(&mut acp);
    // Qwen Code endet jetzt ohne ein Wort.
    assert!(end(&mut acp, &prompt, "end_turn").is_empty());
    let nudge = only(&mut acp);
    assert_eq!(nudge["method"], "session/prompt");
    assert!(
        nudge["params"]["prompt"][0]["text"]
            .as_str()
            .unwrap()
            .contains("denied")
    );

    // Hat es danach selbst weitergearbeitet, ist es wirklich fertig.
    refused(&mut acp);
    say(&mut acp, "m9", "Dann eben ohne Tests.");
    let events = end(&mut acp, &nudge, "end_turn");
    assert_eq!(finished(&events), (true, "Dann eben ohne Tests."));
}

#[test]
fn qwen_nennt_werkzeuge_und_verbrauch_nebenbei() {
    let (mut acp, prompt) = begin(qwen());
    let usage = json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "" },
        "_meta": { "usage": { "inputTokens": 1000, "outputTokens": 50, "thoughtTokens": 0, "cachedReadTokens": 0 } } });
    assert!(update(&mut acp, usage.clone()).is_empty());
    let events = update(
        &mut acp,
        json!({ "sessionUpdate": "tool_call_update", "toolCallId": "call_1", "status": "in_progress",
            "title": "Shell: ls (d)", "kind": "execute", "rawInput": { "command": "ls" },
            "_meta": { "toolName": "run_shell_command" } }),
    );
    assert_eq!(
        events,
        [SessionEvent::Tool {
            name: "run_shell_command".into(),
            detail: "ls".into()
        }]
    );
    update(&mut acp, usage);
    say(&mut acp, "m", "Fertig");
    let events = end(&mut acp, &prompt, "end_turn");
    let Some(SessionEvent::Finished { tokens, .. }) = events.last() else {
        panic!("{events:?}");
    };
    assert_eq!(
        *tokens,
        Some(Tokens {
            input: 2000,
            output: 100
        })
    );
}

// ---------- Antigravity CLI (1.6.4) ----------

fn antigravity() -> AcpOrder {
    AcpOrder {
        mode: Some("accept-edits"),
        ..order(HarnessKind::Antigravity)
    }
}

const ANTIGRAVITY_COMMAND: &str = r#"{
    "toolCallId": "7b76aadb", "name": "run_command", "status": "pending", "kind": "execute",
    "title": "npm test",
    "rawInput": { "CommandLine": "npm test", "WaitMsBeforeAsync": 5000, "toolSummary": "Tests" }
}"#;

#[test]
fn antigravity_zeigt_den_befehl_und_macht_nach_einer_ablehnung_weiter() {
    let (mut acp, prompt) = begin(antigravity());
    let events = permit(
        &mut acp,
        1,
        serde_json::from_str(ANTIGRAVITY_COMMAND).unwrap(),
    );
    assert!(
        matches!(&events[..], [SessionEvent::Approval { detail, .. }] if detail == "npm test"),
        "{events:?}"
    );
    let open = acp.take_requests().remove(0);
    acp.answer(&open, &Answer::Deny { message: None }).unwrap();
    assert_eq!(only(&mut acp)["result"]["outcome"]["optionId"], "no");
    let mut failed: Value = serde_json::from_str(ANTIGRAVITY_COMMAND).unwrap();
    failed["sessionUpdate"] = json!("tool_call_update");
    failed["status"] = json!("failed");
    failed["content"] = text("user denied permission to run command");
    update(&mut acp, failed);
    // Der Agent endet jetzt ohne ein Wort.
    assert!(end(&mut acp, &prompt, "end_turn").is_empty());
    let nudge = only(&mut acp);
    assert_eq!(nudge["method"], "session/prompt");
    say(&mut acp, "m2", "Dann eben ohne Tests.");
    let events = end(&mut acp, &nudge, "end_turn");
    assert_eq!(finished(&events), (true, "Dann eben ohne Tests."));
}

#[test]
fn antigravity_fragt_und_nimmt_eigene_antworten() {
    let (mut acp, _) = begin(antigravity());
    let form = r#"{
        "q1": { "type": "string", "title": "Welche Farbe?",
                "oneOf": [{ "const": "1", "title": "Rot" }, { "const": "2", "title": "Blau" }] },
        "q1_other": { "type": "string", "title": "Other",
                      "description": "Optional free-form answer to: Welche Farbe?" },
        "q2": { "type": "array", "title": "Welche Tests?",
                "items": { "anyOf": [{ "const": "1", "title": "Unit" }, { "const": "2", "title": "E2E" }] } },
        "q2_other": { "type": "string", "title": "Other",
                      "description": "Optional free-form answer to: Welche Tests?" }
    }"#;
    let (questions, open) = asked(&mut acp, "The agent has 2 questions.", form);
    let texts: Vec<_> = questions.iter().map(|q| q.question.as_str()).collect();
    assert_eq!(texts, ["Welche Farbe?", "Welche Tests?"]);
    // Der Titel ist die Frage selbst, er stünde sonst doppelt da.
    assert_eq!(questions[0].header, "");
    assert_eq!(questions[0].options[1].label, "Blau");
    assert!(questions[1].multi_select);
    let answer = choose(&[("Welche Farbe?", "Lila"), ("Welche Tests?", "E2E, Last")]);
    acp.answer(&open, &answer).unwrap();
    assert_eq!(
        only(&mut acp)["result"]["content"],
        json!({ "q1_other": "Lila", "q2": ["2"], "q2_other": "Last" })
    );
}

#[test]
fn antigravity_zaehlt_gedanken_nicht_doppelt_und_nennt_die_anmeldung() {
    let (mut acp, prompt) = begin(antigravity());
    say(&mut acp, "m", "Fertig");
    let events = respond(
        &mut acp,
        &prompt,
        json!({ "stopReason": "end_turn", "usage": { "inputTokens": 1000, "outputTokens": 50,
            "cachedReadTokens": 20, "cachedWriteTokens": 0, "thoughtTokens": 30, "totalTokens": 1070 } }),
    );
    let Some(SessionEvent::Finished { tokens, .. }) = events.last() else {
        panic!("{events:?}");
    };
    let counted = Tokens {
        input: 1020,
        output: 50,
    };
    assert_eq!(*tokens, Some(counted));

    let mut acp = Acp::new(antigravity());
    let request = only(&mut acp);
    respond(&mut acp, &request, hello(HarnessKind::Antigravity));
    let request = only(&mut acp);
    let events = acp.line(&json!({ "jsonrpc": "2.0", "id": request["id"],
        "error": { "code": -32000, "message": "Authentication required" } }));
    let (success, summary) = finished(&events);
    assert!(!success && summary.contains("agy login"), "{summary}");
}

// ---------- Gemini CLI (0.65.0 und 0.74.1) ----------

fn gemini() -> AcpOrder {
    AcpOrder {
        mode: Some("autoEdit"),
        ..order(HarnessKind::Gemini)
    }
}

#[test]
fn gemini_laedt_ein_gespraech_ohne_es_zu_wiederholen() {
    let mut acp = Acp::new(AcpOrder {
        resume: Some("alt-1".into()),
        ..gemini()
    });
    let request = only(&mut acp);
    respond(
        &mut acp,
        &request,
        json!({ "protocolVersion": 1, "agentCapabilities": { "loadSession": true } }),
    );
    let request = only(&mut acp);
    assert_eq!(request["method"], "session/load");
    assert_eq!(request["params"]["sessionId"], "alt-1");
    respond(&mut acp, &request, json!({}));
    // Version 0.65 wiederholt das Gespräch erst nach ihrer Antwort.
    assert!(say(&mut acp, "", "Antwort von gestern").is_empty());
    let mode = only(&mut acp);
    respond(&mut acp, &mode, json!({}));
    let prompt = only(&mut acp);
    say(&mut acp, "", "Neu");
    let events = end(&mut acp, &prompt, "end_turn");
    assert_eq!(finished(&events), (true, "Neu"));
}

#[test]
fn gemini_nennt_befehl_und_datei_nur_im_titel() {
    let (mut acp, _) = begin(gemini());
    let command = "sh -c \"npm test\"";
    let call = json!({
        "toolCallId": "run_shell_command__run_shell_command_1798083924566_0",
        "status": "pending", "title": command, "locations": [], "kind": "execute",
        "content": text("[current working directory /arbeit/proj] (d)"),
    });
    let mut announced = call.clone();
    announced["sessionUpdate"] = json!("tool_call");
    assert!(update(&mut acp, announced).is_empty());
    let events = permit(&mut acp, 0, call);
    let [SessionEvent::Approval { tool, detail, .. }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!((tool.as_str(), detail.as_str()), ("Bash", command));

    let events = update(
        &mut acp,
        json!({ "sessionUpdate": "tool_call", "toolCallId": "write_file__write_file_17_0", "status": "in_progress",
            "title": "Writing to w.txt", "locations": [{ "path": "/arbeit/proj/w.txt" }], "kind": "edit" }),
    );
    assert_eq!(
        events,
        [SessionEvent::Tool {
            name: "write_file".into(),
            detail: "/arbeit/proj/w.txt".into()
        }]
    );
    let events = permit(
        &mut acp,
        1,
        json!({ "toolCallId": "web_fetch__web_fetch_17_0", "status": "pending",
            "title": "Processing URLs from prompt", "locations": [], "kind": "fetch" }),
    );
    let [SessionEvent::Approval { tool, detail, .. }] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(
        (tool.as_str(), detail.as_str()),
        ("WebFetch", "Processing URLs from prompt")
    );
}

#[test]
fn gemini_darf_im_projekt_ohne_rueckfrage_auch_baudateien_schreiben() {
    let project = tempfile::tempdir().unwrap();
    let (mut acp, prompt) = begin(AcpOrder {
        workdir: project.path().into(),
        ask: false,
        approve: false,
        edits: true,
        ..gemini()
    });
    let mut answer = |kind: &str, places: &[&Path]| {
        let places: Vec<Value> = places.iter().map(|p| json!({ "path": p })).collect();
        let call = json!({ "toolCallId": "write_file__write_file_1_0", "status": "pending",
            "title": "Writing", "locations": places, "kind": kind });
        assert!(permit(&mut acp, 7, call).is_empty());
        only(&mut acp)["result"]["outcome"]["optionId"].clone()
    };
    let inside = project.path().join("package.json");
    let outside = project.path().parent().unwrap().join("package.json");
    let hooks = project.path().join(".git/hooks/pre-commit");
    assert_eq!(answer("edit", &[&inside]), "once");
    for places in [&[&*outside][..], &[&*hooks], &[&*inside, &*outside], &[]] {
        assert_eq!(answer("edit", places), "no", "{places:?}");
    }
    assert_eq!(answer("execute", &[&inside]), "no");

    let events = respond(
        &mut acp,
        &prompt,
        json!({ "stopReason": "end_turn",
            "usage": { "inputTokens": 100, "cachedReadTokens": 40, "outputTokens": 5, "thoughtTokens": 2 },
            "_meta": { "quota": { "model_usage": [
                { "model": "klein", "token_count": { "input_tokens": 1 } },
                { "model": "gross", "token_count": { "input_tokens": 99 } },
            ] } } }),
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SessionEvent::Started { model: Some(m), .. } if m == "gross"))
    );
    assert!(events.iter().any(|e| matches!(
        e,
        SessionEvent::Finished {
            success: true,
            tokens: Some(Tokens {
                input: 100,
                output: 7
            }),
            ..
        }
    )));
}

#[test]
fn geminis_meldungen_ueber_sich_selbst_sind_keine_antworten() {
    let (mut acp, prompt) = begin(gemini());
    assert!(say(&mut acp, "", "[MODE_UPDATE] default").is_empty());
    let thought = |text: &str| json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": text } });
    let retry = r#"{"error":{"message":"{\"error\":{\"message\":\"Too many requests\",\"code\":429}}","code":429}}. Retrying in 6s..."#;
    let events = update(&mut acp, thought(&format!("[Retry 1/10] {retry}")));
    assert_eq!(
        events,
        [SessionEvent::Notice {
            message: "Too many requests".into()
        }]
    );
    assert!(update(&mut acp, thought(&format!("[Retry 2/10] {retry}"))).is_empty());
    assert!(update(&mut acp, thought("Ich denke nach")).is_empty());
    let events = acp.line(&json!({ "jsonrpc": "2.0", "id": prompt["id"], "error": {
        "code": 401, "message": r#"{"error":{"message":"{\"error\":{\"message\":\"API key not valid\"}}","code":401}}"#
    } }));
    assert_eq!(finished(&events), (false, "API key not valid"));
}

#[test]
fn sagt_wie_weit_das_gespraech_kam() {
    // Gemini CLI übersieht hier die Anmeldung aus der Umgebung, dort bleibt der
    // andere Weg offen (ADR-0113).
    for (order, end) in [(qwen(), Reach::LockedOut), (gemini(), Reach::Greeted)] {
        let mut acp = Acp::new(order);
        assert_eq!(acp.reach(), Reach::Silent);
        let hello = only(&mut acp);
        respond(&mut acp, &hello, json!({ "protocolVersion": 1 }));
        assert_eq!(acp.reach(), Reach::Greeted);
        let session = only(&mut acp);
        let events = acp.line(&json!({ "id": session["id"], "error": { "code": -32000, "message": "API key is missing" } }));
        assert_eq!(acp.reach(), end);
        assert!(finished(&events).1.contains("nicht angemeldet"));
    }

    let (acp, _) = begin(gemini());
    assert_eq!(acp.reach(), Reach::Working);
}
