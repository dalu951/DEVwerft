//! Geführter Feature-Ablauf mit Fakes für Agent, Git, Prüfungen und Übergabe.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, Delivery,
    DeliveryReport, Flow, FlowError, FlowEvent, FlowLimits, Phase, PhaseState, TaskTracker,
    Workspace,
};
use devwerft_core::git::Leftover;

#[derive(Default)]
struct State {
    dirty_at_start: bool,
    design: Option<String>,
    broken_design_rounds: u32,
    files: BTreeMap<String, String>,
    implemented: bool,
    branch: Option<String>,
    commits: Vec<String>,
    hook_rejections: u32,
    prompts: Vec<(Phase, bool, String)>,
    published: Vec<(String, Option<String>, String)>,
}

type Shared = Rc<RefCell<State>>;
type Step = Box<dyn FnMut(&mut State) -> AgentReply>;

fn ok(summary: &str) -> AgentReply {
    AgentReply {
        success: true,
        summary: summary.into(),
    }
}

struct FakeAgent {
    state: Shared,
    steps: Vec<Step>,
    cancel_on_call: Option<(usize, &'static AtomicBool)>,
}

impl Agent for FakeAgent {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let call = self.state.borrow().prompts.len();
        self.state
            .borrow_mut()
            .prompts
            .push((step.phase, step.read_only, step.prompt.clone()));
        activity("Edit", "src/lib.rs");
        if let Some((at, flag)) = self.cancel_on_call
            && at == call
        {
            flag.store(true, Ordering::Relaxed);
        }
        assert!(
            !self.steps.is_empty(),
            "unerwarteter Agentenaufruf: {}",
            step.prompt
        );
        let mut next = self.steps.remove(0);
        Ok(next(&mut self.state.borrow_mut()))
    }
}

struct FakeWorkspace(Shared);

impl Workspace for FakeWorkspace {
    fn start_branch(&mut self, name: &str) -> Result<(String, Option<String>), FlowError> {
        let mut s = self.0.borrow_mut();
        if s.dirty_at_start {
            return Err(FlowError::Workspace("ungespeicherte Änderungen".into()));
        }
        s.branch = Some(name.to_string());
        Ok((name.to_string(), Some("main".into())))
    }
    fn changed_files(&self) -> Result<Vec<String>, FlowError> {
        Ok(self.0.borrow().files.keys().cloned().collect())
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
        if s.hook_rejections > 0 {
            s.hook_rejections -= 1;
            return Err(FlowError::Hook {
                hook: "pre-commit".into(),
                reason: "Zeile 3 ist zu lang".into(),
            });
        }
        s.commits.push(message.to_string());
        s.files.clear();
        Ok("abcdef1234567".into())
    }
    fn design_brief(&self) -> Option<String> {
        self.0.borrow().design.clone()
    }
    fn refresh_design(&mut self) -> Result<(), FlowError> {
        let mut s = self.0.borrow_mut();
        if s.broken_design_rounds > 0 {
            s.broken_design_rounds -= 1;
            return Err(FlowError::Workspace("design.json ist ungültig".into()));
        }
        Ok(())
    }
}

/// Tests scheitern, solange das Feature fehlt. Lint und Build sind grün,
/// außer `lint_fails` sagt etwas anderes.
struct FakeChecker {
    state: Shared,
    checks: Vec<Check>,
    tests_always_pass: bool,
    lint_failures: RefCell<u32>,
    /// Rote Tests werden nicht fertig, statt zu scheitern.
    tests_hang: bool,
    /// Prüfungen gibt es erst mit einem Manifest, und der Ablauf verlangt sie.
    needs_manifest: bool,
    cancel_in_check: Option<&'static AtomicBool>,
}

fn check(name: &str, kind: CheckKind) -> Check {
    Check {
        name: name.into(),
        kind,
        dir: PathBuf::from("."),
        program: "x".into(),
        args: vec![],
    }
}

