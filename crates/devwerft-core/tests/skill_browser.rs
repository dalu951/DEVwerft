//! Verhaltenstests für den Skill-Browser. Die Fixtures stammen aus der echten
//! Ausgabe von `ecc-universal@2.2.3` (gekürzt), externe Aufrufe laufen über einen
//! Fake-Runner.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use devwerft_core::ecc::{CommandOutput, CommandRunner, RunError, SkillBrowser, SkillError};

const CATALOG: &str = include_str!("fixtures/catalog-skills.json");
const INSTALLED: &str = include_str!("fixtures/list-installed-claude.json");
const INSTALLED_EMPTY: &str = include_str!("fixtures/list-installed-empty.json");

const CATALOG_CMD: &str = "ecc catalog components --family skill --json";
const LIST_CMD: &str = "ecc list-installed --target claude --json";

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

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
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

fn failed(stderr: &str) -> Result<CommandOutput, RunError> {
    Ok(CommandOutput {
        success: false,
        stdout: String::new(),
        stderr: stderr.to_string(),
    })
}

fn package_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ecc-package")
}

fn installed_runner() -> FakeRunner {
    FakeRunner::default()
        .answer(CATALOG_CMD, ok(CATALOG))
        .answer(LIST_CMD, ok(INSTALLED))
}

// ---------- Übersicht ----------

#[test]
fn uebersicht_zeigt_alle_skills_mit_installationsstand() {
    let runner = installed_runner();
    let overview = SkillBrowser::new(&runner).overview("claude").unwrap();

    assert_eq!(overview.target, "claude");
    assert_eq!(overview.ecc_version.as_deref(), Some("2.2.3"));
    let names: Vec<_> = overview.skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "api-design",
            "rust-patterns",
            "tdd-workflow",
            "unified-memory",
            "verification-loop"
        ]
    );
    let installed: Vec<_> = overview
        .skills
        .iter()
        .filter(|s| s.installed)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(
        installed,
        [
            "api-design",
            "tdd-workflow",
            "unified-memory",
            "verification-loop"
        ]
    );
}

#[test]
fn skills_im_selben_modul_werden_als_gebuendelt_markiert() {
    let runner = installed_runner();
    let overview = SkillBrowser::new(&runner).overview("claude").unwrap();
    let tdd = overview
        .skills
        .iter()
        .find(|s| s.name == "tdd-workflow")
        .unwrap();
    assert_eq!(tdd.bundled_with, ["verification-loop"]);
    let api = overview
        .skills
        .iter()
        .find(|s| s.name == "api-design")
        .unwrap();
    assert!(api.bundled_with.is_empty());
}

#[test]
fn ohne_installation_ist_nichts_installiert_und_version_leer() {
    let runner = FakeRunner::default()
        .answer(CATALOG_CMD, ok(CATALOG))
        .answer(LIST_CMD, ok(INSTALLED_EMPTY));
    let overview = SkillBrowser::new(&runner).overview("claude").unwrap();
    assert_eq!(overview.ecc_version, None);
    assert!(overview.skills.iter().all(|s| !s.installed));
}

#[test]
fn beschreibung_und_herkunft_kommen_aus_skill_md() {
    let runner = installed_runner();
    let overview = SkillBrowser::new(&runner)
        .with_package_root(package_root())
        .overview("claude")
        .unwrap();
    let api = overview
        .skills
        .iter()
        .find(|s| s.name == "api-design")
        .unwrap();
    assert!(api.description.starts_with("REST API design patterns"));
    assert_eq!(api.origin.as_deref(), Some("ECC"));
    let tdd = overview
        .skills
        .iter()
        .find(|s| s.name == "tdd-workflow")
        .unwrap();
    assert_eq!(
        tdd.description,
        "Test-driven development workflow: write a failing test first."
    );
}

#[test]
fn ohne_skill_md_bleibt_die_katalogbeschreibung() {
    let runner = installed_runner();
    let overview = SkillBrowser::new(&runner).overview("claude").unwrap();
    let rust = overview
        .skills
        .iter()
        .find(|s| s.name == "rust-patterns")
        .unwrap();
    assert_eq!(
        rust.description,
        "Install only the rust-patterns skill directory."
    );
    assert_eq!(rust.origin, None);
}

#[test]
fn fehlendes_ecc_wird_als_eigener_fehler_gemeldet() {
    let runner = FakeRunner::default();
    let err = SkillBrowser::new(&runner).overview("claude").unwrap_err();
    assert_eq!(err, SkillError::EccMissing);
}

#[test]
fn unlesbarer_katalog_wird_gemeldet() {
    let runner = FakeRunner::default().answer(CATALOG_CMD, ok("kein json"));
    let err = SkillBrowser::new(&runner).overview("claude").unwrap_err();
    assert!(matches!(err, SkillError::Unreadable { .. }));
}

