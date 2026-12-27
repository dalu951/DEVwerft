//! Verhaltenstests für Codex, Kimi Code, OpenCode, Gemini CLI (ADR-0017)
//! und Antigravity CLI (ADR-0093):
//! Befehlsaufbau je Freiheitsstufe, Modell-Backends und das Lesen echter
//! Ausgaben. Die Ausgaben unter `fixtures/streams` stammen aus echten Läufen
//! der CLIs (Codex 0.179, Kimi Code 2.9, OpenCode 1.19 und 2.6, Gemini CLI 0.74,
//! Antigravity CLI 1.6)
//! gegen ein Test-Modell.

use devwerft_core::harness::{
    Autonomy, HarnessKind, OPENCODE_CONFIG, SessionEvent, SessionRequest, StreamFormat,
    StreamParser, Tokens, WORKFLOW_PROMPT, build_command, build_command_with,
};
use devwerft_core::models::{ApiKind, HarnessEnv, ModelError, ModelProfile, harness_env};
use serde_json::{Value, json};

fn request(kind: HarnessKind, autonomy: Autonomy) -> SessionRequest {
    SessionRequest {
        harness: kind,
        workdir: std::env::temp_dir(),
        task: "Füge eine Funktion add hinzu".into(),
        autonomy,
        resume: None,
        ask: false,
        steerable: false,
        attachments: Default::default(),
    }
}

fn args(kind: HarnessKind, autonomy: Autonomy) -> Vec<String> {
    build_command(&request(kind, autonomy)).unwrap().args
}

fn has_pair(args: &[String], a: &str, b: &str) -> bool {
    args.windows(2).any(|w| w[0] == a && w[1] == b)
}

fn profile(api: ApiKind) -> ModelProfile {
    ModelProfile {
        id: "xeon".into(),
        name: "Xeon".into(),
        api,
        base_url: "https://models.example.org/v1".into(),
        model: "qwen3-coder".into(),
        subscription: true,
        check: None,
        images: None,
    }
}

// ---------- Codex ----------

#[test]
fn codex_laeuft_als_exec_mit_json_und_sandbox_je_stufe() {
    let cmd = build_command(&request(HarnessKind::Codex, Autonomy::ReadOnly)).unwrap();
    assert_eq!(cmd.program, "codex");
    assert_eq!(cmd.args[0], "exec");
    assert!(cmd.args.contains(&"--json".to_string()));
    assert!(has_pair(&cmd.args, "--sandbox", "read-only"));
    assert!(has_pair(&cmd.args, "-c", "approval_policy=\"never\""));

    let careful = args(HarnessKind::Codex, Autonomy::Careful);
    assert!(has_pair(&careful, "--sandbox", "workspace-write"));
    assert!(!careful.contains(&"--approve-for-me".to_string()));

    let auto = args(HarnessKind::Codex, Autonomy::Autonomous);
    assert!(has_pair(&auto, "--sandbox", "workspace-write"));
    assert!(!auto.iter().any(|a| a.contains("dangerously")));
}

/// Codex lehnt `--approve-for-me` zusammen mit `--sandbox` ab. Allein lässt es
/// freigegebene Befehle außerhalb der Sandbox laufen, also auch außerhalb des
/// Projekts schreiben (nachgestellt mit 0.180.0).
#[test]
fn codex_selbststaendig_startet_und_verlaesst_das_projekt_nicht() {
    let mut req = request(HarnessKind::Codex, Autonomy::Autonomous);
    for resume in [None, Some("01a28a60-ce1d-7282-bbf9-f855ec9e4ced".into())] {
        req.resume = resume;
        let auto = build_command(&req).unwrap().args;
        assert!(has_pair(&auto, "--sandbox", "workspace-write"));
        assert!(has_pair(&auto, "-c", "approval_policy=\"never\""));
        assert!(!auto.contains(&"--approve-for-me".to_string()));
        assert!(!auto.iter().any(|a| a.contains("approvals")));
    }
}

#[test]
fn codex_aufgabe_steht_hinter_doppelstrich_und_arbeitsweise_als_anweisung() {
    let mut req = request(HarnessKind::Codex, Autonomy::Careful);
    req.task = "--dangerously-bypass-approvals-and-sandbox".into();
    let cmd = build_command(&req).unwrap();
    let n = cmd.args.len();
    assert_eq!(cmd.args[n - 2], "--");
    assert_eq!(
        cmd.args[n - 1],
        "--dangerously-bypass-approvals-and-sandbox"
    );
    let instructions = cmd
        .args
        .iter()
        .find(|a| a.starts_with("developer_instructions="))
        .unwrap();
    // Gültige TOML-Zeichenkette: Zeilenumbrüche maskiert, keine rohen.
    assert!(instructions.contains("\\n2. Search first"));
    assert!(!instructions.contains('\n'));
}

#[test]
fn codex_fortsetzen_steht_vor_der_aufgabe() {
    let mut req = request(HarnessKind::Codex, Autonomy::Careful);
    req.resume = Some("01a28a60-ce1d-7282-bbf9-f855ec9e4ced".into());
    let cmd = build_command(&req).unwrap();
    let resume = cmd.args.iter().position(|a| a == "resume").unwrap();
    assert_eq!(cmd.args[resume + 1], "01a28a60-ce1d-7282-bbf9-f855ec9e4ced");
    let dashes = cmd.args.iter().position(|a| a == "--").unwrap();
    assert!(resume < dashes);
}

