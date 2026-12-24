//! CI-Wächter: Reparatur mit Fakes für Agent, Git, Prüfungen und Übergabe,
//! dazu Protokolle laden über einen Git-Dienst-Fake.

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use common::FakeHttp;
use devwerft_core::ciwatch::{
    FailedCheck, FixTarget, Repair, RepairEvent, RepairStep, failures_with_logs,
};
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, Delivery,
    DeliveryReport, FlowError, PhaseState, Workspace,
};
use devwerft_core::forge::{Account, ForgeKind, client_for};
use devwerft_core::git::Leftover;

#[derive(Default)]
struct State {
    dirty: bool,
    files: BTreeMap<String, String>,
    fixed: bool,
    branch: Option<String>,
    commits: Vec<String>,
    prompts: Vec<String>,
    published: Vec<(String, Option<String>, String)>,
}

type Shared = Rc<RefCell<State>>;
type Step = Box<dyn FnMut(&mut State) -> AgentReply>;

struct FakeAgent {
    state: Shared,
    /// Was der Agent bei jedem Aufruf tut.
    steps: Vec<Step>,
}

impl Agent for FakeAgent {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        assert!(!step.read_only);
        self.state.borrow_mut().prompts.push(step.prompt.clone());
        activity("Edit", "src/lib.rs");
        assert!(
            !self.steps.is_empty(),
            "unerwarteter Aufruf: {}",
            step.prompt
        );
        let mut next = self.steps.remove(0);
        Ok(next(&mut self.state.borrow_mut()))
    }
}

fn reply(summary: &str) -> AgentReply {
    AgentReply {
        success: true,
        summary: summary.into(),
    }
}

fn edits(content: &'static str, fixed: bool) -> Step {
    Box::new(move |s: &mut State| {
        s.files.insert("src/lib.rs".into(), content.into());
        s.fixed = fixed;
        reply("Ursache: Typfehler in lib.rs. Rückgabetyp korrigiert.")
    })
}

struct FakeWorkspace(Shared);

impl Workspace for FakeWorkspace {
    fn start_branch(&mut self, name: &str) -> Result<(String, Option<String>), FlowError> {
        let mut s = self.0.borrow_mut();
        if s.dirty {
            return Err(FlowError::Workspace("ungespeichert".into()));
        }
        s.branch = Some(name.into());
        Ok((name.into(), Some("main".into())))
    }
    fn changed_files(&self) -> Result<Vec<String>, FlowError> {
        let s = self.0.borrow();
        let mut files: Vec<String> = s.files.keys().cloned().collect();
        if s.dirty {
            files.push("notiz.txt".into());
        }
        Ok(files)
    }
    fn read_file(&self, path: &str) -> Option<String> {
        self.0.borrow().files.get(path).cloned()
    }
    fn head(&self) -> Option<String> {
        Some("start".into())
    }
    fn leftovers_since(&self, start: &str) -> Vec<Leftover> {
        assert_eq!(start, "start");
        let s = self.0.borrow();
        s.files
            .iter()
            .filter(|(_, text)| text.contains("<<<<<<<"))
            .map(|(path, _)| Leftover {
                path: path.clone(),
                line: 1,
                text: "<<<<<<< HEAD".into(),
            })
            .collect()
    }
    fn commit_all(&mut self, message: &str) -> Result<String, FlowError> {
        let mut s = self.0.borrow_mut();
        s.commits.push(message.into());
        s.files.clear();
        Ok("feedbeef1234".into())
    }
}

/// Tests sind grün, sobald der Agent den Fehler behoben hat.
struct FakeChecker(Shared);

impl Checker for FakeChecker {
    fn checks(&self) -> Vec<Check> {
        vec![Check {
            name: "Tests (Rust)".into(),
            kind: CheckKind::Test,
            dir: PathBuf::from("."),
            program: "cargo".into(),
            args: vec!["test".into()],
        }]
    }
    fn run(&self, check: &Check) -> CheckResult {
        let passed = self.0.borrow().fixed;
        CheckResult {
            name: check.name.clone(),
            outcome: if passed {
                CheckOutcome::Passed
            } else {
                CheckOutcome::Failed
            },
            output: if passed {
                "ok".into()
            } else {
                "test x ... FAILED".into()
            },
            count: None,
        }
    }
}

