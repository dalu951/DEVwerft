//! Forschung vor dem geführten Ablauf: mit Attrappen für Agent, Wissen,
//! Skills und den Ludmanager-Server.

use std::cell::RefCell;
use std::sync::atomic::AtomicBool;

use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError, PhaseState};
use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse};
use devwerft_core::research::{
    Knowledge, KnowledgeHit, Ludmanager, LudmanagerStatus, Research, ResearchEvent, ResearchStep,
    Route, SkillSource, SkillState,
};

struct FakeAgent {
    replies: Vec<&'static str>,
    prompts: Vec<String>,
    read_only: Vec<bool>,
}

impl Agent for FakeAgent {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.prompts.push(step.prompt.clone());
        self.read_only.push(step.read_only);
        activity("Grep", "fn search");
        let summary = self.replies.remove(0).to_string();
        Ok(AgentReply {
            success: true,
            summary,
        })
    }
}

struct FakeKnowledge(Result<Vec<KnowledgeHit>, String>);

impl Knowledge for FakeKnowledge {
    fn label(&self) -> &str {
        "Ludmanager"
    }
    fn search(&self, _query: &str, _limit: usize) -> Result<Vec<KnowledgeHit>, String> {
        self.0.clone()
    }
}

#[derive(Default)]
struct FakeSkills {
    installed: RefCell<Vec<String>>,
}

impl SkillSource for FakeSkills {
    fn overview(&self) -> Result<Vec<(String, bool)>, String> {
        Ok(vec![
            ("skill:tdd-workflow".into(), true),
            ("skill:api-design".into(), false),
        ])
    }
    fn install(&self, name: &str) -> Result<(), String> {
        self.installed.borrow_mut().push(name.to_string());
        Ok(())
    }
}

const REPORT: &str = r#"Erkundet.
```json
{"title":"Suche","summary":"Suche über alle Repos mit vorhandenem Git-Modul.",
 "relevant_files":["src/lib.rs"],
 "libraries":[{"name":"serde_json","ecosystem":"cargo"}],
 "skills":[{"name":"tdd-workflow"},{"name":"api-design","reason":"neue Schnittstelle"}],
 "agents":[{"role":"security-reviewer"}],
 "subtasks":[{"title":"Index"},{"title":"Abfrage","depends_on":[1]}],
 "scope":"small"}
```"#;

fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "").unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname=\"x\"\n[dependencies]\nserde_json=\"1\"\n",
    )
    .unwrap();
    dir
}

#[test]
fn forschung_entscheidet_und_installiert_fehlende_skills() {
    let dir = repo();
    let mut agent = FakeAgent {
        replies: vec![REPORT],
        prompts: vec![],
        read_only: vec![],
    };
    let knowledge = FakeKnowledge(Ok(vec![KnowledgeHit {
        title: "Entscheidung: Suche lokal".into(),
        snippet: "Kein Server, alles lokal.".into(),
        score: 0.8,
    }]));
    let skills = FakeSkills::default();
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let outcome = Research {
        agent: &mut agent,
        root: dir.path(),
        knowledge: Some(&knowledge),
        skills: Some(&skills),
        install_skills: true,
        issue: None,
        cancel: &cancel,
    }
    .run("Suche über alle Repos", &mut |e| events.push(e))
    .unwrap();

    assert_eq!(outcome.route, Route::Direct);
    assert!(outcome.report.libraries[0].present);
    assert_eq!(outcome.report.skills[0].state, SkillState::Installed);
    assert_eq!(outcome.report.skills[1].state, SkillState::Added);
    assert_eq!(*skills.installed.borrow(), ["api-design"]);
    // Der Agent erkundet nur lesend und bekommt Bestand und Wissen.
    assert_eq!(agent.read_only, [true]);
    assert!(agent.prompts[0].contains("Kein Server, alles lokal."));
    assert!(agent.prompts[0].contains("Dependencies: serde_json"));

    let done: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            ResearchEvent::Step {
                step,
                state: PhaseState::Done,
                detail,
            } => Some((*step, detail.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(done.len(), 4);
    assert_eq!(done[1].0, ResearchStep::Knowledge);
    assert!(done[1].1.contains("1 Eintrag"));
    assert!(done[3].1.contains("Direkt bauen"));
    assert!(done[3].1.contains("1 Skill nachinstalliert"));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ResearchEvent::Activity { tool, .. } if tool == "Grep"))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ResearchEvent::Report { .. }))
    );
}