#[test]
fn codex_modell_backend_nutzt_eigenen_anbieter_und_schluessel_per_variable() {
    let env = harness_env(HarnessKind::Codex, &profile(ApiKind::OpenAi), "sk-geheim").unwrap();
    assert_eq!(env.get("DEVWERFT_MODEL_KEY"), Some("sk-geheim"));
    assert!(!env.args.iter().any(|a| a.contains("sk-geheim")));

    let cmd = build_command_with(&request(HarnessKind::Codex, Autonomy::Careful), &env).unwrap();
    assert!(has_pair(&cmd.args, "--model", "qwen3-coder"));
    assert!(has_pair(&cmd.args, "-c", "model_provider=\"devwerft\""));
    let provider = cmd
        .args
        .iter()
        .find(|a| a.starts_with("model_providers.devwerft="))
        .unwrap();
    assert!(provider.contains("base_url=\"https://models.example.org/v1\""));
    assert!(provider.contains("wire_api=\"responses\""));
    assert!(provider.contains("env_key=\"DEVWERFT_MODEL_KEY\""));
    assert_eq!(cmd.env.get("DEVWERFT_MODEL_KEY"), Some("sk-geheim"));
    // Backend-Argumente stehen vor der Aufgabe.
    let model = cmd.args.iter().position(|a| a == "--model").unwrap();
    assert!(model < cmd.args.iter().position(|a| a == "--").unwrap());
    assert!(!cmd.args.iter().any(|a| a.contains("sk-geheim")));

    assert!(matches!(
        harness_env(HarnessKind::Codex, &profile(ApiKind::Anthropic), "k"),
        Err(ModelError::Incompatible { .. })
    ));
}

#[test]
fn codex_fragt_ueber_den_app_server() {
    let env = harness_env(HarnessKind::Codex, &profile(ApiKind::OpenAi), "sk-geheim").unwrap();
    let start = |autonomy, env: &HarnessEnv| {
        let mut req = request(HarnessKind::Codex, autonomy);
        req.ask = true;
        let cmd = build_command_with(&req, env).unwrap();
        (cmd.args, cmd.codex.unwrap())
    };
    let (args, order) = start(Autonomy::Careful, &env);
    assert_eq!(args[0], "app-server");
    // `--model` und `--sandbox` kennt der App Server nicht.
    assert!(has_pair(&args, "-c", "model=\"qwen3-coder\""), "{args:?}");
    assert!(
        !args
            .iter()
            .any(|a| a.starts_with("--") || a.contains("sk-geheim"))
    );
    assert!(
        args.iter()
            .any(|a| a.starts_with("model_providers.devwerft="))
    );
    assert_eq!(
        (order.policy, order.sandbox),
        ("untrusted", "workspace-write")
    );
    assert!(order.approve && order.own_model);

    let (_, order) = start(Autonomy::Autonomous, &HarnessEnv::default());
    assert_eq!(
        (order.policy, order.sandbox),
        ("on-request", "workspace-write")
    );
    assert!(!order.own_model);
    let (_, order) = start(Autonomy::ReadOnly, &env);
    assert_eq!((order.policy, order.sandbox), ("never", "read-only"));
    assert!(!order.approve);
}

#[test]
fn qwen_und_gemini_fragen_ueber_acp() {
    let start = |kind, autonomy| {
        let mut req = request(kind, autonomy);
        req.ask = true;
        build_command(&req).unwrap()
    };
    for (autonomy, mode) in [
        (Autonomy::ReadOnly, "default"),
        (Autonomy::Careful, "auto-edit"),
        (Autonomy::Autonomous, "yolo"),
    ] {
        let cmd = start(HarnessKind::Qwen, autonomy);
        assert_eq!(cmd.args[0], "--acp");
        // Ohne Angabe gälte bis zum Umstellen eine freiere Stufe.
        assert!(has_pair(&cmd.args, "--approval-mode", mode));
        let read_only = autonomy == Autonomy::ReadOnly;
        for tool in ["write_file", "edit", "run_shell_command"] {
            assert_eq!(has_pair(&cmd.args, "--exclude-tools", tool), read_only);
        }
        let order = cmd.acp.unwrap();
        assert_eq!(order.mode, Some(mode));
        assert!(order.ask && order.approve != read_only);
        let task = order.prompt[0]["text"].as_str().unwrap();
        assert!(task.contains(WORKFLOW_PROMPT));
    }
    let cmd = start(HarnessKind::Gemini, Autonomy::Careful);
    assert_eq!(cmd.args, ["--acp", "--skip-trust"]);
    assert_eq!(cmd.env.get("GEMINI_TELEMETRY_ENABLED"), Some("false"));
    let order = cmd.acp.unwrap();
    assert_eq!(order.mode, Some("autoEdit"));
    // Hier entscheidet der Mensch, auch über Baudateien.
    assert!(order.ask && order.approve && !order.edits);
}

// ---------- Kimi Code ----------

const KIMI_OFF: &str = "KIMI_CODE_TOOLS_DISABLED";

