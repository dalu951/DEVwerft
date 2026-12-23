use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use devwerft_core::ecc::{CommandOutput, CommandRunner, RunError};
use devwerft_core::learn::{
    Dismissed, InsightScope, Learning, LearningError, LearningSwitch, adopt_rule, adopted_rules,
    data_dir, parse_export, read_rules_file, remove_rule, rule_id_for, update_rule,
};

const EXPORT: &str = r#"# Instincts export
# Date: 2026-12-19T07:00:00
# Total: 2
# Scope: all
# Project: demo (a1b2c3d4e5f6)

---
id: prefer-functional-style
trigger: "when writing new functions"
confidence: 0.7
domain: code-style
source: session-observation
scope: project
project_id: a1b2c3d4e5f6
project_name: demo
---

# Prefer Functional Style

## Action
Use functional patterns over classes
when appropriate.

## Evidence
- Observed 5 instances

---
id: grep-before-edit
trigger: "when changing code"
confidence: 0.9
scope: global
---

Search with grep before editing a file.

"#;

#[test]
fn liest_erkenntnisse_aus_dem_export() {
    let insights = parse_export(EXPORT);
    assert_eq!(insights.len(), 2);
    let first = &insights[0];
    assert_eq!(first.id, "prefer-functional-style");
    assert_eq!(first.trigger, "when writing new functions");
    assert_eq!(
        first.action,
        "Use functional patterns over classes when appropriate."
    );
    assert!((first.confidence - 0.7).abs() < f32::EPSILON);
    assert_eq!(first.domain.as_deref(), Some("code-style"));
    assert_eq!(first.scope, InsightScope::Project);

    let second = &insights[1];
    assert_eq!(second.scope, InsightScope::Global);
    assert_eq!(second.action, "Search with grep before editing a file.");
    assert_eq!(second.domain, None);
}

#[test]
fn leerer_oder_kaputter_export_ergibt_nichts() {
    assert!(parse_export("").is_empty());
    assert!(parse_export("No instincts to export.").is_empty());
    assert!(parse_export("---\ntrigger: x\n---\nohne id\n").is_empty());
}

#[test]
fn uebernimmt_regeln_in_einen_eigenen_abschnitt() {
    let dir = tempfile::tempdir().unwrap();
    let agents = dir.path().join("AGENTS.md");
    fs::write(&agents, "# Regeln\n\n1. Tests zuerst.\n").unwrap();

    adopt_rule(
        dir.path(),
        "prefer-functional-style",
        "Wenn neue Funktionen: funktional",
    )
    .unwrap();
    adopt_rule(dir.path(), "grep", "Vor dem Ändern\nsuchen <!-- x -->").unwrap();

    let content = fs::read_to_string(&agents).unwrap();
    assert!(content.starts_with("# Regeln\n\n1. Tests zuerst.\n"));
    assert!(content.contains("## Gelernte Regeln"));
    assert_eq!(content.matches("## Gelernte Regeln").count(), 1);

    let rules = adopted_rules(dir.path()).unwrap();
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].id, "prefer-functional-style");
    assert_eq!(rules[0].text, "Wenn neue Funktionen: funktional");
    assert_eq!(rules[1].text, "Vor dem Ändern suchen ‹!-- x --›");

    // Gleiche Kennung ersetzt den Text.
    adopt_rule(dir.path(), "grep", "Erst suchen, dann ändern").unwrap();
    let rules = adopted_rules(dir.path()).unwrap();
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[1].text, "Erst suchen, dann ändern");

    remove_rule(dir.path(), "prefer-functional-style").unwrap();
    let rules = adopted_rules(dir.path()).unwrap();
    assert_eq!(rules.len(), 1);
    let content = fs::read_to_string(&agents).unwrap();
    assert!(content.contains("1. Tests zuerst."));
    assert!(!content.contains("funktional"));
}

#[test]
fn legt_agents_md_an_und_bindet_claude_md_ein() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("CLAUDE.md"), "# Projekt\n").unwrap();
    adopt_rule(dir.path(), "a", "Regel A").unwrap();
    assert!(dir.path().join("AGENTS.md").is_file());
    let claude = fs::read_to_string(dir.path().join("CLAUDE.md")).unwrap();
    assert!(claude.ends_with("@AGENTS.md\n"));

    // Nur einmal einbinden.
    adopt_rule(dir.path(), "b", "Regel B").unwrap();
    let claude = fs::read_to_string(dir.path().join("CLAUDE.md")).unwrap();
    assert_eq!(claude.matches("AGENTS.md").count(), 1);
}