#[test]
fn ohne_abo_und_mit_falschem_format_zweite_runde() {
    let dir = repo();
    let mut agent = FakeAgent {
        replies: vec!["Ich habe nachgesehen, alles gut.", REPORT],
        prompts: vec![],
        read_only: vec![],
    };
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let outcome = Research {
        agent: &mut agent,
        root: dir.path(),
        knowledge: None,
        skills: None,
        install_skills: true,
        issue: None,
        cancel: &cancel,
    }
    .run("Suche", &mut |e| events.push(e))
    .unwrap();
    assert_eq!(agent.prompts.len(), 2);
    assert!(agent.prompts[1].contains("ONLY the JSON"));
    assert_eq!(outcome.report.skills[1].state, SkillState::NotAvailable);
    assert!(events.iter().any(|e| matches!(
        e,
        ResearchEvent::Step { step: ResearchStep::Knowledge, state: PhaseState::Skipped, detail }
            if detail.contains("nur mit Abo")
    )));
}

#[test]
fn wissensfehler_haelt_nicht_an_leeres_ziel_schon() {
    let dir = repo();
    let cancel = AtomicBool::new(false);
    let knowledge = FakeKnowledge(Err("Für den Ludmanager fehlt ein aktives Abo.".into()));
    let mut agent = FakeAgent {
        replies: vec![REPORT],
        prompts: vec![],
        read_only: vec![],
    };
    let mut events = Vec::new();
    assert!(
        Research {
            agent: &mut agent,
            root: dir.path(),
            knowledge: Some(&knowledge),
            skills: None,
            install_skills: false,
            issue: None,
            cancel: &cancel,
        }
        .run("Suche", &mut |e| events.push(e))
        .is_ok()
    );
    assert!(events.iter().any(|e| matches!(
        e,
        ResearchEvent::Step { state: PhaseState::Skipped, detail, .. } if detail.contains("Abo")
    )));

    let mut agent = FakeAgent {
        replies: vec![],
        prompts: vec![],
        read_only: vec![],
    };
    let mut events = Vec::new();
    let err = Research {
        agent: &mut agent,
        root: dir.path(),
        knowledge: None,
        skills: None,
        install_skills: false,
        issue: None,
        cancel: &cancel,
    }
    .run("  ", &mut |e| events.push(e))
    .unwrap_err();
    assert!(err.to_string().contains("Beschreibe"));
    assert!(matches!(
        events.last(),
        Some(ResearchEvent::Step {
            state: PhaseState::Failed,
            ..
        })
    ));

    let stopped = AtomicBool::new(true);
    let mut agent = FakeAgent {
        replies: vec![],
        prompts: vec![],
        read_only: vec![],
    };
    let err = Research {
        agent: &mut agent,
        root: dir.path(),
        knowledge: None,
        skills: None,
        install_skills: false,
        issue: None,
        cancel: &stopped,
    }
    .run("Suche", &mut |_| {})
    .unwrap_err();
    assert_eq!(err, FlowError::Cancelled);
}

/// Attrappe des Ludmanager-MCP-Servers.
struct FakeServer {
    status: u16,
    requests: RefCell<Vec<HttpRequest>>,
}

impl HttpClient for FakeServer {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        let body: serde_json::Value =
            serde_json::from_str(request.body.as_deref().unwrap()).unwrap();
        self.requests.borrow_mut().push(request);
        let result = match body["method"].as_str().unwrap() {
            "initialize" => serde_json::json!({"protocolVersion":"2025-06-18","capabilities":{}}),
            "tools/list" => {
                serde_json::json!({"tools":[{"name":"suche_wissen"},{"name":"frage_brain"}]})
            }
            "tools/call" => {
                assert_eq!(body["params"]["name"], "suche_wissen");
                assert_eq!(body["params"]["arguments"]["k"], 3);
                serde_json::json!({"content":[{"type":"text","text":
                    "[{\"noteId\":\"n1\",\"title\":\"ADR Suche\",\"snippet\":\"lokal\",\"score\":0.7}]"}]})
            }
            other => panic!("unerwartet: {other}"),
        };
        let message = serde_json::json!({"jsonrpc":"2.0","id":1,"result":result});
        Ok(HttpResponse::new(
            self.status,
            format!("event: message\ndata: {message}\n\n"),
        ))
    }
}