#[test]
fn kimi_bekommt_je_stufe_seine_grenzen() {
    let start = |autonomy, ask| {
        let mut req = request(HarnessKind::Kimi, autonomy);
        req.ask = ask;
        let cmd = build_command(&req).unwrap();
        let off = cmd.env.get(KIMI_OFF).unwrap_or_default();
        let off: Vec<String> = off.split(',').map(str::to_string).collect();
        assert_eq!(cmd.args, ["acp"]);
        (cmd.acp.unwrap(), off)
    };
    let has = |off: &[String], tool: &str| off.iter().any(|t| t == tool);

    // Der Plan-Modus hielte Unteragenten nicht vom Schreiben ab.
    for ask in [false, true] {
        let (order, off) = start(Autonomy::ReadOnly, ask);
        for tool in ["Write", "Edit", "Bash", "Agent", "AgentSwarm", "mcp__*"] {
            assert!(has(&off, tool), "{tool}");
        }
        assert_eq!(has(&off, "AskUserQuestion"), !ask);
        assert_eq!(order.mode, Some("default"));
        assert!(!order.approve);
    }
    let (order, off) = start(Autonomy::Careful, false);
    assert!(has(&off, "Bash") && !has(&off, "Write"));
    assert!(!order.ask && !order.approve);
    let (order, off) = start(Autonomy::Careful, true);
    assert_eq!(off, [""]);
    assert!(order.ask && order.approve);
    // „auto“ stellte keine Fragen.
    assert_eq!(start(Autonomy::Autonomous, true).0.mode, Some("yolo"));
}

#[test]
fn kimi_arbeitet_ohne_rueckfragen_selbststaendig_wie_bisher() {
    let cmd = build_command(&request(HarnessKind::Kimi, Autonomy::Autonomous)).unwrap();
    assert_eq!(cmd.program, "kimi");
    assert!(cmd.acp.is_none() && cmd.env.get(KIMI_OFF).is_none());
    assert!(cmd.args[0].starts_with("--prompt="));
    assert!(cmd.args[0].contains(WORKFLOW_PROMPT));
    assert!(cmd.args[0].ends_with("Task:\nFüge eine Funktion add hinzu"));
    assert!(has_pair(&cmd.args, "--output-format", "stream-json"));
    // Kimi lehnt --yolo/--auto/--plan zusammen mit --prompt ab.
    for flag in ["--yolo", "--auto", "--plan"] {
        assert!(!cmd.args.contains(&flag.to_string()));
    }
    assert_eq!(cmd.env.get("KIMI_DISABLE_TELEMETRY"), Some("1"));
}

#[test]
fn kimi_fortsetzen_ohne_arbeitsweise_erneut() {
    let mut req = request(HarnessKind::Kimi, Autonomy::Autonomous);
    req.resume = Some("session_c09a25cd-64ee-4ea6-b84b-f644f68cc016".into());
    req.task = "--weiter".into();
    let cmd = build_command(&req).unwrap();
    // Nur so lässt sich vorher prüfen, ob die Unterhaltung alle Werkzeuge kennt.
    assert_eq!(cmd.args, ["acp"]);
    let order = cmd.acp.unwrap();
    assert_eq!(order.resume, req.resume);
    assert_eq!(order.mode, Some("yolo"));
    assert!(!order.ask && !order.approve);
    assert_eq!(
        order.prompt,
        [json!({ "type": "text", "text": "--weiter" })]
    );
}

#[test]
fn kimi_nimmt_openai_und_anthropic_profile() {
    let env = harness_env(HarnessKind::Kimi, &profile(ApiKind::OpenAi), "sk-1").unwrap();
    assert_eq!(env.get("KIMI_MODEL_NAME"), Some("qwen3-coder"));
    assert_eq!(env.get("KIMI_MODEL_API_KEY"), Some("sk-1"));
    assert_eq!(env.get("KIMI_MODEL_PROVIDER_TYPE"), Some("openai"));
    assert_eq!(
        env.get("KIMI_MODEL_BASE_URL"),
        Some("https://models.example.org/v1")
    );
    let anthropic = harness_env(HarnessKind::Kimi, &profile(ApiKind::Anthropic), "k").unwrap();
    assert_eq!(anthropic.get("KIMI_MODEL_PROVIDER_TYPE"), Some("anthropic"));
}

// ---------- OpenCode ----------

fn opencode_config(cmd: &devwerft_core::harness::HarnessCommand) -> Value {
    serde_json::from_str(cmd.env.get(OPENCODE_CONFIG).unwrap()).unwrap()
}

#[test]
fn opencode_freigaben_gehen_als_laufzeit_konfiguration_mit() {
    let read = build_command(&request(HarnessKind::OpenCode, Autonomy::ReadOnly)).unwrap();
    assert_eq!(read.program, "opencode");
    assert_eq!(&read.args[..3], ["run", "--format", "json"]);
    assert!(has_pair(&read.args, "--agent", "plan"));
    let config = opencode_config(&read);
    assert_eq!(config["permission"]["edit"], "deny");
    assert_eq!(config["permission"]["bash"], "deny");
    assert_eq!(config["share"], "disabled");

    let careful = build_command(&request(HarnessKind::OpenCode, Autonomy::Careful)).unwrap();
    assert_eq!(opencode_config(&careful)["permission"]["edit"], "allow");
    assert_eq!(opencode_config(&careful)["permission"]["bash"], "deny");

    let auto = build_command(&request(HarnessKind::OpenCode, Autonomy::Autonomous)).unwrap();
    assert!(auto.args.contains(&"--auto".to_string()));
    assert!(opencode_config(&auto).get("permission").is_none());

    let n = read.args.len();
    assert_eq!(read.args[n - 2], "--");
    assert!(read.args[n - 1].ends_with("Füge eine Funktion add hinzu"));
}

