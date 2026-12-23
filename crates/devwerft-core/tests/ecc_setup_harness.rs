//! Einrichtung je Harness (ADR-0017): geführte Installation für Codex und
//! Kimi Code, ECC-Adapter für OpenCode und Gemini CLI, Projektordner für
//! Harnesses, die je Projekt eingerichtet werden.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use devwerft_core::ecc::{CommandOutput, CommandRunner, Readiness, RunError, Setup, SetupStep};
use devwerft_core::harness::HarnessKind;

/// Fake-Runner: Antworten je Befehl (und Ordner), Aufrufe mit Ordner.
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
        self.run_in(None, program, args)
    }

    fn run_in(
        &self,
        dir: Option<&Path>,
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        let mut key = std::iter::once(program)
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(dir) = dir {
            key = format!("[{}] {key}", dir.display());
        }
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

fn doctor(targets: &[&str]) -> String {
    let results: Vec<String> = targets
        .iter()
        .map(|t| {
            format!(r#"{{"adapter":{{"id":"{t}-x","target":"{t}"}},"status":"ok","issues":[]}}"#)
        })
        .collect();
    format!(
        r#"{{"packageVersion":"2.2.3","results":[{}]}}"#,
        results.join(",")
    )
}

fn node() -> Runner {
    Runner::default().answer("node --version", vec![ok("v22.0.0")])
}

const PLUGIN_LIST_EMPTY: &str = "No plugins installed.\n";
const PLUGIN_LIST_ECC: &str = "Marketplace `ecc`\n\nPLUGIN   STATUS              VERSION  SOURCE\necc@ecc  installed, enabled  2.2.3    /home/nutzer/.codex/.tmp/marketplaces/ecc\n";
const GUIDED_OK: &str = r#"{"dryRun":false,"result":{"status":"complete","completed":[{"id":"codex","result":{"action":"installed"}}],"retryHarnesses":[]}}"#;

#[test]
fn codex_wird_ueber_die_gefuehrte_installation_eingerichtet() {
    let runner = node()
        .answer("ecc doctor --json", vec![ok(&doctor(&["claude"]))])
        .answer(
            "codex plugin list",
            // Prüfen, Prüfen vor dem Einrichten, Prüfen danach.
            vec![
                ok(PLUGIN_LIST_EMPTY),
                ok(PLUGIN_LIST_EMPTY),
                ok(PLUGIN_LIST_ECC),
            ],
        )
        .answer(
            "ecc install --guided --harness codex --yes --json",
            vec![ok(GUIDED_OK)],
        );
    let setup = Setup::new(&runner);
    assert_eq!(
        setup.check_harness(HarnessKind::Codex, None),
        Readiness::NeedsSetup {
            steps: vec![SetupStep::InstallTarget]
        }
    );
    assert_eq!(
        setup
            .prepare_harness(HarnessKind::Codex, None, false)
            .unwrap(),
        Readiness::Ready
    );
    assert!(
        runner
            .calls()
            .contains(&"ecc install --guided --harness codex --yes --json".to_string())
    );
}

#[test]
fn deaktiviertes_codex_plugin_gilt_als_nicht_eingerichtet() {
    let runner = node()
        .answer("ecc doctor --json", vec![ok(&doctor(&[]))])
        .answer(
            "codex plugin list",
            vec![ok("ecc@ecc  installed, disabled  2.2.3  /x\n")],
        );
    assert!(matches!(
        Setup::new(&runner).check_harness(HarnessKind::Codex, None),
        Readiness::NeedsSetup { .. }
    ));
}

#[test]
fn ohne_ecc_paket_kommt_fuer_codex_erst_das_paket() {
    let runner = node().answer(
        "ecc doctor --json",
        vec![Err(RunError::NotFound("ecc".into()))],
    );
    assert_eq!(
        Setup::new(&runner).check_harness(HarnessKind::Codex, None),
        Readiness::NeedsSetup {
            steps: vec![SetupStep::InstallPackage, SetupStep::InstallTarget]
        }
    );
    // Ohne Paket wird Codex gar nicht erst befragt.
    assert!(!runner.calls().iter().any(|c| c.starts_with("codex")));
}

#[test]
fn gefuehrte_teilinstallation_wird_als_fehler_gemeldet() {
    let runner = node()
        .answer("ecc doctor --json", vec![ok(&doctor(&[]))])
        .answer("codex plugin list", vec![ok(PLUGIN_LIST_EMPTY)])
        .answer(
            "ecc install --guided --harness codex --yes --json",
            vec![ok(
                r#"{"result":{"status":"failed","completed":[],"failure":{"id":"codex","message":"codex CLI not found"}}}"#,
            )],
        );
    let err = Setup::new(&runner)
        .prepare_harness(HarnessKind::Codex, None, false)
        .unwrap_err();
    assert_eq!(err.message, "codex CLI not found");
}

#[test]
fn kimi_wird_im_projektordner_eingerichtet() {
    let dir = std::env::temp_dir();
    let at = |cmd: &str| format!("[{}] {cmd}", dir.display());
    let runner = node()
        .answer(
            &at("ecc doctor --json"),
            vec![ok(&doctor(&[])), ok(&doctor(&["kimi"]))],
        )
        .answer(
            &at("ecc install --guided --harness kimi --profile developer --yes --json"),
            vec![ok(GUIDED_OK)],
        );
    let setup = Setup::new(&runner);
    assert_eq!(
        setup
            .prepare_harness(HarnessKind::Kimi, Some(&dir), true)
            .unwrap(),
        Readiness::Ready
    );
    assert!(runner.calls().contains(&at(
        "ecc install --guided --harness kimi --profile developer --yes --json"
    )));
}

#[test]
fn ohne_projekt_meldet_kimi_einrichtung_je_projekt() {
    let runner = node().answer("ecc doctor --json", vec![ok(&doctor(&["claude"]))]);
    assert_eq!(
        Setup::new(&runner).check_harness(HarnessKind::Kimi, None),
        Readiness::PerProject
    );
    // Fehlt Node.js, bleibt es blockiert.
    let runner = Runner::default();
    assert!(matches!(
        Setup::new(&runner).check_harness(HarnessKind::Gemini, None),
        Readiness::Blocked { .. }
    ));
}

#[test]
fn gemini_nutzt_den_adapter_im_projekt_und_opencode_im_benutzerordner() {
    let dir = std::env::temp_dir();
    let at = |cmd: &str| format!("[{}] {cmd}", dir.display());
    let runner = node()
        .answer(
            &at("ecc doctor --json"),
            vec![ok(&doctor(&[])), ok(&doctor(&["gemini"]))],
        )
        .answer(
            &at("ecc install --target gemini --profile developer --no-hooks --json"),
            vec![ok("{}")],
        )
        .answer(
            "ecc doctor --json",
            vec![ok(&doctor(&[])), ok(&doctor(&["opencode"]))],
        )
        .answer(
            "ecc install --target opencode --profile developer --no-hooks --json",
            vec![ok("{}")],
        );
    let setup = Setup::new(&runner);
    assert_eq!(
        setup
            .prepare_harness(HarnessKind::Gemini, Some(&dir), false)
            .unwrap(),
        Readiness::Ready
    );
    // OpenCode liegt im Benutzerordner: der Projektordner spielt keine Rolle.
    assert_eq!(
        setup
            .prepare_harness(HarnessKind::OpenCode, Some(&dir), false)
            .unwrap(),
        Readiness::Ready
    );
    let calls = runner.calls();
    assert!(calls.contains(&at(
        "ecc install --target gemini --profile developer --no-hooks --json"
    )));
    assert!(calls.contains(
        &"ecc install --target opencode --profile developer --no-hooks --json".to_string()
    ));
}

#[test]
fn das_paket_wird_nie_im_projektordner_installiert() {
    let dir = std::env::temp_dir();
    let at = |cmd: &str| format!("[{}] {cmd}", dir.display());
    let runner = node()
        .answer(
            &at("ecc doctor --json"),
            vec![
                Err(RunError::NotFound("ecc".into())),
                ok(&doctor(&["gemini"])),
            ],
        )
        .answer("npm install -g ecc-universal", vec![ok("")])
        .answer(
            &at("ecc install --target gemini --profile developer --no-hooks --json"),
            vec![ok("{}")],
        );
    Setup::new(&runner)
        .prepare_harness(HarnessKind::Gemini, Some(&dir), false)
        .unwrap();
    assert!(
        runner
            .calls()
            .contains(&"npm install -g ecc-universal".to_string())
    );
}

const CLAUDE_PLUGINS: &str = "claude plugin list --json";

#[test]
fn claude_mit_ecc_plugin_wird_nicht_doppelt_eingerichtet() {
    let runner = node()
        .answer("ecc doctor --json", vec![ok(&doctor(&[]))])
        .answer(
            CLAUDE_PLUGINS,
            vec![ok(
                r#"[{"id":"x@y","enabled":true},{"id":"ecc@ecc","scope":"user","enabled":true}]"#,
            )],
        );
    let setup = Setup::new(&runner);
    assert_eq!(
        setup
            .prepare_harness(HarnessKind::Claude, None, false)
            .unwrap(),
        Readiness::Ready
    );
    assert!(!runner.calls().iter().any(|c| c.starts_with("ecc install")));
}

#[test]
fn abgeschaltetes_oder_fremdes_plugin_ersetzt_die_einrichtung_nicht() {
    for list in [
        r#"[{"id":"ecc@ecc","scope":"user","enabled":false}]"#,
        r#"[{"id":"ecc@ecc","scope":"project","enabled":true}]"#,
        r#"[{"id":"eccentric@x","scope":"user","enabled":true}]"#,
        "No plugins installed.",
    ] {
        let runner = node()
            .answer("ecc doctor --json", vec![ok(&doctor(&[]))])
            .answer(CLAUDE_PLUGINS, vec![ok(list)]);
        assert!(
            matches!(
                Setup::new(&runner).check_harness(HarnessKind::Claude, None),
                Readiness::NeedsSetup { .. }
            ),
            "{list}"
        );
    }
}

#[test]
fn ohne_auskunft_ueber_plugins_wird_nichts_eingerichtet() {
    let runner = node()
        .answer("ecc doctor --json", vec![ok(&doctor(&[]))])
        .answer(CLAUDE_PLUGINS, vec![failed("gesperrt")]);
    assert!(matches!(
        Setup::new(&runner)
            .prepare_harness(HarnessKind::Claude, None, false)
            .unwrap(),
        Readiness::Blocked { .. }
    ));
    assert!(!runner.calls().iter().any(|c| c.starts_with("ecc install")));
}

#[test]
fn altes_claude_ohne_plugin_abfrage_wird_eingerichtet() {
    let runner = node()
        .answer("ecc doctor --json", vec![ok(&doctor(&[]))])
        .answer(
            CLAUDE_PLUGINS,
            vec![failed("error: unknown option '--json'")],
        );
    assert!(matches!(
        Setup::new(&runner).check_harness(HarnessKind::Claude, None),
        Readiness::NeedsSetup { .. }
    ));
}
