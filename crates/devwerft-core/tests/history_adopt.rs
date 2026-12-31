//! Sitzungen aus dem Terminal übernehmen (ADR-0066). Die Vorlagen in
//! `fixtures/terminal` stammen aus echten Läufen der Agenten mit einem
//! nachgestellten Modell, gekürzt um lange Texte.

use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::flow::{FlowEvent, FlowRequest};
use devwerft_core::harness::{Autonomy, HarnessKind, SessionRequest, build_command};
use devwerft_core::history::adopt::{Offer, adopt, offers};
use devwerft_core::history::{
    Archive, Entry, FlowRecord, FlowStore, HistoryError, HistoryStore, ItemRef, Kind,
    SessionStatus, UsageEntry, UsageLedger,
};

const ASK: &str = "Stelle die CSV-Ausgabe auf Semikolon um";
const ANSWER: &str = "Die CSV-Ausgabe nutzt jetzt ein Semikolon.";

struct Computer {
    dir: tempfile::TempDir,
    project: PathBuf,
}

impl Computer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dunce::canonicalize(dir.path())
            .unwrap()
            .join("mein projekt");
        fs::create_dir(&project).unwrap();
        Self { dir, project }
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    fn template(&self, name: &str) -> String {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/terminal")
            .join(name);
        let plain = self.project.to_string_lossy();
        let project = plain.replace('\\', "\\\\");
        fs::read_to_string(file)
            .unwrap()
            // Eigene Spalte in der Datenbank, also kein JSON.
            .replace("'{PROJECT}'", &format!("'{plain}'"))
            .replace("{PROJECT}", &project)
    }

    fn put(&self, path: &str, text: &str) -> PathBuf {
        let file = self.home().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }

    fn slug(&self) -> String {
        self.project
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect()
    }

    fn claude(&self, template: &str, name: &str) -> PathBuf {
        self.put(
            &format!(".claude/projects/{}/{name}.jsonl", self.slug()),
            &self.template(template),
        )
    }

    fn opencode(&self, template: &str) -> rusqlite::Connection {
        let file = self.put(".local/share/opencode/opencode.db", "");
        let db = rusqlite::Connection::open(file).unwrap();
        db.execute_batch(&self.template(template)).unwrap();
        db
    }

    fn archive(&self) -> Archive {
        let data = self.dir.path().join("app");
        Archive::new(
            &data,
            &data.join("verlauf.sqlite"),
            &data.join("verlauf.json"),
        )
    }

    fn ledger(&self) -> UsageLedger {
        UsageLedger::new(&self.dir.path().join("app/usage.jsonl"))
    }

    fn offers(&self) -> Vec<Offer> {
        offers(&self.home(), &self.project, &self.archive(), &self.ledger()).unwrap()
    }

    fn only_offer(&self, harness: HarnessKind) -> Offer {
        let mut all = self.offers();
        assert_eq!(all.len(), 1, "{all:?}");
        assert_eq!(all[0].harness, harness);
        all.remove(0)
    }

    fn adopt(&self, offer: &Offer) -> devwerft_core::history::SessionRecord {
        adopt(
            &self.home(),
            &self.project,
            offer.harness,
            &offer.id,
            "neu-1",
            2_000_000_000,
        )
        .unwrap()
    }

    /// Angebot, Übernahme und Fortsetzen, wie es für jeden Agenten gelten muss.
    fn check(&self, harness: HarnessKind, tool: &str) -> devwerft_core::history::SessionRecord {
        let offer = self.only_offer(harness);
        assert!(offer.started_at > 1_790_000_000, "{offer:?}");
        let record = self.adopt(&offer);
        assert_eq!(record.id, "neu-1");
        assert_eq!(record.title, offer.title);
        assert_eq!(record.project, self.project);
        assert_eq!(record.status, SessionStatus::Done);
        assert_eq!(record.resume_id.as_deref(), Some(offer.id.as_str()));
        assert_eq!(record.started_at, offer.started_at);
        // Sonst läge Altes mit einer Aufräumregel gleich im Papierkorb.
        assert_eq!(record.updated_at, 2_000_000_000);
        assert!(record.entries.contains(&Entry::Text {
            text: ANSWER.into()
        }));
        assert!(
            record.entries.contains(&Entry::Tool {
                name: tool.into(),
                detail: "ls".into(),
                failed: false
            }),
            "{:?}",
            record.entries
        );
        let tasks = record
            .entries
            .iter()
            .filter(|e| matches!(e, Entry::Task { .. }))
            .count();
        assert_eq!(tasks, if harness == HarnessKind::Claude { 2 } else { 1 });
        assert!(matches!(record.entries.last(), Some(Entry::Notice { .. })));
        // Der Agent nimmt die ID zum Fortsetzen an.
        build_command(&SessionRequest {
            harness,
            workdir: self.project.clone(),
            task: "Weiter".into(),
            attachments: Default::default(),
            autonomy: Autonomy::Autonomous,
            resume: record.resume_id.clone(),
            ask: false,
            steerable: false,
        })
        .unwrap();
        // Einmal übernommen, wird sie nicht noch einmal angeboten, auch nicht
        // aus dem Papierkorb.
        let archive = self.archive();
        HistoryStore::new(&self.dir.path().join("app/history"))
            .save(&record)
            .unwrap();
        assert!(self.offers().is_empty());
        let item = ItemRef {
            kind: Kind::Session,
            id: "neu-1".into(),
        };
        archive.discard(&item).unwrap();
        assert!(self.offers().is_empty());
        record
    }
}