#[test]
fn opencode_modell_backend_und_freigaben_werden_zusammengefuehrt() {
    let env = harness_env(HarnessKind::OpenCode, &profile(ApiKind::OpenAi), "sk-oc").unwrap();
    let cmd = build_command_with(&request(HarnessKind::OpenCode, Autonomy::Careful), &env).unwrap();
    let config = opencode_config(&cmd);
    let provider = &config["provider"]["devwerft"];
    assert_eq!(provider["npm"], "@ai-sdk/openai-compatible");
    assert_eq!(
        provider["options"]["baseURL"],
        "https://models.example.org/v1"
    );
    assert_eq!(provider["options"]["apiKey"], "{env:DEVWERFT_MODEL_KEY}");
    assert_eq!(config["model"], "devwerft/qwen3-coder");
    assert_eq!(config["permission"]["bash"], "deny");
    assert_eq!(cmd.env.get("DEVWERFT_MODEL_KEY"), Some("sk-oc"));
    assert!(!cmd.env.get(OPENCODE_CONFIG).unwrap().contains("sk-oc"));
    // Nur eine Konfigurationsvariable.
    assert_eq!(
        cmd.env
            .set
            .iter()
            .filter(|(k, _)| k == OPENCODE_CONFIG)
            .count(),
        1
    );

    let mut anthropic = profile(ApiKind::Anthropic);
    anthropic.base_url = "https://models.example.org".into();
    let env = harness_env(HarnessKind::OpenCode, &anthropic, "k").unwrap();
    let config: Value = serde_json::from_str(env.get(OPENCODE_CONFIG).unwrap()).unwrap();
    assert_eq!(config["provider"]["devwerft"]["npm"], "@ai-sdk/anthropic");
    assert_eq!(
        config["provider"]["devwerft"]["options"]["baseURL"],
        "https://models.example.org/v1"
    );
}

// ---------- Gemini CLI ----------

#[test]
fn gemini_schreibt_ueber_acp_und_liest_mit_prompt_in_einem_argument() {
    let read = args(HarnessKind::Gemini, Autonomy::ReadOnly);
    assert!(has_pair(&read, "--approval-mode", "plan"));
    assert!(has_pair(&read, "--output-format", "stream-json"));
    assert!(read.contains(&"--skip-trust".to_string()));

    let mut req = request(HarnessKind::Gemini, Autonomy::ReadOnly);
    req.task = "--weiter".into();
    req.resume = Some("0923fb27-1c50-4fb0-a4e2-48129bebf030".into());
    let cmd = build_command(&req).unwrap();
    assert_eq!(cmd.args[0], "--prompt=--weiter");
    assert!(has_pair(
        &cmd.args,
        "--resume",
        "0923fb27-1c50-4fb0-a4e2-48129bebf030"
    ));
    assert_eq!(cmd.env.get("GEMINI_TELEMETRY_ENABLED"), Some("false"));

    // Baudateien schreibt es nur mit Erlaubnis, die gibt die App (ADR-0112).
    for (autonomy, mode) in [
        (Autonomy::Careful, "autoEdit"),
        (Autonomy::Autonomous, "yolo"),
    ] {
        for ask in [false, autonomy == Autonomy::Autonomous] {
            let mut req = request(HarnessKind::Gemini, autonomy);
            req.ask = ask;
            let order = build_command(&req).unwrap().acp.unwrap();
            assert_eq!(order.mode, Some(mode));
            assert!(order.edits && !order.ask && !order.approve);
        }
    }
}

#[test]
fn gemini_nimmt_keine_eigenen_modell_backends() {
    let err = harness_env(HarnessKind::Gemini, &profile(ApiKind::OpenAi), "k").unwrap_err();
    assert_eq!(err, ModelError::OwnLoginOnly("Gemini CLI".into()));
}

// ---------- Antigravity CLI ----------

fn agy_rules(args: &[String]) -> Value {
    let at = args.iter().position(|a| a == "--settings").unwrap();
    serde_json::from_str(&args[at + 1]).unwrap()
}

fn agy_task(line: &str) -> String {
    let line: Value = serde_json::from_str(line).unwrap();
    assert_eq!(line["event"], "user");
    line["message"]["content"].as_str().unwrap().to_string()
}

#[test]
fn antigravity_bekommt_je_stufe_eigene_regeln_und_den_auftrag_ueber_stdin() {
    let kind = HarnessKind::Antigravity;
    assert_eq!((kind.program(), kind.ecc_target()), ("agy", "antigravity"));
    let read = args(kind, Autonomy::ReadOnly);
    let deny = agy_rules(&read)["permissions"]["deny"].clone();
    for rule in ["write_file(*)", "command(*)", "unsandboxed(*)", "mcp(*)"] {
        assert!(deny.as_array().unwrap().contains(&json!(rule)), "{rule}");
    }
    assert!(!read.contains(&"--mode".to_string()));

    let careful = args(kind, Autonomy::Careful);
    assert!(has_pair(&careful, "--mode", "accept-edits"));
    let deny = agy_rules(&careful)["permissions"]["deny"].clone();
    assert!(deny.as_array().unwrap().contains(&json!("command(*)")));
    assert!(!deny.as_array().unwrap().contains(&json!("write_file(*)")));

    let free = args(kind, Autonomy::Autonomous);
    let skip = "--dangerously-skip-permissions".to_string();
    assert!(free.contains(&skip) && !careful.contains(&skip) && !read.contains(&skip));
    // Ein gemeinsamer Dienst liefe außerhalb der Abschottung.
    for args in [&read, &careful, &free] {
        assert!(args.contains(&"--no-server".to_string()));
        assert!(has_pair(args, "--input-format", "stream-json"));
    }

    let mut req = request(kind, Autonomy::Careful);
    req.task = "--dangerously-skip-permissions".into();
    let first = build_command(&req).unwrap();
    assert!(!first.args.contains(&skip));
    assert!(agy_task(first.stdin.as_deref().unwrap()).contains(WORKFLOW_PROMPT));
    assert_eq!(first.env.get("AGY_CLI_DISABLE_AUTO_UPDATE"), Some("true"));
    req.resume = Some("5141a26d-b8f6-4515-813b-d94e437c4217".into());
    let later = build_command(&req).unwrap();
    assert_eq!(agy_task(later.stdin.as_deref().unwrap()), skip);
    assert!(has_pair(
        &later.args,
        "--conversation",
        "5141a26d-b8f6-4515-813b-d94e437c4217"
    ));
}