#[test]
fn unbekanntes_ziel_wird_abgelehnt_ohne_aufruf() {
    let runner = FakeRunner::default();
    let err = SkillBrowser::new(&runner).overview("--help").unwrap_err();
    assert_eq!(err, SkillError::InvalidTarget("--help".into()));
    assert!(runner.calls().is_empty());
}

// ---------- Installation ----------

#[test]
fn installation_ruft_ecc_install_mit_skill_auf() {
    let runner = installed_runner().answer(
        "ecc install --target claude --skills rust-patterns --json",
        ok("{}"),
    );
    SkillBrowser::new(&runner)
        .install("claude", "skill:rust-patterns")
        .unwrap();
    assert_eq!(
        runner.calls().last().unwrap(),
        "ecc install --target claude --skills rust-patterns --json"
    );
}

#[test]
fn installation_unbekannter_skills_wird_abgelehnt() {
    let runner = installed_runner();
    let err = SkillBrowser::new(&runner)
        .install("claude", "skill:gibt-es-nicht")
        .unwrap_err();
    assert_eq!(err, SkillError::UnknownSkill("skill:gibt-es-nicht".into()));
    assert!(!runner.calls().iter().any(|c| c.starts_with("ecc install")));
}

#[test]
fn fehlgeschlagene_installation_liefert_ecc_meldung() {
    let runner = installed_runner().answer(
        "ecc install --target claude --skills rust-patterns --json",
        failed("Error: Missing dependency 'sql.js'.\n"),
    );
    let err = SkillBrowser::new(&runner)
        .install("claude", "skill:rust-patterns")
        .unwrap_err();
    assert_eq!(
        err,
        SkillError::Failed {
            step: "ecc install".into(),
            message: "Error: Missing dependency 'sql.js'.".into()
        }
    );
}

// ---------- Entfernen ----------

#[test]
fn entfernplan_nennt_mitentfernte_skills_und_restmodule() {
    let runner = installed_runner();
    let plan = SkillBrowser::new(&runner)
        .removal_plan("claude", "skill:tdd-workflow")
        .unwrap();
    assert_eq!(plan.removed_modules, ["workflow-quality"]);
    assert_eq!(plan.also_removed, ["verification-loop"]);
    assert_eq!(
        plan.remaining_modules,
        [
            "agents-core",
            "commands-core",
            "platform-configs",
            "rules-core",
            "skill-api-design",
            "skill-unified-memory"
        ]
    );
    assert!(!plan.hooks_enabled);
}

#[test]
fn nicht_installierter_skill_kann_nicht_entfernt_werden() {
    let runner = installed_runner();
    let err = SkillBrowser::new(&runner)
        .removal_plan("claude", "skill:rust-patterns")
        .unwrap_err();
    assert_eq!(err, SkillError::NotInstalled("skill:rust-patterns".into()));
}

const REINSTALL: &str = "ecc install --target claude --modules agents-core,commands-core,platform-configs,rules-core,skill-unified-memory,workflow-quality --no-hooks --json";

#[test]
fn entfernen_prueft_erst_trocken_dann_deinstalliert_und_installiert_rest() {
    let dry = REINSTALL.replace(" --json", " --dry-run --json");
    let runner = installed_runner()
        .answer(&dry, ok("{}"))
        .answer("ecc uninstall --target claude --json", ok("{}"))
        .answer(REINSTALL, ok("{}"));
    SkillBrowser::new(&runner)
        .remove("claude", "skill:api-design")
        .unwrap();
    let calls = runner.calls();
    let tail: Vec<_> = calls.iter().rev().take(3).rev().cloned().collect();
    assert_eq!(
        tail,
        [
            dry,
            "ecc uninstall --target claude --json".to_string(),
            REINSTALL.to_string()
        ]
    );
}

#[test]
fn scheitert_der_trockenlauf_wird_nichts_deinstalliert() {
    let dry = REINSTALL.replace(" --json", " --dry-run --json");
    let runner = installed_runner().answer(&dry, failed("Error: unknown module"));
    let err = SkillBrowser::new(&runner)
        .remove("claude", "skill:api-design")
        .unwrap_err();
    assert!(matches!(err, SkillError::Failed { .. }));
    assert!(!runner.calls().iter().any(|c| c.contains("uninstall")));
}

#[test]
fn scheitert_die_neuinstallation_nennt_der_fehler_den_befehl_zum_nachholen() {
    let dry = REINSTALL.replace(" --json", " --dry-run --json");
    let runner = installed_runner()
        .answer(&dry, ok("{}"))
        .answer("ecc uninstall --target claude --json", ok("{}"))
        .answer(REINSTALL, failed("Error: kaputt"));
    let err = SkillBrowser::new(&runner)
        .remove("claude", "skill:api-design")
        .unwrap_err();
    let SkillError::Failed { step, message } = err else {
        panic!("falscher Fehler: {err:?}");
    };
    assert_eq!(step, "ecc install");
    assert!(message.contains("Error: kaputt"));
    assert!(message.contains(&REINSTALL.replace(" --json", "")));
}