impl FakeChecker {
    fn new(state: &Shared) -> Self {
        Self {
            state: Rc::clone(state),
            checks: vec![
                check("Tests (Rust)", CheckKind::Test),
                check("Lint (Clippy)", CheckKind::Lint),
                check("Build (Node)", CheckKind::Build),
            ],
            tests_always_pass: false,
            lint_failures: RefCell::new(0),
            tests_hang: false,
            needs_manifest: false,
            cancel_in_check: None,
        }
    }
}

impl Checker for FakeChecker {
    fn checks(&self) -> Vec<Check> {
        if self.needs_manifest && !self.state.borrow().files.contains_key("package.json") {
            return Vec::new();
        }
        self.checks.clone()
    }
    fn run(&self, check: &Check) -> CheckResult {
        if let Some(flag) = self.cancel_in_check {
            flag.store(true, Ordering::Relaxed);
        }
        let passed = match check.kind {
            CheckKind::Test => self.tests_always_pass || self.state.borrow().implemented,
            CheckKind::Lint => {
                let mut left = self.lint_failures.borrow_mut();
                if *left > 0 {
                    *left -= 1;
                    false
                } else {
                    true
                }
            }
            _ => true,
        };
        CheckResult {
            name: check.name.clone(),
            outcome: if passed {
                CheckOutcome::Passed
            } else if self.tests_hang {
                CheckOutcome::TimedOut
            } else {
                CheckOutcome::Failed
            },
            output: format!("{} meldet: warning: unused variable `x`", check.name),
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
        body: &str,
    ) -> Result<DeliveryReport, FlowError> {
        assert!(body.contains("## Plan"));
        self.0
            .borrow_mut()
            .published
            .push((branch.into(), base.map(str::to_string), title.into()));
        Ok(DeliveryReport {
            pr_url: Some("https://github.com/o/r/pull/7".into()),
            note: "Pull Request #7 geöffnet.".into(),
        })
    }
}

fn plan_step() -> Step {
    Box::new(|_| ok("# Plan\n1. Suche bauen"))
}
fn write_tests() -> Step {
    Box::new(|s| {
        s.files
            .insert("tests/suche.rs".into(), "#[test]\nfn sucht() {}".into());
        ok("Tests geschrieben")
    })
}
fn implement() -> Step {
    Box::new(|s| {
        s.files
            .insert("src/suche.rs".into(), "pub fn suche() {}".into());
        s.implemented = true;
        ok("Suche umgesetzt")
    })
}
fn review() -> Step {
    Box::new(|_| ok("Keine CRITICAL-Befunde"))
}

struct Harness {
    state: Shared,
    events: Vec<FlowEvent>,
}

fn run_flow(
    state: Shared,
    steps: Vec<Step>,
    checker: FakeChecker,
    publish: bool,
    cancel: &'static AtomicBool,
    cancel_on_call: Option<usize>,
) -> (Harness, devwerft_core::flow::FlowOutcome) {
    run_flow_with(state, steps, checker, publish, cancel, cancel_on_call, None)
}

fn run_flow_with(
    state: Shared,
    steps: Vec<Step>,
    checker: FakeChecker,
    publish: bool,
    cancel: &'static AtomicBool,
    cancel_on_call: Option<usize>,
    task: Option<&mut (dyn TaskTracker + 'static)>,
) -> (Harness, devwerft_core::flow::FlowOutcome) {
    let mut agent = FakeAgent {
        state: Rc::clone(&state),
        steps,
        cancel_on_call: cancel_on_call.map(|at| (at, cancel)),
    };
    let mut workspace = FakeWorkspace(Rc::clone(&state));
    let mut delivery = FakeDelivery(Rc::clone(&state));
    let mut events = Vec::new();
    let outcome = Flow {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: if publish { Some(&mut delivery) } else { None },
        task: task.map(|t| t as &mut dyn TaskTracker),
        issue: None,
        cancel,
        limits: FlowLimits {
            needs_tests: checker.needs_manifest,
            ..FlowLimits::default()
        },
        prover: None,
        journal: None,
        from: None,
    }
    .run("Füge eine Suche hinzu", &mut |e| events.push(e));
    (Harness { state, events }, outcome)
}

fn phases(events: &[FlowEvent]) -> Vec<(Phase, PhaseState)> {
    events
        .iter()
        .filter_map(|e| match e {
            FlowEvent::Phase { phase, state, .. } if *state != PhaseState::Running => {
                Some((*phase, *state))
            }
            _ => None,
        })
        .collect()
}

fn retries(events: &[FlowEvent]) -> Vec<(Phase, u32)> {
    events
        .iter()
        .filter_map(|e| match e {
            FlowEvent::Retry { phase, round, .. } => Some((*phase, *round)),
            _ => None,
        })
        .collect()
}

fn not_cancelled() -> &'static AtomicBool {
    Box::leak(Box::new(AtomicBool::new(false)))
}

#[test]
fn ganzer_ablauf_vom_plan_bis_zum_pull_request() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests(), implement(), review()],
        checker,
        true,
        not_cancelled(),
        None,
    );

    assert!(outcome.success, "{}", outcome.summary);
    assert_eq!(outcome.summary, "Suche umgesetzt");
    assert_eq!(
        outcome.branch.as_deref(),
        Some("devwerft/fuege-eine-suche-hinzu")
    );
    assert_eq!(
        outcome.pr_url.as_deref(),
        Some("https://github.com/o/r/pull/7")
    );
    let done: Vec<Phase> = phases(&h.events)
        .into_iter()
        .map(|(p, s)| {
            assert_eq!(s, PhaseState::Done);
            p
        })
        .collect();
    assert_eq!(done, Phase::ALL);

    let s = h.state.borrow();
    assert_eq!(s.commits, ["feat: Füge eine Suche hinzu"]);
    assert_eq!(
        s.published,
        [(
            "devwerft/fuege-eine-suche-hinzu".to_string(),
            Some("main".to_string()),
            "Füge eine Suche hinzu".to_string()
        )]
    );
    // Nur der Plan läuft schreibgeschützt.
    let read_only: Vec<bool> = s.prompts.iter().map(|p| p.1).collect();
    assert_eq!(read_only, [true, false, false, false]);
    assert!(retries(&h.events).is_empty());

    // Tests scheitern vor der Umsetzung (RED) und sind danach grün.
    let test_checks: Vec<(Phase, CheckOutcome)> = h
        .events
        .iter()
        .filter_map(|e| match e {
            FlowEvent::Check {
                phase,
                name,
                outcome,
            } if name == "Tests (Rust)" => Some((*phase, *outcome)),
            _ => None,
        })
        .collect();
    assert_eq!(
        test_checks,
        [
            (Phase::Tests, CheckOutcome::Failed),
            (Phase::Implement, CheckOutcome::Passed),
            (Phase::Verify, CheckOutcome::Passed),
        ]
    );
    // Build läuft nur in der Abschluss-Prüfung.
    let builds = h
        .events
        .iter()
        .filter(|e| matches!(e, FlowEvent::Check { name, .. } if name == "Build (Node)"))
        .count();
    assert_eq!(builds, 1);
    assert!(
        h.events
            .iter()
            .any(|e| matches!(e, FlowEvent::Plan { text } if text.contains("Suche bauen")))
    );
    assert!(
        h.events
            .iter()
            .any(|e| matches!(e, FlowEvent::Activity { tool, .. } if tool == "Edit"))
    );
    assert!(matches!(
        h.events.last(),
        Some(FlowEvent::Finished { success: true, .. })
    ));
}