#[test]
fn ohne_claude_md_wird_keine_angelegt() {
    let dir = tempfile::tempdir().unwrap();
    adopt_rule(dir.path(), "a", "Regel A").unwrap();
    assert!(!dir.path().join("CLAUDE.md").exists());
}

#[test]
fn leere_regel_wird_abgelehnt() {
    let dir = tempfile::tempdir().unwrap();
    assert!(adopt_rule(dir.path(), "a", "   ").is_err());
    assert!(adopt_rule(dir.path(), "", "Text").is_err());
}

#[test]
fn eigene_regeln_bekommen_eindeutige_kennungen() {
    let dir = tempfile::tempdir().unwrap();
    let id = rule_id_for(dir.path(), "Immer Prüfungen ausführen!").unwrap();
    assert_eq!(id, "eigene-immer-prufungen-ausfuhren");
    adopt_rule(dir.path(), &id, "Immer Prüfungen ausführen!").unwrap();
    let again = rule_id_for(dir.path(), "Immer Prüfungen ausführen!").unwrap();
    assert_eq!(again, "eigene-immer-prufungen-ausfuhren-2");
}

#[test]
fn verworfene_erkenntnisse_gelten_je_projekt() {
    let dir = tempfile::tempdir().unwrap();
    let store = Dismissed::new(dir.path().join("app/learning.json"));
    store.dismiss(Path::new("/p/eins/"), "x").unwrap();
    store.dismiss(Path::new("/p/eins"), "x").unwrap();
    store.dismiss(Path::new("/p/eins"), "y").unwrap();
    assert_eq!(store.list(Path::new("/p/eins")).unwrap(), vec!["x", "y"]);
    assert!(store.list(Path::new("/p/zwei")).unwrap().is_empty());
}

#[test]
fn datenordner_wie_bei_ecc() {
    // Unter Windows ist ein Pfad ohne Laufwerk nicht absolut.
    let root = if cfg!(windows) { "C:" } else { "" };
    let home = PathBuf::from(format!("{root}/home/a"));
    let home = home.as_path();
    let none = |_: &str| None;
    assert_eq!(
        data_dir(none, Some(home)).unwrap(),
        home.join(".local/share/ecc-homunculus")
    );
    let xdg = |key: &str| (key == "XDG_DATA_HOME").then(|| format!("{root}/data"));
    assert_eq!(
        data_dir(xdg, Some(home)).unwrap(),
        PathBuf::from(format!("{root}/data/ecc-homunculus"))
    );
    let own = |key: &str| (key == "CLV2_HOMUNCULUS_DIR").then(|| format!("{root}/eigen"));
    assert_eq!(
        data_dir(own, Some(home)).unwrap(),
        PathBuf::from(format!("{root}/eigen"))
    );
    let relative = |key: &str| (key == "CLV2_HOMUNCULUS_DIR").then(|| "rel".to_string());
    assert_eq!(
        data_dir(relative, Some(home)).unwrap(),
        home.join(".local/share/ecc-homunculus")
    );
}

#[test]
fn schalter_schreibt_benutzereinstellung() {
    let dir = tempfile::tempdir().unwrap();
    let switch = LearningSwitch::new(dir.path().join("h"));
    assert!(!switch.enabled());

    switch.set_enabled(true).unwrap();
    assert!(switch.enabled());

    // Vorhandene Einstellungen bleiben erhalten.
    let config = dir.path().join("h/config.json");
    fs::write(
        &config,
        r#"{"version":"2.1","observer":{"enabled":true,"run_interval_minutes":9}}"#,
    )
    .unwrap();
    switch.set_enabled(false).unwrap();
    assert!(!switch.enabled());
    assert!(dir.path().join("h/disabled").exists());
    let saved = fs::read_to_string(&config).unwrap();
    assert!(saved.contains("\"run_interval_minutes\": 9"));

    switch.set_enabled(true).unwrap();
    assert!(switch.enabled());
    assert!(!dir.path().join("h/disabled").exists());
}

/// Programm mit Argumenten und Umgebung je Aufruf.
type Call = (Vec<String>, Vec<(String, String)>);