#[test]
fn letzter_skill_entfernen_deinstalliert_nur() {
    // Nur api-design installiert: nach dem Entfernen bleibt höchstens
    // platform-configs, das ECC ohnehin automatisch ergänzt.
    let installed = r#"{"records":[{"adapter":{"id":"claude-home","target":"claude","kind":"home"},
        "exists":true,"state":{"source":{"repoVersion":"2.2.3"},"request":{"hookConsent":null},
        "operations":[{"moduleId":"platform-configs"},{"moduleId":"skill-api-design"}]}}]}"#;
    let runner = FakeRunner::default()
        .answer(CATALOG_CMD, ok(CATALOG))
        .answer(LIST_CMD, ok(installed))
        .answer("ecc uninstall --target claude --json", ok("{}"));
    SkillBrowser::new(&runner)
        .remove("claude", "skill:api-design")
        .unwrap();
    assert_eq!(
        runner.calls().last().unwrap(),
        "ecc uninstall --target claude --json"
    );
}

#[test]
fn hooks_bleiben_aktiv_wenn_hook_runtime_installiert_ist() {
    let installed = r#"{"records":[{"adapter":{"id":"claude-home","target":"claude","kind":"home"},
        "exists":true,"state":{"source":{"repoVersion":"2.2.3"},"request":{"hookConsent":"enabled"},
        "operations":[{"moduleId":"hooks-runtime"},{"moduleId":"skill-api-design"},{"moduleId":"rules-core"}]}}]}"#;
    let runner = FakeRunner::default()
        .answer(CATALOG_CMD, ok(CATALOG))
        .answer(LIST_CMD, ok(installed));
    let plan = SkillBrowser::new(&runner)
        .removal_plan("claude", "skill:api-design")
        .unwrap();
    assert!(plan.hooks_enabled);
    assert_eq!(plan.remaining_modules, ["hooks-runtime", "rules-core"]);
}

#[test]
fn projektziel_braucht_projektordner() {
    let runner = installed_runner();
    let err = SkillBrowser::new(&runner)
        .overview("claude-project")
        .unwrap_err();
    assert_eq!(err, SkillError::MissingProject);
}

#[test]
fn projektziel_fuehrt_ecc_im_projektordner_aus() {
    #[derive(Default)]
    struct DirRunner {
        calls: RefCell<Vec<(Option<PathBuf>, String)>>,
    }
    impl CommandRunner for DirRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
            self.run_in(None, program, args)
        }
        fn run_in(
            &self,
            dir: Option<&std::path::Path>,
            program: &str,
            args: &[&str],
        ) -> Result<CommandOutput, RunError> {
            let cmd = std::iter::once(program)
                .chain(args.iter().copied())
                .collect::<Vec<_>>()
                .join(" ");
            self.calls
                .borrow_mut()
                .push((dir.map(PathBuf::from), cmd.clone()));
            if cmd == CATALOG_CMD {
                return ok(CATALOG);
            }
            if cmd.starts_with("ecc list-installed") {
                return ok(INSTALLED_EMPTY);
            }
            ok("{}")
        }
    }

    let runner = DirRunner::default();
    let project = PathBuf::from("/tmp/demo-project");
    let overview = SkillBrowser::new(&runner)
        .with_workdir(&project)
        .overview("claude-project")
        .unwrap();
    assert_eq!(overview.target, "claude-project");
    SkillBrowser::new(&runner)
        .with_workdir(&project)
        .install("claude-project", "skill:api-design")
        .unwrap();

    let calls = runner.calls.borrow();
    assert!(calls.iter().any(|(d, c)| d.is_none() && c == CATALOG_CMD));
    assert!(
        calls
            .iter()
            .any(|(d, c)| d.as_deref() == Some(project.as_path())
                && c == "ecc list-installed --target claude-project --json")
    );
    assert!(
        calls
            .iter()
            .any(|(d, c)| d.as_deref() == Some(project.as_path())
                && c == "ecc install --target claude-project --skills api-design --json")
    );
}

#[test]
fn detail_liest_skill_md_ohne_frontmatter() {
    let dir = tempfile::tempdir().unwrap();
    let skill_dir = dir.path().join("skills/api-design");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: api-design\ndescription: \"REST-Entwurf\"\nmetadata:\n  origin: ECC\n---\n\n# API Design\n\nKlare Endpunkte entwerfen.\n",
    )
    .unwrap();
    let runner = installed_runner();
    let detail = SkillBrowser::new(&runner)
        .with_package_root(dir.path())
        .detail("claude", "skill:api-design")
        .unwrap();
    assert_eq!(detail.name, "api-design");
    assert_eq!(detail.description, "REST-Entwurf");
    assert_eq!(detail.origin.as_deref(), Some("ECC"));
    assert!(detail.installed);
    assert!(detail.body.starts_with("# API Design"));
    assert!(!detail.body.contains("metadata:"));
}