#[test]
fn ohne_veroeffentlichen_bleibt_es_beim_lokalen_commit() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests(), implement(), review()],
        checker,
        false,
        not_cancelled(),
        None,
    );
    assert!(outcome.success);
    assert_eq!(outcome.pr_url, None);
    assert_eq!(outcome.commit.as_deref(), Some("abcdef1234567"));
    assert!(h.state.borrow().published.is_empty());
}

#[test]
fn tests_die_schon_gruen_sind_zaehlen_nicht() {
    let state = Shared::default();
    let mut checker = FakeChecker::new(&state);
    checker.tests_always_pass = true;
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests(), write_tests()],
        checker,
        true,
        not_cancelled(),
        None,
    );
    assert!(!outcome.success);
    assert!(outcome.summary.contains("keine scheiternden Tests"));
    assert_eq!(retries(&h.events), [(Phase::Tests, 2)]);
    assert_eq!(
        phases(&h.events).last(),
        Some(&(Phase::Tests, PhaseState::Failed))
    );
    let s = h.state.borrow();
    assert!(s.commits.is_empty());
    assert!(s.prompts[2].2.contains("All tests pass already"));
}

#[test]
fn ohne_testcode_wird_nachgefordert() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let no_tests: Step = Box::new(|s| {
        s.files.insert("README.md".into(), "Suche".into());
        ok("fertig")
    });
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), no_tests, write_tests(), implement(), review()],
        checker,
        false,
        not_cancelled(),
        None,
    );
    assert!(outcome.success, "{}", outcome.summary);
    assert_eq!(retries(&h.events), [(Phase::Tests, 2)]);
    assert!(
        h.state.borrow().prompts[2]
            .2
            .contains("no new or changed test code")
    );
}