#[test]
fn antigravity_fragt_ueber_acp_aber_nicht_beim_lesen() {
    let start = |autonomy| {
        let mut req = request(HarnessKind::Antigravity, autonomy);
        req.ask = true;
        build_command(&req).unwrap()
    };
    let careful = start(Autonomy::Careful);
    assert_eq!(careful.args, ["acp", "--disable-telemetry"]);
    assert_eq!(careful.acp.unwrap().mode, Some("accept-edits"));
    let free = start(Autonomy::Autonomous);
    assert_eq!(
        free.args,
        [
            "acp",
            "--disable-telemetry",
            "--dangerously-skip-permissions"
        ]
    );
    assert!(free.acp.unwrap().ask);
    // Nur Regeln sperren das Schreiben sicher, und die nimmt ACP nicht an.
    let read = start(Autonomy::ReadOnly);
    assert!(read.acp.is_none() && read.args.contains(&"--settings".to_string()));
}

#[test]
fn antigravity_nimmt_keine_eigenen_modell_backends() {
    let err = harness_env(HarnessKind::Antigravity, &profile(ApiKind::OpenAi), "k").unwrap_err();
    assert_eq!(err, ModelError::OwnLoginOnly("Antigravity CLI".into()));
}

/// Der Agent hört nach einem Schritt auf, für den er fragen müsste, und meldet
/// Erfolg ohne Antwort. Dann geht es mit einem Hinweis weiter.
#[test]
fn antigravity_macht_nach_einer_ablehnung_weiter() {
    let mut parser = StreamParser::new(StreamFormat::Antigravity);
    let mut events = Vec::new();
    let mut replies = Vec::new();
    for line in include_str!("fixtures/streams/antigravity-ablehnung.jsonl").lines() {
        events.extend(parser.line(line));
        replies.extend(parser.take_replies());
    }
    assert_eq!(replies.len(), 1);
    assert!(agy_task(&replies[0]).contains("denied"));
    let id = "0b7ff78a-f4d2-4c91-bc10-41934ee80b10";
    assert_eq!(
        events,
        [
            SessionEvent::Started {
                session_id: id.into(),
                model: None
            },
            SessionEvent::Tool {
                name: "run_command".into(),
                detail: "npm test".into()
            },
            SessionEvent::ToolFailed,
            SessionEvent::Tool {
                name: "write_file".into(),
                detail: "/projekt/a.txt".into()
            },
            SessionEvent::Text {
                text: "Fertig ohne Test.".into()
            },
            SessionEvent::Finished {
                success: true,
                summary: "Fertig ohne Test.".into(),
                session_id: Some(id.into()),
                cost_usd: None,
                tokens: Some(Tokens {
                    input: 3000,
                    output: 171
                })
            }
        ]
    );
}

