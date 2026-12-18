//! Verhaltenstests für den ECC-Manager. Alle externen Aufrufe laufen über einen
//! Fake-Runner, damit die Tests ohne Node.js und ohne ECC-Installation laufen.

use std::cell::RefCell;
use std::collections::HashMap;

use devwerft_core::ecc::{
    CommandOutput, CommandRunner, EccManager, EccState, Health, NodeState, RunError,
};

const DOCTOR_EMPTY: &str = include_str!("fixtures/doctor-empty.json");
const DOCTOR_MIXED: &str = include_str!("fixtures/doctor-mixed.json");

#[derive(Default)]
struct FakeRunner {
    answers: HashMap<String, Result<CommandOutput, RunError>>,
    calls: RefCell<Vec<String>>,
}

impl FakeRunner {
    fn answer(mut self, cmd: &str, result: Result<CommandOutput, RunError>) -> Self {
        self.answers.insert(cmd.to_string(), result);
        self
    }
}

impl CommandRunner for FakeRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let key = std::iter::once(program)
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
        self.calls.borrow_mut().push(key.clone());
        self.answers
            .get(&key)
            .cloned()
            .unwrap_or(Err(RunError::NotFound(program.to_string())))
    }
}

fn ok(stdout: &str) -> Result<CommandOutput, RunError> {
    Ok(CommandOutput {
        success: true,
        stdout: stdout.to_string(),
        stderr: String::new(),
    })
}

#[test]
fn node_fehlt_meldet_missing_und_fragt_ecc_nicht_ab() {
    let runner = FakeRunner::default();
    let status = EccManager::new(&runner).status();

    assert_eq!(status.node, NodeState::Missing);
    assert_eq!(status.ecc, EccState::Unknown);
    assert_eq!(status.health, Health::Blocked);
    assert_eq!(runner.calls.borrow().as_slice(), ["node --version"]);
}

#[test]
fn zu_altes_node_wird_erkannt() {
    let runner = FakeRunner::default().answer("node --version", ok("v16.20.2\n"));
    let status = EccManager::new(&runner).status();

    assert_eq!(
        status.node,
        NodeState::TooOld {
            version: "16.20.2".into()
        }
    );
    assert_eq!(status.health, Health::Blocked);
}

#[test]
fn ecc_nicht_installiert() {
    let runner = FakeRunner::default().answer("node --version", ok("v22.23.5\n"));
    let status = EccManager::new(&runner).status();

    assert_eq!(
        status.node,
        NodeState::Ok {
            version: "22.23.5".into()
        }
    );
    assert_eq!(status.ecc, EccState::NotInstalled);
    assert_eq!(status.health, Health::NeedsSetup);
}

#[test]
fn ecc_ohne_harness_ziele_braucht_einrichtung() {
    let runner = FakeRunner::default()
        .answer("node --version", ok("v22.23.5"))
        .answer("ecc doctor --json", ok(DOCTOR_EMPTY));
    let status = EccManager::new(&runner).status();

    match &status.ecc {
        EccState::Installed { version, targets } => {
            assert_eq!(version, "2.2.3");
            assert!(targets.is_empty());
        }
        other => panic!("unerwartet: {other:?}"),
    }
    assert_eq!(status.health, Health::NeedsSetup);
}

#[test]
fn gemischter_doctor_bericht_ergibt_fehlerstatus_je_ziel() {
    let runner = FakeRunner::default()
        .answer("node --version", ok("v22.23.5"))
        .answer("ecc doctor --json", ok(DOCTOR_MIXED));
    let status = EccManager::new(&runner).status();

    let EccState::Installed { targets, .. } = &status.ecc else {
        panic!("ECC sollte installiert sein");
    };
    let summary: Vec<_> = targets
        .iter()
        .map(|t| (t.target.as_str(), t.health))
        .collect();
    assert_eq!(
        summary,
        [
            ("claude", Health::Healthy),
            ("qwen", Health::Warnings),
            ("codex", Health::Errors)
        ]
    );
    assert_eq!(targets[2].issues[0].code, "missing-managed-files");
    assert_eq!(status.health, Health::Errors);
}

#[test]
fn kaputte_doctor_ausgabe_wird_als_fehler_gemeldet_statt_zu_paniken() {
    let runner = FakeRunner::default()
        .answer("node --version", ok("v22.23.5"))
        .answer("ecc doctor --json", ok("das ist kein json"));
    let status = EccManager::new(&runner).status();

    assert!(matches!(status.ecc, EccState::Unreadable { .. }));
    assert_eq!(status.health, Health::Errors);
}

#[test]
fn doctor_mit_exit_code_ungleich_null_aber_gueltigem_json_wird_ausgewertet() {
    // `ecc doctor` beendet sich bei Befunden mit Code 1, liefert aber trotzdem JSON.
    let runner = FakeRunner::default()
        .answer("node --version", ok("v22.23.5"))
        .answer(
            "ecc doctor --json",
            Ok(CommandOutput {
                success: false,
                stdout: DOCTOR_MIXED.into(),
                stderr: String::new(),
            }),
        );
    let status = EccManager::new(&runner).status();

    assert_eq!(status.health, Health::Errors);
    assert!(matches!(status.ecc, EccState::Installed { .. }));
}

#[test]
fn status_ist_als_json_fuer_die_oberflaeche_serialisierbar() {
    let runner = FakeRunner::default()
        .answer("node --version", ok("v22.23.5"))
        .answer("ecc doctor --json", ok(DOCTOR_MIXED));
    let status = EccManager::new(&runner).status();

    let json = serde_json::to_value(&status).expect("serialisierbar");
    assert_eq!(json["health"], "errors");
    assert_eq!(json["node"]["state"], "ok");
    assert_eq!(json["ecc"]["state"], "installed");
    assert_eq!(json["ecc"]["targets"][1]["target"], "qwen");
}
