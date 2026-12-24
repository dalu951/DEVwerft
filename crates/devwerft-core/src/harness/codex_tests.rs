//! Die Nachrichten stammen aus Läufen mit Codex 0.163.0 und 0.180.0, gekürzt.

use std::collections::BTreeMap;

use super::*;

const THREAD: &str = "t-1";
const TURN: &str = "d-1";

fn order(workdir: &Path) -> CodexOrder {
    CodexOrder {
        workdir: workdir.into(),
        resume: None,
        reads: None,
        sandbox: "workspace-write",
        policy: "untrusted",
        input: vec![text("Baue eine Suche")],
        approve: true,
        own_model: true,
    }
}

/// Die Zeilen an Codex, als JSON.
fn sent(codex: &mut Codex) -> Vec<Value> {
    let lines = codex.take_replies();
    lines
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn only(codex: &mut Codex) -> Value {
    let mut all = sent(codex);
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

fn respond(codex: &mut Codex, to: &Value, result: Value) -> Vec<SessionEvent> {
    codex.line(&json!({ "id": to["id"], "result": result }))
}

/// Bis der Auftrag bei Codex ist.
fn begin(order: CodexOrder) -> Codex {
    let mut codex = Codex::new(order);
    let hello = only(&mut codex);
    assert_eq!(hello["method"], "initialize");
    assert_eq!(codex.reach(), Reach::Silent);
    respond(
        &mut codex,
        &hello,
        json!({ "userAgent": "devwerft/0.180.0" }),
    );
    assert_eq!(codex.reach(), Reach::Greeted);
    let start = sent(&mut codex).remove(1);
    let events = respond(
        &mut codex,
        &start,
        json!({ "thread": { "id": THREAD }, "model": "m" }),
    );
    assert_eq!(
        events,
        [SessionEvent::Started {
            session_id: THREAD.into(),
            model: Some("m".into())
        }]
    );
    let turn = sent(&mut codex).remove(0);
    assert_eq!(turn["method"], "turn/start");
    assert_eq!(codex.reach(), Reach::Working);
    respond(&mut codex, &turn, json!({ "turn": { "id": TURN } }));
    codex
}

fn tell(codex: &mut Codex, method: &str, mut params: Value) -> Vec<SessionEvent> {
    if params["threadId"].is_null() {
        params["threadId"] = json!(THREAD);
    }
    codex.line(&json!({ "method": method, "params": params }))
}

fn ask(codex: &mut Codex, id: u64, method: &str, params: Value) -> Vec<SessionEvent> {
    codex.line(&json!({ "method": method, "id": id, "params": params }))
}

fn run(codex: &mut Codex, id: u64, cwd: &Path, command: &str) -> Vec<SessionEvent> {
    ask(
        codex,
        id,
        "item/commandExecution/requestApproval",
        json!({ "kind": "command", "threadId": THREAD, "itemId": "c", "command": command, "cwd": cwd }),
    )
}

fn end(codex: &mut Codex, status: &str, error: Value) -> Vec<SessionEvent> {
    tell(
        codex,
        "turn/completed",
        json!({ "turn": { "id": TURN, "status": status, "error": error } }),
    )
}

fn finished(events: &[SessionEvent]) -> (bool, &str) {
    match events.last() {
        Some(SessionEvent::Finished {
            success, summary, ..
        }) => (*success, summary),
        _ => panic!("{events:?}"),
    }
}

fn approval(events: &[SessionEvent]) -> (&str, &str, Option<&str>) {
    match events {
        [
            SessionEvent::Approval {
                tool,
                detail,
                reason,
                ..
            },
        ] => (tool, detail, reason.as_deref()),
        _ => panic!("{events:?}"),
    }
}

fn dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn beginnt_mit_ordner_grenzen_und_auftrag() {
    let dir = dir();
    let mut codex = Codex::new(order(dir.path()));
    let hello = only(&mut codex);
    assert_eq!(hello["params"]["clientInfo"]["name"], "devwerft");
    respond(&mut codex, &hello, json!({}));
    let lines = sent(&mut codex);
    assert_eq!(lines[0]["method"], "initialized");
    assert!(lines[0].get("id").is_none());
    let start = &lines[1];
    assert_eq!(start["method"], "thread/start");
    let params = &start["params"];
    assert_eq!(params["approvalPolicy"], "untrusted");
    assert_eq!(params["approvalsReviewer"], "user");
    assert_eq!(params["sandbox"], "workspace-write");
    assert!(
        params["developerInstructions"]
            .as_str()
            .unwrap()
            .contains("Plan first")
    );
}

#[test]
fn setzt_eine_fruehere_unterhaltung_fort() {
    let dir = dir();
    let mut codex = Codex::new(CodexOrder {
        resume: Some("alt-1".into()),
        ..order(dir.path())
    });
    let hello = only(&mut codex);
    respond(&mut codex, &hello, json!({}));
    let resume = sent(&mut codex).remove(1);
    assert_eq!(resume["method"], "thread/resume");
    assert_eq!(resume["params"]["threadId"], "alt-1");
}

#[test]
fn ohne_unterhaltung_kommt_der_auftrag_nicht_an() {
    let dir = dir();
    let mut codex = Codex::new(order(dir.path()));
    let hello = only(&mut codex);
    respond(&mut codex, &hello, json!({}));
    let start = sent(&mut codex).remove(1);
    let events =
        codex.line(&json!({ "id": start["id"], "error": { "code": -32600, "message": "no" } }));
    assert_eq!(finished(&events), (false, "no"));
    assert_eq!(codex.reach(), Reach::Greeted);
}

#[test]
fn meldet_schritte_texte_und_verbrauch() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    let item = json!({ "type": "commandExecution", "id": "c", "command": "/bin/bash -lc 'npm test'", "status": "inProgress" });
    assert_eq!(
        tell(&mut codex, "item/started", json!({ "item": item })),
        [SessionEvent::Tool {
            name: "bash".into(),
            detail: "npm test".into()
        }]
    );
    let item = json!({ "type": "commandExecution", "id": "c", "command": "x", "status": "completed", "exitCode": 1 });
    assert_eq!(
        tell(&mut codex, "item/completed", json!({ "item": item })),
        [SessionEvent::ToolFailed]
    );
    let item = json!({ "type": "fileChange", "id": "f", "status": "completed",
        "changes": [{ "path": "/p/a.txt", "kind": { "type": "update", "move_path": "/p/b.txt" }, "diff": "" }] });
    assert_eq!(
        tell(&mut codex, "item/completed", json!({ "item": item })),
        [SessionEvent::Tool {
            name: "edit".into(),
            detail: "/p/a.txt, /p/b.txt".into()
        }]
    );
    for (kind, name) in [("mcpToolCall", "suche"), ("webSearch", "web_search")] {
        let item =
            json!({ "type": kind, "id": "m", "tool": "suche", "server": "doku", "query": "rust" });
        let events = tell(&mut codex, "item/started", json!({ "item": item }));
        assert!(matches!(&events[..], [SessionEvent::Tool { name: n, .. }] if n == name));
    }

    // Früherer Verbrauch derselben Unterhaltung zählt nicht noch einmal.
    let usage = |total: u64, last: u64| {
        let part = |n: u64| json!({ "inputTokens": n, "outputTokens": n / 10 });
        json!({ "tokenUsage": { "total": part(total), "last": part(last) } })
    };
    tell(&mut codex, "thread/tokenUsage/updated", usage(9000, 1000));
    tell(&mut codex, "thread/tokenUsage/updated", usage(10_000, 1000));

    let item = json!({ "type": "agentMessage", "id": "a", "text": "Fertig." });
    let events = tell(&mut codex, "item/completed", json!({ "item": item }));
    assert_eq!(
        events,
        [SessionEvent::Text {
            text: "Fertig.".into()
        }]
    );
    let events = end(&mut codex, "completed", Value::Null);
    assert_eq!(finished(&events), (true, "Fertig."));
    let Some(SessionEvent::Finished { tokens, .. }) = events.last() else {
        unreachable!()
    };
    assert_eq!(
        *tokens,
        Some(Tokens {
            input: 2000,
            output: 200
        })
    );
}

#[test]
fn helfer_reden_nicht_mit_dem_menschen_duerfen_aber_fragen() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    let item = json!({ "type": "agentMessage", "id": "a", "text": "Vom Helfer" });
    let params = json!({ "threadId": "t-2", "item": item });
    assert!(tell(&mut codex, "item/completed", params).is_empty());
    let params = json!({ "threadId": "t-2", "turn": { "status": "completed" } });
    assert!(tell(&mut codex, "turn/completed", params).is_empty());
    let events = ask(
        &mut codex,
        3,
        "item/commandExecution/requestApproval",
        json!({ "threadId": "t-2", "command": "/bin/bash -lc 'npm test'", "cwd": dir.path() }),
    );
    assert_eq!(approval(&events), ("Bash", "npm test", None));
}

