//! Tests für D6: Feature-Ablauf direkt aus einem Issue (ADR-0032).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckOutcome, CheckResult, Checker, Delivery,
    DeliveryReport, Flow, FlowError, FlowLimits, FlowRequest, LinkedIssue, Phase, Workspace,
    issue_branch_name,
};
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{FlowRecord, FlowStore};

fn sample_issue() -> LinkedIssue {
    LinkedIssue {
        number: 42,
        title: "Suche für Branches ergänzen!".into(),
        url: "https://github.com/org/repo/issues/42".into(),
        labels: vec!["enhancement".into(), "ui".into()],
        body: String::new(),
    }
}

#[derive(Default)]
struct State {
    prompts: Vec<String>,
    branch: Option<String>,
    commit_msg: Option<String>,
    pr_title: Option<String>,
    pr_body: Option<String>,
    changed: Vec<String>,
    test_runs: usize,
}

struct StubAgent(Rc<RefCell<State>>);

impl Agent for StubAgent {
    fn run(
        &mut self,
        step: &AgentStep,
        _on_activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let mut s = self.0.borrow_mut();
        s.prompts.push(step.prompt.clone());
        let summary = match step.phase {
            Phase::Plan => "Plan: Filter einbauen".into(),
            Phase::Tests => {
                s.changed = vec!["tests/search.rs".into()];
                "Tests geschrieben.".into()
            }
            Phase::Implement => {
                s.changed.push("src/search.rs".into());
                "Suche ergänzt.".into()
            }
            Phase::Review => "Review sauber.".into(),
            _ => "OK".into(),
        };
        Ok(AgentReply {
            success: true,
            summary,
        })
    }
}

struct StubWorkspace(Rc<RefCell<State>>);

impl Workspace for StubWorkspace {
    fn start_branch(&mut self, name: &str) -> Result<(String, Option<String>), FlowError> {
        self.0.borrow_mut().branch = Some(name.to_string());
        Ok((name.to_string(), Some("main".into())))
    }

    fn changed_files(&self) -> Result<Vec<String>, FlowError> {
        Ok(self.0.borrow().changed.clone())
    }

    fn read_file(&self, path: &str) -> Option<String> {
        Some(if path.ends_with(".rs") {
            "#[test] fn ok() {}".into()
        } else {
            String::new()
        })
    }

    fn commit_all(&mut self, message: &str) -> Result<String, FlowError> {
        self.0.borrow_mut().commit_msg = Some(message.to_string());
        Ok("deadbeef123456".into())
    }
}

struct StubChecker(Rc<RefCell<State>>);

impl Checker for StubChecker {
    fn checks(&self) -> Vec<Check> {
        vec![Check {
            name: "Tests".into(),
            kind: devwerft_core::flow::CheckKind::Test,
            dir: PathBuf::from("."),
            program: "cargo".into(),
            args: vec!["test".into()],
        }]
    }

    fn run(&self, check: &Check) -> CheckResult {
        let mut s = self.0.borrow_mut();
        s.test_runs += 1;
        // Erster Testlauf scheitert (RED), alle weiteren grün.
        let outcome = if s.test_runs == 1 {
            CheckOutcome::Failed
        } else {
            CheckOutcome::Passed
        };
        CheckResult {
            name: check.name.clone(),
            outcome,
            output: String::new(),
            count: None,
        }
    }
}

struct StubDelivery(Rc<RefCell<State>>);

impl Delivery for StubDelivery {
    fn publish(
        &mut self,
        _branch: &str,
        _base: Option<&str>,
        title: &str,
        body: &str,
    ) -> Result<DeliveryReport, FlowError> {
        let mut s = self.0.borrow_mut();
        s.pr_title = Some(title.to_string());
        s.pr_body = Some(body.to_string());
        Ok(DeliveryReport {
            pr_url: Some("https://github.com/org/repo/pull/99".into()),
            note: "PR #99 offen".into(),
        })
    }
}

#[test]
fn issue_branch_name_ist_kurz_und_ascii() {
    assert_eq!(
        issue_branch_name(&sample_issue()),
        "issue-42-suche-fuer-branches-ergaenzen"
    );
    let empty = LinkedIssue {
        number: 7,
        title: "???".into(),
        url: String::new(),
        labels: vec![],
        body: String::new(),
    };
    assert_eq!(issue_branch_name(&empty), "issue-7-task");
}

#[test]
fn ablauf_aus_issue_setzt_branch_prompt_trailer_und_closes() {
    let issue = sample_issue();
    let state = Rc::new(RefCell::new(State::default()));
    let mut agent = StubAgent(Rc::clone(&state));
    let mut workspace = StubWorkspace(Rc::clone(&state));
    let checker = StubChecker(Rc::clone(&state));
    let mut delivery = StubDelivery(Rc::clone(&state));
    let cancel = AtomicBool::new(false);

    let outcome = Flow {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: Some(&mut delivery),
        task: None,
        issue: Some(&issue),
        cancel: &cancel,
        limits: FlowLimits::default(),
        prover: None,
        journal: None,
        from: None,
    }
    .run("", &mut |_| {});

    assert!(outcome.success, "{}", outcome.summary);
    let s = state.borrow();
    assert_eq!(
        s.branch.as_deref(),
        Some("issue-42-suche-fuer-branches-ergaenzen")
    );
    assert!(s.prompts[0].contains("Issue #42: Suche für Branches ergänzen!"));
    assert!(s.prompts[0].contains("Labels: enhancement, ui"));
    assert!(
        s.commit_msg
            .as_deref()
            .is_some_and(|m| m.contains("Closes #42")),
        "{:?}",
        s.commit_msg
    );
    assert_eq!(s.pr_title.as_deref(), Some("Suche für Branches ergänzen!"));
    assert!(
        s.pr_body
            .as_deref()
            .is_some_and(|b| b.contains("Closes #42")),
        "{:?}",
        s.pr_body
    );
}

#[test]
fn verlauf_speichert_issue_und_liest_alte_eintraege() {
    let dir = tempfile::tempdir().unwrap();
    let store = FlowStore::new(dir.path());
    let issue = sample_issue();
    let req = FlowRequest {
        harness: HarnessKind::Claude,
        workdir: PathBuf::from("/repo"),
        goal: String::new(),
        autonomy: Autonomy::Careful,
        publish: true,
        task: None,
        research: None,
        issue: Some(issue.clone()),
        attachments: None,
        prove: false,
    };
    let record = FlowRecord::new("flow-42", &req, "#42: Suche", 100);
    store.save(&record).unwrap();
    let loaded = store.load("flow-42").unwrap();
    assert_eq!(loaded.issue.as_ref(), Some(&issue));
    assert_eq!(loaded.summary().issue.as_ref(), Some(&issue));

    // Rückwärtskompatibilität: JSON ohne `issue`-Feld bleibt lesbar.
    let mut legacy = serde_json::to_value(&loaded).unwrap();
    legacy.as_object_mut().unwrap().remove("issue");
    let parsed: FlowRecord = serde_json::from_value(legacy).unwrap();
    assert_eq!(parsed.issue, None);
}