struct FakeDelivery(Shared);

impl Delivery for FakeDelivery {
    fn publish(
        &mut self,
        branch: &str,
        base: Option<&str>,
        title: &str,
        _body: &str,
    ) -> Result<DeliveryReport, FlowError> {
        self.0
            .borrow_mut()
            .published
            .push((branch.into(), base.map(str::to_string), title.into()));
        Ok(DeliveryReport {
            pr_url: base.map(|_| "https://example.test/pr/7".to_string()),
            note: String::new(),
        })
    }
}

fn failure() -> FailedCheck {
    FailedCheck {
        name: "build".into(),
        url: Some("https://ci/run/1".into()),
        excerpt: Some("error[E0308]: mismatched types\n --> src/lib.rs:3".into()),
        ..Default::default()
    }
}

fn run(
    state: &Shared,
    steps: Vec<Step>,
    target: FixTarget,
) -> (devwerft_core::ciwatch::RepairOutcome, Vec<RepairEvent>) {
    let mut agent = FakeAgent {
        state: Rc::clone(state),
        steps,
    };
    let mut workspace = FakeWorkspace(Rc::clone(state));
    let checker = FakeChecker(Rc::clone(state));
    let mut delivery = FakeDelivery(Rc::clone(state));
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let outcome = Repair {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: Some(&mut delivery),
        cancel: &cancel,
        rounds: 1,
    }
    .run(&target, &[failure()], &mut |e| events.push(e));
    (outcome, events)
}

fn finished(events: &[RepairEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, RepairEvent::Finished(_)))
        .count()
}

#[test]
fn feature_branch_wird_repariert_und_gepusht() {
    let state = Shared::default();
    let (outcome, events) = run(
        &state,
        vec![edits("fn x() -> u32 { 1 }", true)],
        FixTarget::SameBranch {
            branch: "feature/suche".into(),
        },
    );
    assert!(outcome.success, "{outcome:?}");
    assert_eq!(outcome.branch.as_deref(), Some("feature/suche"));
    assert_eq!(outcome.pr_url, None);
    let s = state.borrow();
    assert_eq!(s.branch, None, "kein neuer Branch");
    assert_eq!(s.commits.len(), 1);
    assert!(s.commits[0].starts_with("fix(ci): build reparieren"));
    assert_eq!(
        s.published,
        vec![(
            "feature/suche".into(),
            None,
            "fix(ci): build reparieren".into()
        )]
    );
    assert!(s.prompts[0].contains("error[E0308]"));
    assert_eq!(finished(&events), 1);
    assert!(events.iter().any(|e| matches!(
        e,
        RepairEvent::Activity { tool, .. } if tool == "Edit"
    )));
}

#[test]
fn hauptbranch_bekommt_reparatur_branch_mit_pull_request() {
    let state = Shared::default();
    let (outcome, _) = run(
        &state,
        vec![edits("fix", true)],
        FixTarget::NewBranch {
            branch: "devwerft/ci-reparatur-abc1234".into(),
            base: "main".into(),
        },
    );
    assert!(outcome.success);
    assert_eq!(outcome.pr_url.as_deref(), Some("https://example.test/pr/7"));
    let s = state.borrow();
    assert_eq!(s.branch.as_deref(), Some("devwerft/ci-reparatur-abc1234"));
    assert_eq!(s.published[0].1.as_deref(), Some("main"));
}

#[test]
fn lokal_rot_fuehrt_zu_einer_nachbesserung() {
    let state = Shared::default();
    let (outcome, events) = run(
        &state,
        vec![edits("halb", false), edits("ganz", true)],
        FixTarget::SameBranch { branch: "f".into() },
    );
    assert!(outcome.success);
    let s = state.borrow();
    assert_eq!(s.prompts.len(), 2);
    assert!(s.prompts[1].contains("test x ... FAILED"));
    assert!(events.iter().any(|e| matches!(
        e,
        RepairEvent::Step { step: RepairStep::Verify, detail, .. } if detail.starts_with("Nachbessern")
    )));
}