#[test]
fn rote_pruefungen_gehen_mit_ausgabe_zurueck_an_den_agenten() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    *checker.lint_failures.borrow_mut() = 1;
    let fix: Step = Box::new(|_| ok("Lint behoben"));
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests(), implement(), fix, review()],
        checker,
        false,
        not_cancelled(),
        None,
    );
    assert!(outcome.success, "{}", outcome.summary);
    assert_eq!(retries(&h.events), [(Phase::Implement, 1)]);
    let s = h.state.borrow();
    let fix_prompt = &s.prompts[3].2;
    assert!(fix_prompt.contains("## Lint (Clippy)"));
    assert!(fix_prompt.contains("unused variable"));
}

#[test]
fn gibt_nach_den_erlaubten_runden_auf() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    *checker.lint_failures.borrow_mut() = 100;
    let fix = || -> Step { Box::new(|_| ok("versucht")) };
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests(), implement(), fix(), fix(), fix()],
        checker,
        false,
        not_cancelled(),
        None,
    );
    assert!(!outcome.success);
    assert!(
        outcome
            .summary
            .contains("Nach 3 Nachbesserungen scheitert noch: Lint (Clippy)")
    );
    assert_eq!(
        phases(&h.events).last(),
        Some(&(Phase::Implement, PhaseState::Failed))
    );
}

#[test]
fn konfliktzeichen_werden_vor_dem_commit_aufgeloest() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let torn: Step = Box::new(|s| {
        let text = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n";
        s.files.insert("src/config.rs".into(), text.into());
        ok("Review fertig")
    });
    let cleanup: Step = Box::new(|s| {
        s.files.insert("src/config.rs".into(), "a b".into());
        ok("aufgelöst")
    });
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests(), implement(), torn, cleanup],
        checker,
        false,
        not_cancelled(),
        None,
    );
    assert!(outcome.success, "{}", outcome.summary);
    let s = h.state.borrow();
    assert!(s.prompts[4].2.contains("src/config.rs:1"));
    assert_eq!(s.commits.len(), 1);
}

#[test]
fn secrets_werden_vor_dem_commit_entfernt() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let leaky_review: Step = Box::new(|s| {
        let token = format!("const T: &str = \"ghp_{}\";", "a".repeat(36));
        s.files.insert("src/config.rs".into(), token);
        ok("Review fertig")
    });
    let cleanup: Step = Box::new(|s| {
        s.files.insert(
            "src/config.rs".into(),
            "// Token aus dem Schlüsselbund".into(),
        );
        ok("entfernt")
    });
    let (h, outcome) = run_flow(
        state,
        vec![
            plan_step(),
            write_tests(),
            implement(),
            leaky_review,
            cleanup,
        ],
        checker,
        false,
        not_cancelled(),
        None,
    );
    assert!(outcome.success, "{}", outcome.summary);
    assert_eq!(retries(&h.events), [(Phase::Verify, 1)]);
    let s = h.state.borrow();
    assert!(s.prompts[4].2.contains("src/config.rs:1 (GitHub-Token)"));
    assert!(!s.prompts[4].2.contains("ghp_"));
}