#[test]
fn antigravity_gilt_ohne_ergebnis_nie_als_fertig() {
    let mut parser = StreamParser::new(StreamFormat::Antigravity);
    let silent = r#"{"event":"result","result":{"status":"SUCCESS","response":"","denied_actions":[{"action":"command"}]}}"#;
    for _ in 0..5 {
        assert!(parser.line(silent).is_empty());
        assert_eq!(parser.take_replies().len(), 1);
    }
    assert!(matches!(
        &parser.line(silent)[0],
        SessionEvent::Finished { success: false, summary, .. } if summary.contains("nicht erlaubt")
    ));
    assert!(parser.take_replies().is_empty());

    let failed = |error: &str| {
        let line = json!({ "event": "result", "result": { "status": "ERROR", "error": error } });
        match &StreamParser::new(StreamFormat::Antigravity).line(&line.to_string())[0] {
            SessionEvent::Finished {
                success: false,
                summary,
                ..
            } => summary.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert!(failed("authentication failed or timed out").contains("agy login"));
    assert_eq!(failed("Modell nicht erreichbar"), "Modell nicht erreichbar");
}

// ---------- Ende von Gemini CLI für Privatkonten ----------

const RETIRED: &str = "IneligibleTierError: This client is no longer supported for Gemini Code Assist for individuals. To continue using Gemini, please migrate to the Antigravity suite of products.\n\nset the GOOGLE_CLOUD_PROJECT";

#[test]
fn gemini_mit_privatkonto_nennt_den_umstieg_statt_eines_anmeldefehlers() {
    let shown = |events: Vec<SessionEvent>| match events.into_iter().last() {
        Some(SessionEvent::Finished {
            success: false,
            summary,
            ..
        }) => assert!(
            summary.contains("Antigravity CLI") && !summary.contains("CLOUD_PROJECT"),
            "{summary}"
        ),
        other => panic!("{other:?}"),
    };
    let long = format!("{}\n{RETIRED}", "at Object.stack (x.js)\n".repeat(100));
    shown(StreamParser::new(StreamFormat::Gemini).finish(false, Some(41), &long));
    let line = json!({ "type": "result", "status": "error", "error": { "message": RETIRED } });
    shown(StreamParser::new(StreamFormat::Gemini).line(&line.to_string()));

    let mut req = request(HarnessKind::Gemini, Autonomy::Careful);
    req.ask = true;
    let mut acp = StreamParser::acp(build_command(&req).unwrap().acp.unwrap());
    acp.take_replies();
    acp.line(r#"{"id":1,"result":{"protocolVersion":1}}"#);
    let error = json!({ "id": 2, "error": { "code": -32000, "message": RETIRED } });
    shown(acp.line(&error.to_string()));
}

// ---------- Ausgaben lesen ----------

fn parse(format: StreamFormat, text: &str) -> Vec<SessionEvent> {
    let mut parser = StreamParser::new(format);
    text.lines().flat_map(|l| parser.line(l)).collect()
}

fn parse_and_finish(format: StreamFormat, text: &str, exit_ok: bool) -> Vec<SessionEvent> {
    let mut parser = StreamParser::new(format);
    let mut events: Vec<_> = text.lines().flat_map(|l| parser.line(l)).collect();
    events.extend(parser.finish(exit_ok, Some(if exit_ok { 0 } else { 1 }), ""));
    events
}

#[test]
fn codex_ausgabe_wird_uebersetzt() {
    let events = parse(
        StreamFormat::Codex,
        include_str!("fixtures/streams/codex-erfolg.jsonl"),
    );
    assert_eq!(
        events[0],
        SessionEvent::Started {
            session_id: "01a28a60-ce1d-7282-bbf9-f855ec9e4ced".into(),
            model: None
        }
    );
    // Die Metadaten-Warnung bleibt im Hintergrund.
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SessionEvent::Notice { .. }))
    );
    assert!(events.contains(&SessionEvent::Tool {
        name: "bash".into(),
        detail: "ls".into()
    }));
    assert!(!events.contains(&SessionEvent::ToolFailed));
    assert_eq!(
        events.last().unwrap(),
        &SessionEvent::Finished {
            success: true,
            summary: "Fertig: zwei Dateien gefunden.".into(),
            session_id: Some("01a28a60-ce1d-7282-bbf9-f855ec9e4ced".into()),
            cost_usd: None,
            tokens: Some(Tokens {
                input: 20,
                output: 10
            })
        }
    );
}

