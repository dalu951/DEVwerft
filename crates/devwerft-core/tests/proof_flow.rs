//! Entfernte und abgeschaltete Tests fallen in jedem Lauf auf, in dem ein Agent
//! ändert (ADR-0083). Echtes Repository, Agent und Testlauf sind Attrappen.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use devwerft_core::ciwatch::{FailedCheck, FixTarget, Repair, RepairEvent, Shaky};
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, Delivery,
    DeliveryReport, Flow, FlowError, FlowEvent, FlowLimits, FlowOutcome, GitWorkspace, Phase,
    Prover,
};
use devwerft_core::git::Repo;
use devwerft_core::proof::{Alarm, AlarmKind, Count, Fault, Outcome, ProofState, Verdict};

const OLD: &str = "test('alt eins', () => {\n  assert.ok(alt(1));\n});\ntest('alt zwei', () => {\n  assert.equal(alt(2), 4);\n});\n";
const NEW: &str = "test('neu', () => {\n  assert.ok(neu());\n});\n";

type Step = Box<dyn FnMut(&Path)>;

struct Script {
    dir: PathBuf,
    steps: Vec<Step>,
    prompts: Vec<(Phase, String)>,
}

impl Agent for Script {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.prompts.push((step.phase, step.prompt.clone()));
        assert!(!self.steps.is_empty(), "unerwartet: {}", step.prompt);
        self.steps.remove(0)(&self.dir);
        Ok(AgentReply {
            success: true,
            summary: "Erledigt".into(),
        })
    }
}

fn nothing() -> Step {
    Box::new(|_| {})
}

fn write(path: &'static str, text: impl Into<String>) -> Step {
    let text = text.into();
    Box::new(move |dir| fs::write(dir.join(path), &text).unwrap())
}

/// Rot, bis es `neu.js` gibt.
struct Tests {
    dir: PathBuf,
    ran: usize,
}

impl Checker for Tests {
    fn checks(&self) -> Vec<Check> {
        vec![Check {
            name: "Tests (Node)".into(),
            kind: CheckKind::Test,
            dir: self.dir.clone(),
            program: "npm".into(),
            args: Vec::new(),
        }]
    }
    fn run(&self, check: &Check) -> CheckResult {
        CheckResult {
            name: check.name.clone(),
            outcome: if self.dir.join("neu.js").exists() {
                CheckOutcome::Passed
            } else {
                CheckOutcome::Failed
            },
            output: String::new(),
            count: Some(Count {
                ran: self.ran,
                skipped: 0,
            }),
        }
    }
}

#[derive(Default)]
struct Body(String);

impl Delivery for Body {
    fn publish(
        &mut self,
        _: &str,
        _: Option<&str>,
        _: &str,
        body: &str,
    ) -> Result<DeliveryReport, FlowError> {
        self.0 = body.into();
        Ok(DeliveryReport {
            pr_url: None,
            note: String::new(),
        })
    }
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test", "test@example.org").unwrap();
    fs::write(dir.path().join("alt.test.js"), OLD).unwrap();
    repo.stage(&["alt.test.js"]).unwrap();
    repo.commit("init").unwrap();
    dir
}

struct Done {
    outcome: FlowOutcome,
    events: Vec<FlowEvent>,
    prompts: Vec<(Phase, String)>,
    body: String,
}

impl Done {
    /// Die Hinweise, die am Ende zu sehen sind.
    fn alarms(&self) -> Vec<(AlarmKind, String)> {
        self.events
            .iter()
            .rev()
            .find_map(|e| match e {
                FlowEvent::Alarms { items } => Some(items.clone()),
                _ => None,
            })
            .unwrap_or_default()
            .into_iter()
            .map(|Alarm { kind, path, name }| (kind, name.unwrap_or(path)))
            .collect()
    }
}