#[test]
fn ungespeicherte_aenderungen_stoppen_vor_dem_agenten() {
    let state = Shared::default();
    state.borrow_mut().dirty_at_start = true;
    let checker = FakeChecker::new(&state);
    let (h, outcome) = run_flow(state, vec![], checker, true, not_cancelled(), None);
    assert!(!outcome.success);
    assert_eq!(phases(&h.events), [(Phase::Prepare, PhaseState::Failed)]);
    assert!(h.state.borrow().prompts.is_empty());
}

#[test]
fn plan_darf_nichts_aendern() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let sneaky: Step = Box::new(|s| {
        s.files.insert("src/a.rs".into(), String::new());
        ok("Plan")
    });
    let (h, outcome) = run_flow(state, vec![sneaky], checker, true, not_cancelled(), None);
    assert!(!outcome.success);
    assert!(outcome.summary.contains("Beim Planen"));
    assert_eq!(
        phases(&h.events).last(),
        Some(&(Phase::Plan, PhaseState::Failed))
    );
}

#[test]
fn agent_fehler_beendet_den_ablauf_mit_seiner_meldung() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let broken: Step = Box::new(|_| AgentReply {
        success: false,
        summary: "API-Limit erreicht".into(),
    });
    let (_, outcome) = run_flow(state, vec![broken], checker, true, not_cancelled(), None);
    assert!(!outcome.success);
    assert_eq!(outcome.summary, "API-Limit erreicht");
    assert_eq!(
        outcome.branch.as_deref(),
        Some("devwerft/fuege-eine-suche-hinzu")
    );
}

#[test]
fn anhalten_wirkt_nach_dem_laufenden_schritt() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let cancel = not_cancelled();
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests()],
        checker,
        true,
        cancel,
        Some(1),
    );
    assert!(!outcome.success);
    assert_eq!(outcome.summary, "Der Ablauf wurde angehalten.");
    assert_eq!(h.state.borrow().prompts.len(), 2);
    assert!(h.state.borrow().commits.is_empty());
}

#[test]
fn anhalten_waehrend_einer_pruefung_meldet_keinen_fehlschlag() {
    let state = Shared::default();
    let mut checker = FakeChecker::new(&state);
    let cancel = not_cancelled();
    checker.cancel_in_check = Some(cancel);
    let steps = vec![plan_step(), write_tests()];
    let (h, outcome) = run_flow(state, steps, checker, true, cancel, None);
    assert_eq!(outcome.summary, "Der Ablauf wurde angehalten.");
    assert!(
        !h.events
            .iter()
            .any(|e| matches!(e, FlowEvent::Check { .. } | FlowEvent::Retry { .. }))
    );
}

#[test]
fn endlose_tests_beweisen_nichts_und_enden_mit_dem_grund() {
    let state = Shared::default();
    let mut checker = FakeChecker::new(&state);
    checker.tests_hang = true;
    let steps = vec![plan_step(), write_tests(), write_tests()];
    let (h, outcome) = run_flow(state, steps, checker, true, not_cancelled(), None);
    assert!(!outcome.success);
    assert!(
        outcome.summary.contains("nicht fertig"),
        "{}",
        outcome.summary
    );
    assert!(outcome.summary.contains("Zeitlimit"), "{}", outcome.summary);
    assert_eq!(retries(&h.events), [(Phase::Tests, 2)]);
    assert!(
        h.state.borrow().prompts[2]
            .2
            .contains("did not finish in time")
    );
}

#[test]
fn haengende_pruefung_nach_der_umsetzung_nennt_das_zeitlimit() {
    let state = Shared::default();
    let mut checker = FakeChecker::new(&state);
    checker.checks.retain(|c| c.kind == CheckKind::Lint);
    *checker.lint_failures.borrow_mut() = 100;
    checker.tests_hang = true;
    let mut steps = vec![plan_step(), write_tests(), implement()];
    for _ in 0..FlowLimits::default().fix_rounds {
        steps.push(Box::new(|_| ok("versucht")));
    }
    let (_, outcome) = run_flow(state, steps, checker, true, not_cancelled(), None);
    assert!(!outcome.success);
    assert!(
        outcome
            .summary
            .contains("Lint (Clippy) (Zeitlimit erreicht). Braucht eine Prüfung"),
        "{}",
        outcome.summary
    );
}