#[test]
fn bleibt_rot_dann_kein_commit() {
    let state = Shared::default();
    let (outcome, events) = run(
        &state,
        vec![edits("a", false), edits("b", false)],
        FixTarget::SameBranch { branch: "f".into() },
    );
    assert!(!outcome.success);
    assert!(outcome.summary.contains("Lokal scheitert noch"));
    assert!(state.borrow().commits.is_empty());
    assert!(state.borrow().published.is_empty());
    assert!(events.iter().any(|e| matches!(
        e,
        RepairEvent::Step {
            step: RepairStep::Verify,
            state: PhaseState::Failed,
            ..
        }
    )));
    assert_eq!(finished(&events), 1);
}

#[test]
fn ohne_aenderung_meldet_der_agent_den_grund() {
    let state = Shared::default();
    let (outcome, _) = run(
        &state,
        vec![Box::new(|_: &mut State| {
            reply("Der Runner hatte keine Netzverbindung, der Code ist in Ordnung.")
        })],
        FixTarget::SameBranch { branch: "f".into() },
    );
    assert!(!outcome.success);
    assert!(outcome.summary.contains("nichts geändert"));
    assert!(outcome.summary.contains("Netzverbindung"));
}

#[test]
fn secrets_werden_nicht_committet() {
    let state = Shared::default();
    let (outcome, _) = run(
        &state,
        vec![
            edits(
                "const KEY: &str = \"ghp_abcdefghijklmnopqrstuvwxyz0123456789\";",
                true,
            ),
            edits("let key = std::env::var(\"KEY\");", true),
        ],
        FixTarget::SameBranch { branch: "f".into() },
    );
    assert!(outcome.success, "{outcome:?}");
    let s = state.borrow();
    assert!(
        s.prompts[1].contains("look like secrets"),
        "{}",
        s.prompts[1]
    );
}

#[test]
fn konfliktzeichen_werden_nicht_committet() {
    let state = Shared::default();
    let (outcome, _) = run(
        &state,
        vec![
            edits("<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n", true),
            edits("ab", true),
        ],
        FixTarget::SameBranch { branch: "f".into() },
    );
    assert!(outcome.success, "{outcome:?}");
    let s = state.borrow();
    assert!(s.prompts[1].contains("src/lib.rs:1"), "{}", s.prompts[1]);
    assert_eq!(s.commits.len(), 1);
}

#[test]
fn ungespeicherte_aenderungen_blockieren() {
    let state = Shared::default();
    state.borrow_mut().dirty = true;
    let (outcome, _) = run(&state, vec![], FixTarget::SameBranch { branch: "f".into() });
    assert!(!outcome.success);
    assert!(state.borrow().prompts.is_empty());
}

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn protokolle_nur_fuer_rote_pruefungen_und_je_einmal() {
    // GitLab: zwei rote Jobs, einer grün.
    let http = FakeHttp::with(vec![
        (
            200,
            r#"[{"name":"test","status":"failed","target_url":"https://gitlab.com/g/a/-/jobs/11"},
                {"name":"lint","status":"failed","target_url":"https://gitlab.com/g/a/-/jobs/12"},
                {"name":"build","status":"success","target_url":"https://gitlab.com/g/a/-/jobs/10"}]"#,
        ),
        (
            200,
            "\u{1b}[31mFAILED tests/test_a.py::test_x\u{1b}[0m\nexit code 1\n",
        ),
        (500, "kaputt"),
    ]);
    let account = Account::new(ForgeKind::GitLab, None, "gl");
    let forge = client_for(&account, "t", &http).unwrap();
    let checks = forge.ci_checks("g/a", SHA).unwrap();
    assert_eq!(checks.len(), 3);
    assert_eq!(checks[0].log.as_deref(), Some("job:11"));
    let failures = failures_with_logs(forge.as_ref(), "g/a", &checks);
    assert_eq!(failures.len(), 2);
    assert_eq!(
        failures[0].excerpt.as_deref(),
        Some("FAILED tests/test_a.py::test_x\nexit code 1")
    );
    // Ein Protokoll, das nicht lädt, fehlt einfach.
    assert_eq!(failures[1].excerpt, None);
    assert_eq!(
        http.request(1).url,
        "https://gitlab.com/api/v4/projects/g%2Fa/jobs/11/trace"
    );
}