#[test]
fn befehle_brauchen_eine_freigabe_die_nur_einmal_gilt() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    let events = run(&mut codex, 0, dir.path(), "/bin/bash -lc 'npm test'");
    assert_eq!(approval(&events), ("Bash", "npm test", None));
    assert!(sent(&mut codex).is_empty());
    let open = codex.take_requests().remove(0);
    assert_eq!(codex.answer(&open, &Answer::Allow).unwrap(), "Erlaubt");
    let reply = only(&mut codex);
    assert_eq!(reply["id"], 0);
    assert_eq!(reply["result"], json!({ "decision": "accept" }));
}

#[test]
fn lesen_und_schreiben_im_projekt_fragt_niemanden() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    if cfg!(unix) {
        assert!(
            run(
                &mut codex,
                0,
                dir.path(),
                "/bin/bash -lc 'ls -la && cat a.txt'"
            )
            .is_empty()
        );
        assert_eq!(only(&mut codex)["result"]["decision"], "accept");
    }
    let change = |codex: &mut Codex, path: PathBuf| {
        let item = json!({ "type": "fileChange", "id": "f", "status": "inProgress",
            "changes": [{ "path": path, "kind": { "type": "add" }, "diff": "" }] });
        assert!(tell(codex, "item/started", json!({ "item": item })).is_empty());
        ask(
            codex,
            1,
            "item/fileChange/requestApproval",
            json!({ "itemId": "f" }),
        )
    };
    assert!(change(&mut codex, dir.path().join("src/a.rs")).is_empty());
    assert_eq!(only(&mut codex)["result"]["decision"], "accept");

    let events = change(&mut codex, dir.path().join(".git/hooks/pre-commit"));
    assert_eq!(approval(&events).0, "Edit");
    let elsewhere = tempfile::tempdir().unwrap();
    let events = change(&mut codex, elsewhere.path().join("a.rs"));
    assert!(
        approval(&events)
            .2
            .unwrap()
            .starts_with("Außerhalb des Projekts")
    );
    assert!(sent(&mut codex).is_empty());
    // Eine Änderung, die Codex nicht angekündigt hat, ist nie harmlos.
    let events = ask(
        &mut codex,
        9,
        "item/fileChange/requestApproval",
        json!({ "itemId": "unbekannt" }),
    );
    assert_eq!(approval(&events), ("Edit", "", None));
}

