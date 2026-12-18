//! Verhaltenstests für die automatische Einrichtung.

use std::cell::RefCell;
use std::collections::HashMap;

use devwerft_core::ecc::{CommandOutput, CommandRunner, Readiness, RunError, Setup, SetupStep};

const DOCTOR_EMPTY: &str = include_str!("fixtures/doctor-empty.json");
const DOCTOR_MIXED: &str = include_str!("fixtures/doctor-mixed.json");
const DOCTOR_CMD: &str = "ecc doctor --json";

/// Fake-Runner mit Antwortfolgen: jeder Aufruf nimmt die nächste Antwort, die
/// letzte bleibt stehen.
#[derive(Default)]
struct Runner {
    answers: RefCell<HashMap<String, Vec<Result<CommandOutput, RunError>>>>,
    calls: RefCell<Vec<String>>,
}

impl Runner {
    fn answer(self, cmd: &str, results: Vec<Result<CommandOutput, RunError>>) -> Self {
        self.answers.borrow_mut().insert(cmd.into(), results);
        self
    }
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl CommandRunner for Runner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let key = std::iter::once(program)
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
        self.calls.borrow_mut().push(key.clone());
        let mut answers = self.answers.borrow_mut();
        match answers.get_mut(&key) {
            Some(list) if list.len() > 1 => list.remove(0),
            Some(list) => list[0].clone(),
            None => Err(RunError::NotFound(program.into())),
        }
    }
}

fn ok(stdout: &str) -> Result<CommandOutput, RunError> {
    Ok(CommandOutput {
        success: true,
        stdout: stdout.into(),
        stderr: String::new(),
    })
}

fn failed(stderr: &str) -> Result<CommandOutput, RunError> {
    Ok(CommandOutput {
        success: false,
        stdout: String::new(),
        stderr: stderr.into(),
    })
}

fn healthy_claude() -> String {
    r#"{"packageVersion":"2.2.3","results":[{"adapter":{"id":"claude-home","target":"claude"},"status":"ok","issues":[]}]}"#.into()
}

fn node() -> Runner {
    Runner::default().answer("node --version", vec![ok("v22.0.0")])
}

#[test]
fn ohne_node_ist_die_einrichtung_blockiert() {
    let runner = Runner::default();
    assert!(matches!(
        Setup::new(&runner).check("claude"),
        Readiness::Blocked { .. }
    ));
}

#[test]
fn ohne_ecc_wird_paket_und_ziel_installiert() {
    let runner = node()
        .answer(
            DOCTOR_CMD,
            vec![Err(RunError::NotFound("ecc".into())), ok(&healthy_claude())],
        )
        .answer("npm install -g ecc-universal", vec![ok("")])
        .answer(
            "ecc install --target claude --profile developer --no-hooks --json",
            vec![ok("{}")],
        );
    let result = Setup::new(&runner).prepare("claude", false).unwrap();
    assert_eq!(result, Readiness::Ready);
    let calls = runner.calls();
    assert!(calls.contains(&"npm install -g ecc-universal".to_string()));
    assert!(calls.contains(
        &"ecc install --target claude --profile developer --no-hooks --json".to_string()
    ));
}

#[test]
fn fehlendes_ziel_wird_mit_hooks_eingerichtet_wenn_zugestimmt() {
    let runner = node()
        .answer(DOCTOR_CMD, vec![ok(DOCTOR_EMPTY), ok(&healthy_claude())])
        .answer(
            "ecc install --target claude --profile developer --enable-hooks --json",
            vec![ok("{}")],
        );
    assert_eq!(
        Setup::new(&runner).check("claude"),
        Readiness::NeedsSetup {
            steps: vec![SetupStep::InstallTarget]
        }
    );
    let result = Setup::new(&runner).prepare("claude", true).unwrap();
    assert_eq!(result, Readiness::Ready);
    assert!(!runner.calls().iter().any(|c| c.starts_with("npm")));
}

#[test]
fn fehlerhaftes_ziel_wird_repariert() {
    // In doctor-mixed hat codex Fehler.
    let runner = node()
        .answer(DOCTOR_CMD, vec![ok(DOCTOR_MIXED)])
        .answer("ecc repair --target codex --json", vec![ok("{}")]);
    assert_eq!(
        Setup::new(&runner).check("codex"),
        Readiness::NeedsSetup {
            steps: vec![SetupStep::Repair]
        }
    );
    Setup::new(&runner).prepare("codex", false).unwrap();
    assert!(
        runner
            .calls()
            .contains(&"ecc repair --target codex --json".to_string())
    );
}

#[test]
fn gesundes_ziel_ist_bereit_ohne_aktion() {
    let runner = node().answer(DOCTOR_CMD, vec![ok(&healthy_claude())]);
    assert_eq!(
        Setup::new(&runner).prepare("claude", false).unwrap(),
        Readiness::Ready
    );
    assert!(!runner.calls().iter().any(|c| c.contains("install")));
}

#[test]
fn fehlende_rechte_bei_npm_werden_verstaendlich_gemeldet() {
    let runner = node()
        .answer(DOCTOR_CMD, vec![Err(RunError::NotFound("ecc".into()))])
        .answer(
            "npm install -g ecc-universal",
            vec![failed("npm ERR! code EACCES\nnpm ERR! permission denied")],
        );
    let err = Setup::new(&runner).prepare("claude", false).unwrap_err();
    assert!(err.message.contains("Schreibrechte"));
    assert!(!runner.calls().iter().any(|c| c.starts_with("ecc install")));
}