#[test]
fn ein_neues_produkt_braucht_einen_testlauf() {
    let run = |steps: Vec<Step>| {
        let state = Shared::default();
        let mut checker = FakeChecker::new(&state);
        checker.needs_manifest = true;
        run_flow(state, steps, checker, false, not_cancelled(), None)
    };
    let manifest = || -> Step {
        Box::new(|s| {
            s.files.insert("package.json".into(), "{}".into());
            ok("Manifest ergänzt")
        })
    };

    // Schon beim Schreiben der Tests wird es nachgefordert.
    let steps = vec![
        plan_step(),
        write_tests(),
        manifest(),
        implement(),
        review(),
    ];
    let (h, outcome) = run(steps);
    assert!(outcome.success, "{}", outcome.summary);
    assert_eq!(retries(&h.events), [(Phase::Tests, 2)]);
    assert!(h.state.borrow().prompts[2].2.contains("package.json"));

    // Kommt es nie, hält der Ablauf nach der ersten Umsetzung an.
    let idle = || -> Step { Box::new(|_| ok("Die Datei wurde abgelehnt")) };
    let steps = vec![
        plan_step(),
        write_tests(),
        write_tests(),
        implement(),
        idle(),
        idle(),
        idle(),
    ];
    let (h, outcome) = run(steps);
    assert!(!outcome.success);
    assert!(
        outcome.summary.contains("Kein Testlauf gefunden"),
        "{}",
        outcome.summary
    );
    assert!(h.state.borrow().commits.is_empty());
}

#[test]
fn ohne_pruefungen_wird_trotzdem_sauber_uebergeben() {
    let state = Shared::default();
    let mut checker = FakeChecker::new(&state);
    checker.checks.clear();
    let (h, outcome) = run_flow(
        state,
        vec![plan_step(), write_tests(), implement(), review()],
        checker,
        false,
        not_cancelled(),
        None,
    );
    assert!(outcome.success);
    let details: Vec<String> = h
        .events
        .iter()
        .filter_map(|e| match e {
            FlowEvent::Phase {
                state: PhaseState::Done,
                detail,
                ..
            } => Some(detail.clone()),
            _ => None,
        })
        .collect();
    assert!(details[0].contains("keine automatischen Prüfungen"));
    assert!(details[2].contains("kein Testlauf erkannt"));
}

/// Schreibt wie die Roadmap eine eigene Datei ins Repository.
struct FakeTask {
    state: Shared,
    log: Vec<String>,
}

impl TaskTracker for FakeTask {
    fn id(&self) -> &str {
        "T7"
    }
    fn title(&self) -> &str {
        "Suche bauen"
    }
    fn branch(&self) -> &str {
        "roadmap/t7-suche-bauen"
    }
    fn started(&mut self, branch: &str) -> Result<(), FlowError> {
        self.log.push(format!("start {branch}"));
        self.state
            .borrow_mut()
            .files
            .insert(".devwerft/roadmap.json".into(), "in_progress".into());
        Ok(())
    }
    fn finished(&mut self, commit: &str) -> Result<(), FlowError> {
        self.log.push(format!("fertig {commit}"));
        self.state
            .borrow_mut()
            .files
            .insert(".devwerft/roadmap.json".into(), "done".into());
        Ok(())
    }
    fn blocked(&mut self, reason: &str) {
        self.log.push(format!("blockiert {reason}"));
    }
    fn own_files(&self) -> Vec<String> {
        vec![".devwerft/roadmap.json".into()]
    }
}