#[test]
fn auch_ein_harmloser_befehl_braucht_ausserhalb_der_sandbox_eine_freigabe() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    for (extra, expected) in [
        (
            json!({ "reason": "command failed; retry without sandbox?" }),
            "Bash",
        ),
        (json!({ "approvalId": "sandbox-retry" }), "Bash"),
        (json!({ "kind": "writeStdin" }), "Bash"),
        (
            json!({ "networkApprovalContext": { "host": "example.org", "protocol": "https" } }),
            "WebFetch",
        ),
        (json!({ "cwd": "/" }), "Bash"),
    ] {
        let mut params = json!({ "command": "/bin/bash -lc ls", "cwd": dir.path() });
        for (key, value) in extra.as_object().unwrap() {
            params[key] = value.clone();
        }
        let events = ask(
            &mut codex,
            1,
            "item/commandExecution/requestApproval",
            params,
        );
        assert_eq!(approval(&events).0, expected, "{extra}");
    }
    assert!(sent(&mut codex).is_empty());
}

#[test]
fn wer_nur_lesen_darf_wird_nicht_um_freigaben_gebeten() {
    let dir = dir();
    let mut codex = begin(CodexOrder {
        approve: false,
        ..order(dir.path())
    });
    assert!(run(&mut codex, 0, dir.path(), "/bin/bash -lc ls").is_empty());
    let params = json!({ "itemId": "f" });
    assert!(ask(&mut codex, 1, "item/fileChange/requestApproval", params).is_empty());
    for reply in sent(&mut codex) {
        assert_eq!(reply["result"]["decision"], "decline");
    }
    let params = json!({ "mode": "form", "serverName": "t", "message": "Allow?", "requestedSchema": { "properties": {} } });
    assert!(ask(&mut codex, 2, "mcpServer/elicitation/request", params).is_empty());
    assert_eq!(only(&mut codex)["result"]["action"], "decline");
    // Mehr Rechte gibt es nie, unbekannte Anfragen auch nicht.
    ask(&mut codex, 3, "item/permissions/requestApproval", json!({}));
    assert_eq!(only(&mut codex)["result"]["permissions"], json!({}));
    ask(&mut codex, 4, "attestation/generate", json!({}));
    assert_eq!(only(&mut codex)["error"]["code"], -32601);
}