#[test]
fn ludmanager_status_und_suche() {
    let server = FakeServer {
        status: 200,
        requests: RefCell::default(),
    };
    let lm = Ludmanager::new(
        "https://ludmanager.example/api/proxy/mcp",
        "lm_live_abc",
        &server,
    );
    assert_eq!(
        lm.status(),
        LudmanagerStatus::Active {
            tools: vec!["suche_wissen".into(), "frage_brain".into()]
        }
    );
    let hits = lm.search("Suche", 3).unwrap();
    assert_eq!(hits[0].title, "ADR Suche");
    let requests = server.requests.borrow();
    assert!(requests.iter().all(|r| {
        r.headers
            .iter()
            .any(|(k, v)| k == "Authorization" && v == "Bearer lm_live_abc")
    }));
    // Der Schlüssel taucht in der Debug-Ausgabe nicht auf.
    assert!(!format!("{:?}", requests[0]).contains("lm_live_abc"));

    assert_eq!(
        Ludmanager::new("https://x", "", &server).status(),
        LudmanagerStatus::Locked
    );
    assert!(matches!(
        Ludmanager::new("http://ludmanager.de/mcp", "k", &server).status(),
        LudmanagerStatus::Unavailable { .. }
    ));
    for (status, expected) in [
        (401, LudmanagerStatus::InvalidKey),
        (402, LudmanagerStatus::NoSubscription),
        (403, LudmanagerStatus::NoSubscription),
    ] {
        let server = FakeServer {
            status,
            requests: RefCell::default(),
        };
        let lm = Ludmanager::new("https://x/mcp", "k", &server);
        assert_eq!(lm.status(), expected);
        assert!(lm.search("x", 3).is_err());
    }
    let server = FakeServer {
        status: 503,
        requests: RefCell::default(),
    };
    assert!(matches!(
        Ludmanager::new("https://x/mcp", "k", &server).status(),
        LudmanagerStatus::Unavailable { reason } if reason.contains("MCP")
    ));
}

#[test]
fn forschung_geht_als_kontext_in_den_ablauf() {
    use devwerft_core::flow::FlowRequest;
    use devwerft_core::harness::{Autonomy, HarnessKind};
    let mut request = FlowRequest {
        harness: HarnessKind::Claude,
        workdir: ".".into(),
        goal: "Suche".into(),
        autonomy: Autonomy::Careful,
        publish: false,
        task: None,
        research: Some("Summary: x".into()),
        issue: None,
        attachments: None,
        prove: false,
    };
    let goal = request.goal_with_research("Suche");
    assert!(goal.starts_with("Suche\n\n<research>\nSummary: x\n</research>"));
    assert_eq!(
        devwerft_core::flow::branch_name(goal.lines().next().unwrap()),
        "devwerft/suche"
    );
    request.research = Some("  ".into());
    assert_eq!(request.goal_with_research("Suche"), "Suche");
    // Ältere Oberflächen schicken das Feld nicht mit.
    let old: FlowRequest = serde_json::from_str(
        r#"{"harness":"claude","workdir":".","goal":"x","autonomy":"careful"}"#,
    )
    .unwrap();
    assert_eq!(old.research, None);
}

#[test]
fn ludmanager_lehnt_url_bypasses_auch_bei_search_ab() {
    use devwerft_core::research::{Knowledge, Ludmanager, check_url};
    for bad in [
        "http://127.0.0.1@evil.example/mcp",
        "http://127.evil.com/mcp",
        "http://[2001:db8::1]/mcp",
        "http://example.com/mcp",
        "https://user:pass@ludmanager.de/mcp",
    ] {
        assert!(check_url(bad).is_err(), "erwartet abgelehnt: {bad}");
    }
    let http = FakeServer {
        status: 200,
        requests: RefCell::new(Vec::new()),
    };
    let client = Ludmanager::new("http://127.0.0.1@evil.example/mcp", "lm_live_x", &http);
    assert!(client.search("test", 3).is_err());
    assert!(
        http.requests.borrow().is_empty(),
        "darf keinen HTTP-Aufruf auslösen"
    );
}