#[test]
fn roadmap_aufgabe_bestimmt_branch_commit_und_fortschritt() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let mut task = FakeTask {
        state: Rc::clone(&state),
        log: vec![],
    };
    let (h, outcome) = run_flow_with(
        state,
        vec![plan_step(), write_tests(), implement(), review()],
        checker,
        false,
        not_cancelled(),
        None,
        Some(&mut task),
    );
    // Die Roadmap-Datei zählt nicht als Änderung beim Planen.
    assert!(outcome.success, "{}", outcome.summary);
    assert_eq!(outcome.branch.as_deref(), Some("roadmap/t7-suche-bauen"));
    assert_eq!(
        h.state.borrow().commits,
        [
            "feat: Suche bauen\n\nRoadmap-Task: T7",
            "chore: Roadmap-Aufgabe T7 erledigt\n\nRoadmap-Task: T7"
        ]
    );
    assert_eq!(
        task.log,
        ["start roadmap/t7-suche-bauen", "fertig abcdef1234567"]
    );
}

#[test]
fn gescheiterte_roadmap_aufgabe_wird_blockiert_angehalten_nicht() {
    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let broken: Step = Box::new(|_| AgentReply {
        success: false,
        summary: "API-Limit erreicht".into(),
    });
    let mut task = FakeTask {
        state: Rc::clone(&state),
        log: vec![],
    };
    run_flow_with(
        state,
        vec![broken],
        checker,
        false,
        not_cancelled(),
        None,
        Some(&mut task),
    );
    assert_eq!(task.log[1], "blockiert API-Limit erreicht");

    let state = Shared::default();
    let checker = FakeChecker::new(&state);
    let mut task = FakeTask {
        state: Rc::clone(&state),
        log: vec![],
    };
    let cancel = not_cancelled();
    run_flow_with(
        state,
        vec![plan_step()],
        checker,
        false,
        cancel,
        Some(0),
        Some(&mut task),
    );
    assert_eq!(task.log.len(), 1, "{:?}", task.log);
}

#[test]
fn agent_bekommt_die_design_regeln_und_bessert_ein_kaputtes_design_nach() {
    let state = Shared::default();
    state.borrow_mut().design = Some("<design>nur Variablen</design>".into());
    state.borrow_mut().broken_design_rounds = 1;
    let checker = FakeChecker::new(&state);
    let (h, outcome) = run_flow(
        state,
        vec![
            plan_step(),
            write_tests(),
            implement(),
            Box::new(|_| ok("Design repariert")),
            review(),
        ],
        checker,
        false,
        not_cancelled(),
        None,
    );

    assert!(outcome.success, "{}", outcome.summary);
    let state = h.state.borrow();
    let with_rules: Vec<bool> = state
        .prompts
        .iter()
        .map(|(_, _, prompt)| prompt.contains("nur Variablen"))
        .collect();
    // Plan, Tests, Umsetzen, Nachbessern, Review.
    assert_eq!(with_rules, [true, false, true, false, true]);
    assert!(state.prompts[3].2.contains("design.json ist ungültig"));
}

#[test]
fn ein_ablehnender_hook_geht_wie_eine_rote_pruefung_an_den_agenten() {
    let run = |rejections: u32, fixes: usize| {
        let state = Shared::default();
        state.borrow_mut().hook_rejections = rejections;
        let checker = FakeChecker::new(&state);
        let mut steps = vec![plan_step(), write_tests(), implement(), review()];
        for _ in 0..fixes {
            steps.push(Box::new(|_| ok("gekürzt")));
        }
        run_flow(state, steps, checker, false, not_cancelled(), None)
    };
    let (h, outcome) = run(1, 1);
    assert!(outcome.success, "{}", outcome.summary);
    assert_eq!(retries(&h.events), [(Phase::Deliver, 1)]);
    let s = h.state.borrow();
    assert!(s.prompts[4].2.contains("Zeile 3 ist zu lang"));
    assert_eq!(s.commits.len(), 1);

    // Lehnt er immer weiter ab, hält der Ablauf mit seiner Begründung an.
    let rounds = FlowLimits::default().verify_rounds;
    let (_, outcome) = run(100, rounds as usize);
    assert!(!outcome.success);
    assert!(outcome.summary.contains("Zeile 3 ist zu lang"));
}