#[test]
fn die_begruendung_erreicht_codex_noch_waehrend_der_arbeit() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    run(&mut codex, 0, dir.path(), "/bin/bash -lc 'npm test'");
    let open = codex.take_requests().remove(0);
    let deny = Answer::Deny {
        message: Some("Nimm pnpm".into()),
    };
    codex.answer(&open, &deny).unwrap();
    let lines = sent(&mut codex);
    assert_eq!(lines[0]["method"], "turn/steer");
    assert_eq!(lines[0]["params"]["expectedTurnId"], TURN);
    assert!(
        lines[0]["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Nimm pnpm")
    );
    assert_eq!(lines[1]["result"]["decision"], "decline");

    // Kam der Zusatz zu spät, folgt er als eigene Nachricht.
    codex.line(
        &json!({ "id": lines[0]["id"], "error": { "code": -32600, "message": "no active turn" } }),
    );
    assert!(end(&mut codex, "completed", Value::Null).is_empty());
    let next = only(&mut codex);
    assert_eq!(next["method"], "turn/start");
    assert!(
        next["params"]["input"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Nimm pnpm")
    );
    respond(&mut codex, &next, json!({ "turn": { "id": "d-2" } }));
    assert!(finished(&end(&mut codex, "completed", Value::Null)).0);
}

fn choose(answers: &[(&str, &str)]) -> Answer {
    let answers = answers.iter().map(|(q, a)| (q.to_string(), a.to_string()));
    Answer::Choose {
        answers: answers.collect::<BTreeMap<_, _>>(),
    }
}