struct FakeRunner {
    output: Result<CommandOutput, RunError>,
    calls: RefCell<Vec<Call>>,
}

impl FakeRunner {
    fn with(success: bool, stdout: &str) -> Self {
        Self {
            output: Ok(CommandOutput {
                success,
                stdout: stdout.into(),
                stderr: String::new(),
            }),
            calls: RefCell::default(),
        }
    }
}

impl CommandRunner for FakeRunner {
    fn run(&self, _program: &str, _args: &[&str]) -> Result<CommandOutput, RunError> {
        unreachable!("nur run_env")
    }

    fn run_env(
        &self,
        _dir: Option<&Path>,
        env: &[(&str, &str)],
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        let mut all = vec![program.to_string()];
        all.extend(args.iter().map(|a| a.to_string()));
        let env = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        self.calls.borrow_mut().push((all, env));
        self.output.clone()
    }
}

#[test]
fn liest_erkenntnisse_ueber_das_werkzeug() {
    let runner = FakeRunner::with(true, EXPORT);
    let learning = Learning::new(&runner, Some("/ecc/instinct-cli.py".into()));
    let insights = learning.insights(Path::new("/p/demo")).unwrap();
    assert_eq!(insights.len(), 2);
    let calls = runner.calls.borrow();
    assert_eq!(
        calls[0].0[1..],
        ["/ecc/instinct-cli.py", "export", "--scope", "all"]
    );
    assert_eq!(
        calls[0].1,
        vec![("CLAUDE_PROJECT_DIR".to_string(), "/p/demo".to_string())]
    );
}

#[test]
fn noch_nichts_gelernt_ist_kein_fehler() {
    let runner = FakeRunner::with(false, "No instincts to export.\n");
    let learning = Learning::new(&runner, Some("/x.py".into()));
    assert!(learning.insights(Path::new("/p")).unwrap().is_empty());
}

#[test]
fn ohne_werkzeug_oder_python_kommt_ein_klarer_fehler() {
    let runner = FakeRunner::with(true, "");
    let learning = Learning::new(&runner, None);
    assert_eq!(
        learning.insights(Path::new("/p")).unwrap_err(),
        LearningError::NotInstalled
    );

    let runner = FakeRunner {
        output: Err(RunError::NotFound("python3".into())),
        calls: RefCell::default(),
    };
    let learning = Learning::new(&runner, Some("/x.py".into()));
    assert_eq!(
        learning.insights(Path::new("/p")).unwrap_err(),
        LearningError::NoPython
    );
}

#[test]
fn gibt_fuer_alle_projekte_frei() {
    let runner = FakeRunner::with(true, "Promoted 1");
    let learning = Learning::new(&runner, Some("/x.py".into()));
    learning
        .promote(Path::new("/p"), "grep-before-edit")
        .unwrap();
    assert_eq!(
        runner.calls.borrow()[0].0[1..],
        ["/x.py", "promote", "grep-before-edit", "--force"]
    );
    assert!(learning.promote(Path::new("/p"), "--all").is_err());
}

#[test]
fn findet_das_werkzeug() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir
        .path()
        .join("home/.claude/skills/continuous-learning-v2/scripts/instinct-cli.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "").unwrap();
    let found = Learning::<FakeRunner>::locate_script(
        Some(&dir.path().join("npm/ecc-universal")),
        Some(&dir.path().join("home")),
    );
    assert_eq!(found, Some(script));
    assert_eq!(Learning::<FakeRunner>::locate_script(None, None), None);
}

#[test]
fn aktualisiert_und_liest_regeln_datei() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read_rules_file(dir.path()).unwrap(), "");

    adopt_rule(dir.path(), "r1", "Alte Regel").unwrap();
    let updated = update_rule(dir.path(), "r1", "Neue\nRegel <!-- x -->").unwrap();
    assert_eq!(updated.id, "r1");
    assert_eq!(updated.text, "Neue Regel ‹!-- x --›");
    assert!(update_rule(dir.path(), "r1", "   ").is_err());
    assert!(update_rule(dir.path(), "fehlt", "Text").is_err());

    let raw = read_rules_file(dir.path()).unwrap();
    assert!(raw.contains("Neue Regel ‹!-- x --›"));
    assert!(!raw.contains("Alte Regel"));
}