#[test]
fn claude_code() {
    let c = Computer::new();
    c.claude("claude.jsonl", "a");
    // `claude -p` startet ein Programm, kein Mensch.
    c.claude("claude-headless.jsonl", "b");
    let record = c.check(HarnessKind::Claude, "Bash");
    assert_eq!(record.title, ASK);
    assert_eq!(record.model.as_deref(), Some("claude-opus-5-6"));
    assert!(record.cost_usd.is_some_and(|c| c > 0.005 && c < 0.006));
}

#[test]
fn claude_code_ohne_eingefuegtes_und_unteragenten() {
    let c = Computer::new();
    let line = |extra: &str, content: &str| {
        format!(
            r#"{{"type":"user","sessionId":"s-1","entrypoint":"cli","cwd":{:?},"timestamp":"2026-12-01T10:00:00Z"{extra},"message":{{"role":"user","content":{content:?}}}}}"#,
            c.project.to_string_lossy()
        )
    };
    let call = r#"{"type":"assistant","sessionId":"s-1","timestamp":"2026-12-01T10:01:00Z","message":{"role":"assistant","model":"<synthetic>","content":[{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"src/a.rs"}}]}}"#;
    let failed = r#"{"type":"user","sessionId":"s-1","timestamp":"2026-12-01T10:02:00Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":"nein"}]}}"#;
    let text = [
        "kein json".to_string(),
        line("", "<command-name>/model</command-name>"),
        line(r#","isMeta":true"#, "Interner Hinweis"),
        line(r#","isSidechain":true"#, "Auftrag an Unteragent"),
        line("", "Der echte Auftrag"),
        call.into(),
        failed.into(),
        line(r#","isCompactSummary":true"#, "Zusammenfassung"),
        line("", "<div>Warum bricht das um?</div>"),
    ]
    .join("\n");
    c.put(&format!(".claude/projects/{}/x.jsonl", c.slug()), &text);
    let offer = c.only_offer(HarnessKind::Claude);
    assert_eq!(offer.title, "Der echte Auftrag");
    let record = c.adopt(&offer);
    assert_eq!(record.model, None);
    assert_eq!(
        record.entries[..3],
        [
            Entry::Task {
                text: "Der echte Auftrag".into(),
                files: Vec::new(),
                checkpoint: None,
            },
            Entry::Tool {
                name: "Edit".into(),
                detail: "src/a.rs".into(),
                failed: true
            },
            Entry::Task {
                text: "<div>Warum bricht das um?</div>".into(),
                files: Vec::new(),
                checkpoint: None,
            },
        ]
    );
}

#[test]
fn codex() {
    let c = Computer::new();
    c.put(
        ".codex/sessions/2026/12/23/rollout-a.jsonl",
        &c.template("codex.jsonl"),
    );
    c.put(
        ".codex/sessions/2026/12/22/rollout-b.jsonl",
        &c.template("codex-headless.jsonl"),
    );
    let record = c.check(HarnessKind::Codex, "Bash");
    assert_eq!(record.title, ASK);
    assert_eq!(record.model.as_deref(), Some("mock"));
}

#[test]
fn codex_patches_und_fehlschlaege() {
    let c = Computer::new();
    let meta = format!(
        r#"{{"timestamp":"2026-12-01T10:00:00Z","type":"session_meta","payload":{{"id":"c-1","cwd":{:?},"source":"vscode"}}}}"#,
        c.project.to_string_lossy()
    );
    let text = [
        meta.as_str(),
        r##"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md instructions for /p"}]}}"##,
        r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Bau um"}]}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"p","name":"apply_patch","input":"*** Begin Patch\n*** Update File: src/a.rs\n@@\n*** Add File: src/b.rs\n+x\n*** End Patch"}}"#,
        r#"{"type":"response_item","payload":{"type":"local_shell_call","call_id":"q","action":{"command":["cargo","test"]}}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"q","output":"Process exited with code 101\nOutput:"}}"#,
    ]
    .join("\n");
    c.put(".codex/sessions/2026/12/01/rollout-a.jsonl", &text);
    let record = c.adopt(&c.only_offer(HarnessKind::Codex));
    assert_eq!(record.title, "Bau um");
    let tool = |name: &str, detail: &str, failed| Entry::Tool {
        name: name.into(),
        detail: detail.into(),
        failed,
    };
    assert_eq!(
        record.entries[1..3],
        [
            tool("Edit", "src/a.rs, src/b.rs", false),
            tool("Bash", "cargo test", true)
        ]
    );
}

#[test]
fn gemini() {
    let c = Computer::new();
    c.put(
        ".gemini/tmp/demo/.project_root",
        &c.project.to_string_lossy(),
    );
    c.put(".gemini/tmp/anderes/.project_root", "/anderswo");
    for place in ["demo", "anderes"] {
        c.put(
            &format!(".gemini/tmp/{place}/chats/session-1.jsonl"),
            &c.template("gemini.jsonl"),
        );
    }
    let record = c.check(HarnessKind::Gemini, "run_shell_command");
    assert_eq!(record.title, "bitte ls");
    // Jede Nachricht zählt einmal, obwohl die Datei mehrere Fassungen enthält.
    let tools = record
        .entries
        .iter()
        .filter(|e| matches!(e, Entry::Tool { .. }))
        .count();
    assert_eq!(tools, 1);
}

#[test]
fn gemini_aeltere_ablage() {
    use sha2::{Digest, Sha256};
    let c = Computer::new();
    let hash: String = Sha256::digest(c.project.to_string_lossy().as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let text = r#"{"sessionId":"g-1","messages":[
        {"id":"1","type":"user","timestamp":"2026-01-01T10:00:00Z","content":"Alte Frage"},
        {"id":"2","type":"gemini","timestamp":"2026-01-01T10:01:00Z","content":"Alte Antwort"}]}"#;
    c.put(&format!(".gemini/tmp/{hash}/chats/session-1.json"), text);
    let record = c.adopt(&c.only_offer(HarnessKind::Gemini));
    assert_eq!(record.title, "Alte Frage");
    assert_eq!(record.resume_id.as_deref(), Some("g-1"));
}

#[test]
fn qwen() {
    let c = Computer::new();
    c.put(
        &format!(".qwen/projects/{}/chats/a.jsonl", c.slug()),
        &c.template("qwen.jsonl"),
    );
    let record = c.check(HarnessKind::Qwen, "run_shell_command");
    assert_eq!(record.model.as_deref(), Some("mock"));
}

#[test]
fn kimi() {
    let c = Computer::new();
    let session = c.home().join(".kimi-code/sessions/wd_demo_1/session_abc-1");
    let index = |dir: &Path, id: &str| {
        serde_json::json!({ "sessionId": id, "sessionDir": dir, "workDir": c.project }).to_string()
    };
    // Ein Eintrag außerhalb der Ablage wird nicht gelesen.
    let outside = c.home().join("woanders/session_x");
    c.put(
        ".kimi-code/session_index.jsonl",
        &format!(
            "{}\n{}\n",
            index(&session, "session_abc-1"),
            index(&outside, "session_x")
        ),
    );
    for dir in [
        ".kimi-code/sessions/wd_demo_1/session_abc-1",
        "woanders/session_x",
    ] {
        c.put(
            &format!("{dir}/agents/main/wire.jsonl"),
            &c.template("kimi.jsonl"),
        );
    }
    let record = c.check(HarnessKind::Kimi, "Bash");
    assert_eq!(record.resume_id.as_deref(), Some("session_abc-1"));
    assert_eq!(record.title, ASK);
}

#[test]
fn opencode_1() {
    let c = Computer::new();
    let db = c.opencode("opencode1.sql");
    // Die Vorlage stammt aus `opencode run`, also nicht von einem Menschen.
    assert!(c.offers().is_empty());
    db.execute("UPDATE session SET permission = NULL", [])
        .unwrap();
    let record = c.check(HarnessKind::OpenCode, "bash");
    assert_eq!(record.model.as_deref(), Some("mock"));
}

#[test]
fn opencode_2() {
    let c = Computer::new();
    let db = c.opencode("opencode2.sql");
    // Drei Läufe, nur im letzten kommt ein Werkzeug vor.
    db.execute(
        "DELETE FROM session_v2 WHERE id NOT IN
           (SELECT session_id FROM session_part WHERE type = 'tool')",
        [],
    )
    .unwrap();
    let record = c.check(HarnessKind::OpenCode, "shell");
    assert_eq!(record.title, "bitte ls");
}

#[test]
fn eigene_laeufe_werden_nicht_angeboten() {
    let c = Computer::new();
    c.put(
        &format!(".qwen/projects/{}/chats/a.jsonl", c.slug()),
        &c.template("qwen.jsonl"),
    );
    let offer = c.only_offer(HarnessKind::Qwen);

    let request: FlowRequest = serde_json::from_value(serde_json::json!({
        "harness": "qwen", "workdir": c.project, "goal": "x", "autonomy": "careful",
    }))
    .unwrap();
    let flows = FlowStore::new(&c.dir.path().join("app/flows"));
    let mut flow = FlowRecord::new("f1", &request, "x", offer.started_at - 60);
    flow.apply(&FlowEvent::Plan { text: "x".into() }, offer.updated_at + 60);
    flows.save(&flow).unwrap();
    assert!(c.offers().is_empty(), "Teil eines Ablaufs");
    flows.delete("f1").unwrap();
    assert_eq!(c.offers().len(), 1);

    c.ledger()
        .record(&UsageEntry {
            at: offer.updated_at + 1,
            project: c.project.clone(),
            harness: HarnessKind::Qwen,
            model: None,
            cost_usd: None,
            tokens: None,
            kind: Some("ideas".into()),
            phases: Default::default(),
        })
        .unwrap();
    assert!(c.offers().is_empty(), "Lauf von DEVwerft");
}

#[test]
fn nur_das_eigene_projekt_und_nichts_erfundenes() {
    let c = Computer::new();
    assert!(c.offers().is_empty());
    // `a-b` und `a b` haben denselben Ordnernamen, der Pfad in der Datei zählt.
    let text = c
        .template("claude.jsonl")
        .replace("mein projekt", "mein-projekt");
    assert!(text.contains("mein-projekt"));
    c.put(&format!(".claude/projects/{}/a.jsonl", c.slug()), &text);
    assert!(c.offers().is_empty());
    let foreign = adopt(
        &c.home(),
        &c.project,
        HarnessKind::Claude,
        "5ee8c2c8-6f9b-4cf8-9139-101b102d4270",
        "neu",
        1,
    );
    assert!(matches!(foreign, Err(HistoryError::NotFound)));
}