#[test]
fn fragen_und_eigene_antworten() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    let asked = |id: &str, question: &str| {
        json!({ "id": id, "header": "Farbe", "question": question, "isOther": true, "isSecret": false,
            "options": [{ "label": "Rot", "description": "warm" }] })
    };
    let questions =
        json!({ "questions": [asked("farbe", "Welche Farbe?"), asked("rand", "Welche Farbe?")] });
    let events = ask(
        &mut codex,
        5,
        "item/tool/requestUserInput",
        questions.clone(),
    );
    let [
        SessionEvent::Question {
            questions: shown, ..
        },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!(shown[1].question, "Welche Farbe? (2)");
    let open = codex.take_requests().remove(0);
    codex
        .answer(
            &open,
            &choose(&[("Welche Farbe?", "Lila"), ("Welche Farbe? (2)", "Rot")]),
        )
        .unwrap();
    assert_eq!(
        only(&mut codex)["result"]["answers"],
        json!({ "farbe": { "answers": ["Lila"] }, "rand": { "answers": ["Rot"] } })
    );

    ask(&mut codex, 6, "item/tool/requestUserInput", questions);
    let open = codex.take_requests().remove(0);
    codex
        .answer(&open, &Answer::Deny { message: None })
        .unwrap();
    let skipped = only(&mut codex);
    let said = &skipped["result"]["answers"]["farbe"]["answers"][0];
    assert!(said.as_str().unwrap().contains("best judgment"));

    // Geheimnisse stünden im Verlauf.
    let mut secret = asked("pw", "Passwort?");
    secret["isSecret"] = json!(true);
    assert!(
        ask(
            &mut codex,
            7,
            "item/tool/requestUserInput",
            json!({ "questions": [secret] })
        )
        .is_empty()
    );
    assert_eq!(only(&mut codex)["result"]["answers"], json!({}));
}

#[test]
fn mcp_server_brauchen_eine_freigabe_und_duerfen_fragen() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    let mut params = json!({
        "mode": "form", "serverName": "kalender", "message": "Allow the kalender MCP server to run tool \"anlegen\"?",
        "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_params": { "titel": "Treffen" } },
        "requestedSchema": { "type": "object", "properties": {} },
    });
    let events = ask(
        &mut codex,
        1,
        "mcpServer/elicitation/request",
        params.clone(),
    );
    let expected = ("mcp__kalender__anlegen", r#"{"titel":"Treffen"}"#, None);
    assert_eq!(approval(&events), expected);
    let open = codex.take_requests().remove(0);
    codex.answer(&open, &Answer::Allow).unwrap();
    assert_eq!(only(&mut codex)["result"]["action"], "accept");
    params["_meta"] = Value::Null;
    ask(
        &mut codex,
        2,
        "mcpServer/elicitation/request",
        params.clone(),
    );
    let open = codex.take_requests().remove(0);
    codex
        .answer(&open, &Answer::Deny { message: None })
        .unwrap();
    assert_eq!(only(&mut codex)["result"]["action"], "decline");

    params["message"] = json!("Wie heißt du?");
    params["requestedSchema"]["properties"] =
        json!({ "name": { "type": "string", "title": "Name" } });
    ask(
        &mut codex,
        3,
        "mcpServer/elicitation/request",
        params.clone(),
    );
    let open = codex.take_requests().remove(0);
    codex
        .answer(&open, &choose(&[("Wie heißt du?", "Mia")]))
        .unwrap();
    let answer = only(&mut codex);
    assert_eq!(answer["result"]["content"], json!({ "name": "Mia" }));
    ask(
        &mut codex,
        4,
        "mcpServer/elicitation/request",
        params.clone(),
    );
    let open = codex.take_requests().remove(0);
    codex
        .answer(&open, &Answer::Deny { message: None })
        .unwrap();
    assert_eq!(only(&mut codex)["result"]["action"], "decline");

    params["mode"] = json!("url");
    assert!(ask(&mut codex, 5, "mcpServer/elicitation/request", params).is_empty());
    assert_eq!(only(&mut codex)["result"]["action"], "decline");
}

#[test]
fn zurueckgezogene_anfragen_verschwinden() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    run(&mut codex, 4, dir.path(), "/bin/bash -lc 'npm test'");
    let events = tell(
        &mut codex,
        "serverRequest/resolved",
        json!({ "requestId": 4 }),
    );
    assert!(
        matches!(&events[..], [SessionEvent::Answered { request_id, .. }] if request_id == "acp-4")
    );
    assert!(
        tell(
            &mut codex,
            "serverRequest/resolved",
            json!({ "requestId": 4 })
        )
        .is_empty()
    );
    run(&mut codex, 5, dir.path(), "/bin/bash -lc 'npm test'");
    let events = end(&mut codex, "interrupted", Value::Null);
    assert!(matches!(&events[0], SessionEvent::Answered { .. }));
    assert_eq!(
        finished(&events),
        (false, "Der Agent hat die Arbeit abgebrochen.")
    );
}