#[test]
fn codex_fehler_und_fehlgeschlagene_befehle_werden_gemeldet() {
    let events = parse(
        StreamFormat::Codex,
        include_str!("fixtures/streams/codex-fehler.jsonl"),
    );
    assert!(events.iter().any(
        |e| matches!(e, SessionEvent::Notice { message } if message.starts_with("Reconnecting"))
    ));
    assert!(matches!(
        events.last().unwrap(),
        SessionEvent::Finished { success: false, summary, .. }
            if summary == "stream disconnected before completion: error sending request"
    ));

    let mut parser = StreamParser::new(StreamFormat::Codex);
    // Warnungen bleiben im Hintergrund, echte Fehler-Elemente nicht.
    assert!(parser.line(r#"{"type":"item.completed","item":{"id":"item_0","type":"error","message":"Exceeded skills context budget.","severity":"warning"}}"#).is_empty());
    assert_eq!(
        parser.line(r#"{"type":"item.completed","item":{"id":"item_9","type":"error","message":"Plugin konnte nicht geladen werden"}}"#),
        [SessionEvent::Notice {
            message: "Plugin konnte nicht geladen werden".into()
        }]
    );
    let failed = parser.line(r#"{"type":"item.completed","item":{"id":"item_1","type":"command_execution","command":"/bin/bash -lc 'cargo test'","aggregated_output":"","exit_code":101,"status":"failed"}}"#);
    assert_eq!(failed, [SessionEvent::ToolFailed]);
    let edit = parser.line(r#"{"type":"item.completed","item":{"id":"item_2","type":"file_change","changes":[{"path":"src/lib.rs","kind":"update"}],"status":"completed"}}"#);
    assert_eq!(
        edit,
        [SessionEvent::Tool {
            name: "edit".into(),
            detail: "src/lib.rs".into()
        }]
    );
    let started = parser.line(r#"{"type":"item.started","item":{"id":"item_3","type":"command_execution","command":"/bin/bash -lc 'cargo test'","status":"in_progress"}}"#);
    assert_eq!(
        started,
        [SessionEvent::Tool {
            name: "bash".into(),
            detail: "cargo test".into()
        }]
    );
}

#[test]
fn kimi_ausgabe_wird_uebersetzt_und_am_ende_abgeschlossen() {
    let events = parse_and_finish(
        StreamFormat::Kimi,
        include_str!("fixtures/streams/kimi-erfolg.jsonl"),
        true,
    );
    assert!(events.contains(&SessionEvent::Text {
        text: "Ich schaue mir die Dateien an.".into()
    }));
    assert!(events.contains(&SessionEvent::Tool {
        name: "Bash".into(),
        detail: "ls".into()
    }));
    assert!(events.contains(&SessionEvent::Started {
        session_id: "session_c09a25cd-64ee-4ea6-b84b-f644f68cc016".into(),
        model: None
    }));
    assert_eq!(
        events.last().unwrap(),
        &SessionEvent::Finished {
            success: true,
            summary: "Fertig: zwei Dateien gefunden.".into(),
            session_id: Some("session_c09a25cd-64ee-4ea6-b84b-f644f68cc016".into()),
            cost_usd: None,
            tokens: None
        }
    );
}

#[test]
fn kimi_abbruch_nutzt_fehlerausgabe() {
    let mut parser = StreamParser::new(StreamFormat::Kimi);
    let events = parser.finish(
        false,
        Some(1),
        "error: Cannot combine --prompt with --yolo.\n",
    );
    assert_eq!(
        events,
        [SessionEvent::Finished {
            success: false,
            summary: "error: Cannot combine --prompt with --yolo.".into(),
            session_id: None,
            cost_usd: None,
            tokens: None
        }]
    );
}

#[test]
fn opencode_ausgabe_wird_uebersetzt() {
    let events = parse_and_finish(
        StreamFormat::OpenCode,
        include_str!("fixtures/streams/opencode-erfolg.jsonl"),
        true,
    );
    assert_eq!(
        events[0],
        SessionEvent::Started {
            session_id: "ses_d759de944ffeFWJKaUU21cngyH".into(),
            model: None
        }
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, SessionEvent::Started { .. }))
            .count(),
        1
    );
    assert!(events.contains(&SessionEvent::Tool {
        name: "bash".into(),
        detail: "ls".into()
    }));
    assert!(matches!(
        events.last().unwrap(),
        SessionEvent::Finished { success: true, summary, session_id: Some(id), .. }
            if summary == "Fertig: zwei Dateien gefunden." && id == "ses_d759de944ffeFWJKaUU21cngyH"
    ));
    // Tokens aller Schritte werden zusammengezählt.
    assert!(matches!(
        events.last().unwrap(),
        SessionEvent::Finished { tokens: Some(t), .. } if *t == Tokens { input: 20, output: 10 }
    ));
}

#[test]
fn opencode_werkzeugfehler_und_fehlerereignisse() {
    let events = parse(
        StreamFormat::OpenCode,
        include_str!("fixtures/streams/opencode-werkzeugfehler.jsonl"),
    );
    let tool = events
        .iter()
        .position(|e| matches!(e, SessionEvent::Tool { name, .. } if name == "edit"))
        .unwrap();
    assert_eq!(events[tool + 1], SessionEvent::ToolFailed);

    let mut parser = StreamParser::new(StreamFormat::OpenCode);
    parser.line(r#"{"type":"error","sessionID":"ses_1","error":{"name":"ProviderAuthError","data":{"message":"Invalid API key"}}}"#);
    let end = parser.finish(true, Some(0), "");
    assert!(matches!(
        &end[0],
        SessionEvent::Finished { success: false, summary, .. } if summary == "Invalid API key"
    ));
}

#[test]
fn opencode_2_ausgabe_wird_uebersetzt() {
    let events = parse_and_finish(
        StreamFormat::OpenCode,
        include_str!("fixtures/streams/opencode2-erfolg.jsonl"),
        true,
    );
    assert!(
        matches!(&events[0], SessionEvent::Started { session_id, .. }
        if session_id == "ses_d5d30df8dffeLjmMzBVDiONPjs")
    );
    assert!(events.contains(&SessionEvent::Tool {
        name: "shell".into(),
        detail: "ls".into()
    }));
    assert!(matches!(
        events.last().unwrap(),
        SessionEvent::Finished { success: true, summary, tokens: Some(t), .. }
            if summary == "Fertig." && *t == Tokens { input: 20, output: 10 }
    ));

    let blocked = parse(
        StreamFormat::OpenCode,
        include_str!("fixtures/streams/opencode2-werkzeugfehler.jsonl"),
    );
    let tool = blocked
        .iter()
        .position(|e| matches!(e, SessionEvent::Tool { name, .. } if name == "write"))
        .unwrap();
    assert_eq!(blocked[tool + 1], SessionEvent::ToolFailed);
}

#[test]
fn opencode_2_meldet_wiederholungen_nur_einmal() {
    let events = parse(
        StreamFormat::OpenCode,
        include_str!("fixtures/streams/opencode2-wiederholung.jsonl"),
    );
    let notices: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, SessionEvent::Notice { .. }))
        .collect();
    assert_eq!(notices.len(), 1);
    assert!(matches!(notices[0], SessionEvent::Notice { message }
        if message.starts_with("ECONNREFUSED")));

    let mut parser = StreamParser::new(StreamFormat::OpenCode);
    parser.line(r#"{"type":"error","sessionID":"ses_1","error":{"type":"provider.free-limit","message":"Free usage limit reached.","status":429}}"#);
    let end = parser.finish(true, Some(0), "");
    assert_eq!(end[0], SessionEvent::Limit { until: None });
    assert!(matches!(
        &end[1],
        SessionEvent::Finished { success: false, summary, .. }
            if summary == "Free usage limit reached."
    ));
    assert_eq!(end.len(), 2);
}

#[test]
fn gemini_ausgabe_setzt_stuecke_zusammen() {
    let events = parse(
        StreamFormat::Gemini,
        include_str!("fixtures/streams/gemini-erfolg.jsonl"),
    );
    assert_eq!(
        events[0],
        SessionEvent::Started {
            session_id: "0923fb27-1c50-4fb0-a4e2-48129bebf030".into(),
            model: Some("mock-model".into())
        }
    );
    // Die Aufgabe selbst (role user) wird nicht als Antwort gezeigt.
    assert!(!events.contains(&SessionEvent::Text {
        text: "Liste die Dateien".into()
    }));
    let text = events
        .iter()
        .position(|e| {
            *e == SessionEvent::Text {
                text: "Ich schaue mir die Dateien an.".into(),
            }
        })
        .unwrap();
    let tool = events
        .iter()
        .position(|e| {
            *e == SessionEvent::Tool {
                name: "run_shell_command".into(),
                detail: "ls".into(),
            }
        })
        .unwrap();
    assert!(text < tool);
    assert_eq!(
        events.last().unwrap(),
        &SessionEvent::Finished {
            success: true,
            summary: "Fertig: zwei Dateien gefunden.".into(),
            session_id: Some("0923fb27-1c50-4fb0-a4e2-48129bebf030".into()),
            cost_usd: None,
            tokens: Some(Tokens {
                input: 20,
                output: 10
            })
        }
    );

    let mut parser = StreamParser::new(StreamFormat::Gemini);
    parser.line(r#"{"type":"tool_use","tool_name":"replace","tool_id":"t1","parameters":{"file_path":"a.rs"}}"#);
    assert_eq!(
        parser
            .line(r#"{"type":"tool_result","tool_id":"t1","status":"error","output":"no match"}"#),
        [SessionEvent::ToolFailed]
    );
    let failed = parser.line(r#"{"type":"result","status":"error","error":{"type":"FatalAuthenticationError","message":"Invalid auth method selected."},"stats":{}}"#);
    assert!(matches!(
        &failed[0],
        SessionEvent::Finished { success: false, summary, .. } if summary == "Invalid auth method selected."
    ));
}

#[test]
fn freiheitsstufen_je_harness() {
    for kind in [
        HarnessKind::Claude,
        HarnessKind::Codex,
        HarnessKind::Kimi,
        HarnessKind::OpenCode,
        HarnessKind::Gemini,
        HarnessKind::Antigravity,
        HarnessKind::Qwen,
    ] {
        assert!(kind.supports(Autonomy::ReadOnly), "{kind:?}");
        assert!(kind.supports(Autonomy::Careful), "{kind:?}");
        assert!(kind.supports(Autonomy::Autonomous), "{kind:?}");
    }
}

#[test]
fn harness_namen_sind_stabil() {
    for (kind, name) in [
        (HarnessKind::Codex, "\"codex\""),
        (HarnessKind::Kimi, "\"kimi\""),
        (HarnessKind::OpenCode, "\"opencode\""),
        (HarnessKind::Gemini, "\"gemini\""),
        (HarnessKind::Antigravity, "\"antigravity\""),
    ] {
        assert_eq!(serde_json::to_string(&kind).unwrap(), name);
        assert_eq!(serde_json::from_str::<HarnessKind>(name).unwrap(), kind);
    }
}

// ---------- Werte aus der Probe (ADR-0057) ----------

fn checked(api: ApiKind, context: u32) -> ModelProfile {
    ModelProfile {
        check: Some(devwerft_core::models::ModelCheck {
            checked_at: "2026-12-23T12:00:00Z".into(),
            server: Default::default(),
            steps: vec![],
            context,
            declared: None,
            first_ms: 300_000,
            speed: 40,
        }),
        ..profile(api)
    }
}

#[test]
fn geprueftes_modell_gibt_jedem_agenten_seine_werte() {
    let own = checked(ApiKind::OpenAi, 64_000);

    let claude = harness_env(
        HarnessKind::Claude,
        &checked(ApiKind::Anthropic, 64_000),
        "k",
    )
    .unwrap();
    assert_eq!(claude.get("CLAUDE_CODE_MAX_CONTEXT_TOKENS"), Some("64000"));
    assert_eq!(claude.get("CLAUDE_CODE_MAX_OUTPUT_TOKENS"), Some("16000"));
    assert_eq!(claude.get("API_TIMEOUT_MS"), Some("900000"));

    let codex = harness_env(HarnessKind::Codex, &own, "k").unwrap();
    assert!(has_pair(&codex.args, "-c", "model_context_window=64000"));
    assert!(
        codex
            .args
            .iter()
            .any(|a| a.ends_with("wire_api=\"responses\",stream_idle_timeout_ms=900000}"))
    );

    let kimi = harness_env(HarnessKind::Kimi, &own, "k").unwrap();
    // Kimi Code hält sonst fast alles frei.
    assert_eq!(kimi.get("KIMI_MODEL_MAX_CONTEXT_SIZE"), Some("50000"));
    let large = harness_env(HarnessKind::Kimi, &checked(ApiKind::OpenAi, 128_000), "k").unwrap();
    assert_eq!(large.get("KIMI_MODEL_MAX_CONTEXT_SIZE"), Some("128000"));

    let opencode = harness_env(HarnessKind::OpenCode, &own, "k").unwrap();
    let config: serde_json::Value =
        serde_json::from_str(opencode.get("OPENCODE_CONFIG_CONTENT").unwrap()).unwrap();
    let provider = &config["provider"]["devwerft"];
    assert_eq!(
        provider["models"]["qwen3-coder"]["limit"]["context"],
        64_000
    );
    assert_eq!(provider["options"]["headerTimeout"], 900_000);

    let qwen = harness_env(HarnessKind::Qwen, &own, "k").unwrap();
    assert_eq!(qwen.get("QWEN_CODE_API_TIMEOUT_MS"), Some("900000"));
    let (name, content) = qwen.defaults.unwrap();
    assert_eq!(name, "QWEN_CODE_SYSTEM_DEFAULTS_PATH");
    assert!(content.contains("\"contextWindowSize\":64000"));
}

#[test]
fn zu_kleiner_kontext_wird_nicht_eingestellt() {
    let env = harness_env(
        HarnessKind::Claude,
        &checked(ApiKind::Anthropic, 4_000),
        "k",
    )
    .unwrap();
    assert_eq!(env.get("CLAUDE_CODE_MAX_CONTEXT_TOKENS"), None);
}