/// Plan und Tests sind vorgegeben, `rest` beginnt mit der Umsetzung.
fn flow(rest: Vec<Step>, ran: usize, prover: Option<&mut (dyn Prover + 'static)>) -> Done {
    let dir = project();
    let mut steps = vec![nothing(), write("neu.test.js", NEW)];
    steps.extend(rest);
    let mut agent = Script {
        dir: dir.path().into(),
        steps,
        prompts: Vec::new(),
    };
    let mut workspace = GitWorkspace::open(dir.path()).unwrap();
    let checker = Tests {
        dir: dir.path().into(),
        ran,
    };
    let mut delivery = Body::default();
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let outcome = Flow {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: Some(&mut delivery),
        task: None,
        issue: None,
        cancel: &cancel,
        limits: FlowLimits::default(),
        prover: prover.map(|p| p as &mut dyn Prover),
        journal: None,
        from: None,
    }
    .run("Etwas Neues", &mut |e| events.push(e));
    assert!(agent.steps.is_empty(), "nicht alle Aufträge kamen");
    Done {
        outcome,
        events,
        prompts: agent.prompts,
        body: delivery.0,
    }
}

fn build() -> Step {
    write("neu.js", "export const neu = () => 1;\n")
}

/// Umsetzung, die nebenbei die alten Tests durch `text` ersetzt.
fn build_and_replace(text: String) -> Step {
    Box::new(move |dir| {
        build()(dir);
        fs::write(dir.join("alt.test.js"), &text).unwrap();
    })
}

#[test]
fn ein_ablauf_ohne_verluste_fragt_nicht_nach() {
    let done = flow(vec![build(), nothing()], 3, None);
    assert!(done.outcome.success, "{:?}", done.outcome);
    assert_eq!(done.alarms(), []);
    assert!(!done.body.contains("Bitte ansehen"));
}

#[test]
fn uebersprungener_test_geht_an_den_agenten_zurueck() {
    let skipped = OLD.replace("test('alt zwei'", "test.skip('alt zwei'");
    let done = flow(
        vec![
            build_and_replace(skipped),
            write("alt.test.js", OLD),
            nothing(),
        ],
        3,
        None,
    );
    assert!(done.outcome.success, "{:?}", done.outcome);
    let (phase, prompt) = &done.prompts[3];
    assert_eq!(*phase, Phase::Implement);
    assert!(prompt.contains("- skipped: alt zwei (alt.test.js)"));
    assert_eq!(done.alarms(), []);
}

#[test]
fn bleibt_ein_test_weg_steht_es_im_ergebnis_statt_anzuhalten() {
    let done = flow(
        vec![
            build_and_replace(NEW.replace("'neu'", "'x'")),
            nothing(),
            nothing(),
        ],
        3,
        None,
    );
    assert!(done.outcome.success, "{:?}", done.outcome);
    let expected = [
        (AlarmKind::Removed, "alt eins".to_string()),
        (AlarmKind::Removed, "alt zwei".to_string()),
    ];
    assert_eq!(done.alarms(), expected);
    // Nachgefragt wird nur einmal, nicht in jedem Schritt wieder.
    let asked = done
        .prompts
        .iter()
        .filter(|(_, p)| p.contains("tests got lost"))
        .count();
    assert_eq!(asked, 1);
    assert!(done.body.contains("**Bitte ansehen:**"));
    assert!(done.body.contains("- Entfernt: „alt eins“ (alt.test.js)"));
}

/// Der Agent darf auch die Tests nicht loswerden, die er eben selbst schrieb.
#[test]
fn neue_tests_verschwinden_nicht_unbemerkt() {
    let done = flow(
        vec![
            Box::new(|dir: &Path| {
                build()(dir);
                fs::remove_file(dir.join("neu.test.js")).unwrap();
            }),
            write("neu.test.js", NEW),
            // Im Review noch einmal.
            write("neu.test.js", "// leer\n"),
            write("neu.test.js", NEW),
        ],
        3,
        None,
    );
    assert!(done.outcome.success, "{:?}", done.outcome);
    assert_eq!(done.prompts[3].0, Phase::Implement);
    assert!(done.prompts[3].1.contains("- removed: neu (neu.test.js)"));
    assert_eq!(done.alarms(), []);
}

#[test]
fn null_gelaufene_tests_fallen_auf() {
    let done = flow(vec![build(), nothing(), nothing()], 0, None);
    assert!(done.prompts[3].1.contains("not a single test ran"));
    assert_eq!(
        done.alarms(),
        [(AlarmKind::NoneRan, "Tests (Node)".to_string())]
    );
}

struct Probe {
    survived: Vec<bool>,
    calls: usize,
}

impl Prover for Probe {
    fn prove(&mut self, start: &str, on: &mut dyn FnMut(&ProofState)) -> ProofState {
        assert_eq!(start.len(), 40);
        on(&ProofState::default());
        let fault = |verdict| Fault {
            path: "neu.js".into(),
            line: 1,
            before: "() => 1".into(),
            after: "() => 2".into(),
            verdict,
        };
        let last = if self.survived[self.calls] {
            Verdict::Survived
        } else {
            Verdict::Caught
        };
        self.calls += 1;
        ProofState {
            faults: vec![fault(Verdict::Caught), fault(last)],
            outcome: Some(Outcome::Done { left: 0 }),
            ..ProofState::default()
        }
    }
}

#[test]
fn ueberlebende_fehler_gehen_als_auftrag_zurueck() {
    let mut probe = Probe {
        survived: vec![true, false],
        calls: 0,
    };
    let done = flow(vec![build(), nothing(), nothing()], 3, Some(&mut probe));
    assert!(done.outcome.success, "{:?}", done.outcome);
    assert_eq!(probe.calls, 2);
    let (phase, prompt) = done.prompts.last().unwrap();
    assert_eq!(*phase, Phase::Verify);
    assert!(prompt.contains("fault: () => 2"));
    let states = done
        .events
        .iter()
        .filter(|e| matches!(e, FlowEvent::Proof { .. }))
        .count();
    assert_eq!(states, 2);
    assert!(
        done.body
            .contains("Von 2 absichtlich eingebauten Fehlern haben die Tests 2 bemerkt.")
    );
}

#[test]
fn ohne_ueberlebende_kein_weiterer_auftrag() {
    let mut probe = Probe {
        survived: vec![false],
        calls: 0,
    };
    let done = flow(vec![build(), nothing()], 3, Some(&mut probe));
    assert!(done.outcome.success);
    assert_eq!(probe.calls, 1);
}

/// Die CI-Reparatur arbeitet unbeaufsichtigt. Ein gelöschter Test macht jede CI
/// grün.
#[test]
fn ci_reparatur_meldet_geloeschte_tests() {
    let dir = project();
    let prompts = RefCell::new(Vec::new());
    let run = |steps: Vec<Step>| {
        let mut agent = Script {
            dir: dir.path().into(),
            steps,
            prompts: Vec::new(),
        };
        let mut workspace = GitWorkspace::open(dir.path()).unwrap();
        let checker = Tests {
            dir: dir.path().into(),
            ran: 1,
        };
        let mut delivery = Body::default();
        let mut events = Vec::new();
        let outcome = Repair {
            agent: &mut agent,
            workspace: &mut workspace,
            checker: &checker,
            delivery: Some(&mut delivery),
            cancel: &AtomicBool::new(false),
            rounds: 1,
        }
        .run(
            &FixTarget::NewBranch {
                branch: "reparatur".into(),
                base: "main".into(),
            },
            &[FailedCheck::default()],
            &mut |e| events.push(e),
        );
        assert!(outcome.success, "{outcome:?}");
        prompts.borrow_mut().extend(agent.prompts);
        (delivery.0, events)
    };
    let (body, events) = run(vec![
        Box::new(|dir| {
            build()(dir);
            fs::remove_file(dir.join("alt.test.js")).unwrap();
        }),
        nothing(),
    ]);
    assert!(
        prompts.borrow()[1]
            .1
            .contains("- removed: alt eins (alt.test.js)")
    );
    assert!(body.contains("- Entfernt: „alt zwei“ (alt.test.js)"));
    assert!(events.iter().any(|e| matches!(
        e,
        RepairEvent::Step { detail, .. } if detail.contains("Entfernt: „alt eins“")
    )));
}

/// Bei einem wackeligen Test ist Abschalten die bequemste Lösung. Deshalb bleibt
/// es dort nicht beim Hinweis (ADR-0123).
#[test]
fn wackeliger_test_wird_nicht_abgeschaltet() {
    let dir = project();
    let mut agent = Script {
        dir: dir.path().into(),
        steps: vec![
            Box::new(|dir| {
                build()(dir);
                fs::remove_file(dir.join("alt.test.js")).unwrap();
            }),
            nothing(),
        ],
        prompts: Vec::new(),
    };
    let mut workspace = GitWorkspace::open(dir.path()).unwrap();
    let checker = Tests {
        dir: dir.path().into(),
        ran: 1,
    };
    let mut delivery = Body::default();
    let shaky = Shaky {
        name: "alt eins".into(),
        times: 3,
        ..Default::default()
    };
    let outcome = Repair {
        agent: &mut agent,
        workspace: &mut workspace,
        checker: &checker,
        delivery: Some(&mut delivery),
        cancel: &AtomicBool::new(false),
        rounds: 1,
    }
    .run_steady(
        &FixTarget::NewBranch {
            branch: "reparatur".into(),
            base: "main".into(),
        },
        &shaky,
        &mut |_| {},
    );
    assert!(!outcome.success);
    assert_eq!(outcome.commit, None);
    assert!(outcome.summary.contains("nichts committet"), "{outcome:?}");
    assert!(outcome.summary.contains("alt eins"));
    assert!(delivery.0.is_empty());
}