#[test]
fn stoerungen_kommen_einmal_und_das_ende_nennt_den_grund() {
    let dir = dir();
    let mut codex = begin(order(dir.path()));
    let error = |message: &str, retry: bool| json!({ "willRetry": retry, "error": { "message": message, "additionalDetails": "stream disconnected" } });
    assert_eq!(
        tell(&mut codex, "error", error("Reconnecting... 1/5", true)),
        [SessionEvent::Notice {
            message: "stream disconnected".into()
        }]
    );
    assert!(tell(&mut codex, "error", error("Reconnecting... 2/5", true)).is_empty());
    assert!(tell(&mut codex, "error", error("Schluss", false)).is_empty());
    let refused = json!({ "message": "unexpected status 401", "codexErrorInfo": { "httpConnectionFailed": { "httpStatusCode": 401 } } });
    let events = end(&mut codex, "failed", refused.clone());
    assert_eq!(finished(&events), (false, "unexpected status 401"));
    // Ohne eigenes Modell fehlt die Anmeldung.
    let mut codex = begin(CodexOrder {
        own_model: false,
        ..order(dir.path())
    });
    let events = end(&mut codex, "failed", refused);
    assert!(finished(&events).1.contains("codex login"));
}

#[test]
fn meldet_das_restkontingent_nur_wenn_es_sich_aendert() {
    let dir = dir();
    let mut codex = Codex::new(CodexOrder {
        own_model: false,
        ..order(dir.path())
    });
    let hello = only(&mut codex);
    respond(&mut codex, &hello, json!({}));
    let start = sent(&mut codex).remove(1);
    respond(&mut codex, &start, json!({ "thread": { "id": THREAD } }));
    let lines = sent(&mut codex);
    assert_eq!(lines[1]["method"], "account/rateLimits/read");

    let window = |used: f64, minutes: u64, until: i64| json!({ "usedPercent": used, "windowDurationMins": minutes, "resetsAt": until });
    let limits = json!({ "limitId": "codex", "primary": window(38.0, 300, 100), "secondary": window(20.4, 10080, 900) });
    let events = respond(&mut codex, &lines[1], json!({ "rateLimits": limits }));
    let quota = |left: u8, minutes: u64, until: i64| QuotaWindow {
        left,
        minutes: Some(minutes),
        until: Some(until),
    };
    assert_eq!(
        events,
        [SessionEvent::Quota {
            windows: vec![quota(62, 300, 100), quota(80, 10080, 900)]
        }]
    );
    assert_eq!(codex.limited_until(), None);
    let update = |codex: &mut Codex, limits: Value| {
        tell(
            codex,
            "account/rateLimits/updated",
            json!({ "rateLimits": limits }),
        )
    };
    assert!(update(&mut codex, limits).is_empty());
    assert!(
        update(
            &mut codex,
            json!({ "limitId": "codex_mini", "primary": window(1.0, 1, 1) })
        )
        .is_empty()
    );
    // Was fehlt, gilt weiter.
    let events = update(
        &mut codex,
        json!({ "limitId": "codex", "primary": window(100.0, 300, 100), "secondary": null }),
    );
    assert_eq!(
        events,
        [SessionEvent::Quota {
            windows: vec![quota(0, 300, 100), quota(80, 10080, 900)]
        }]
    );
    assert_eq!(codex.limited_until(), Some(100));

    // Mit eigenem Modell gibt es kein Kontingent, und ohne Anmeldung ist das kein Fehler.
    assert!(sent(&mut begin(order(dir.path()))).is_empty());
    let error = json!({ "id": lines[1]["id"], "error": { "code": -32600, "message": "authentication required" } });
    assert!(codex.line(&error).is_empty());
}
