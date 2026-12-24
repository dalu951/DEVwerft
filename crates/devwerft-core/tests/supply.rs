//! Pakete in Arbeitskopien einspielen, bevor Prüfungen laufen (ADR-0095). Mit
//! echtem Git, nachgebautem Paketverzeichnis und einem Werkzeug, das nur
//! aufschreibt, was es tun soll.

#[path = "common/registry.rs"]
mod registry;

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use devwerft_core::automation::work::{Desk, revise};
use devwerft_core::automation::{Cause, Outcome};
use devwerft_core::care::{Apart, Cooldown, DirRunner, Inspector, PackageGate};
use devwerft_core::copies::{Copies, CopySettings, SetupRun};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, CheckOutcome, Checker, FlowError, SystemChecker,
};
use devwerft_core::git::Repo;
use registry::{Registry, now};

const DAY: i64 = 24;
const OLD: i64 = 400 * DAY;

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

type Answer = Rc<dyn Fn(&Path, &str) -> Result<bool, RunError>>;

/// Schreibt Befehle mit. Installationen legen den Ordner mit den Paketen an.
#[derive(Clone)]
struct Tool {
    calls: Rc<RefCell<Vec<String>>>,
    env: Rc<RefCell<Vec<(String, String)>>>,
    answer: Answer,
}

impl Tool {
    fn new(answer: impl Fn(&Path, &str) -> Result<bool, RunError> + 'static) -> Self {
        Self {
            calls: Rc::default(),
            env: Rc::default(),
            answer: Rc::new(answer),
        }
    }

    fn fine() -> Self {
        Self::new(|_, _| Ok(true))
    }

    /// Bisherige Befehle. Die Liste ist danach leer.
    fn calls(&self) -> Vec<String> {
        self.calls.take()
    }

    fn env(&self, name: &str) -> Option<String> {
        let env = self.env.borrow();
        env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
    }
}

impl DirRunner for Tool {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let program = Path::new(program)
            .strip_prefix(dir)
            .map_or(program.to_string(), |p| p.display().to_string())
            .replace('\\', "/");
        let line = format!("{program} {}", args.join(" "));
        self.calls.borrow_mut().push(line.clone());
        let success = (self.answer)(dir, &line)?;
        if success && (line.contains(" ci") || line.contains("install")) {
            fs::create_dir_all(dir.join("node_modules")).unwrap();
        }
        Ok(CommandOutput {
            success,
            stdout: String::new(),
            stderr: if success { "" } else { "Fehler im Werkzeug" }.into(),
        })
    }

    fn run_apart(
        &self,
        place: &Apart<'_>,
        program: &str,
        args: &[&str],
    ) -> Result<CommandOutput, RunError> {
        self.env.replace(place.env.to_vec());
        self.run_in(place.dir, program, args)
    }
}

const MANIFEST: &str = r#"{"scripts":{"test":"node --test"},"dependencies":{"a":"^1.0.0"}}"#;

fn lock(packages: &[(&str, &str)]) -> String {
    let entries: Vec<String> = packages
        .iter()
        .map(|(name, version)| format!(r#""node_modules/{name}":{{"version":"{version}"}}"#))
        .collect();
    format!(
        r#"{{"lockfileVersion":3,"packages":{{"":{{}},{}}}}}"#,
        entries.join(",")
    )
}

struct Project {
    dir: tempfile::TempDir,
    root: PathBuf,
    repo: Repo,
    copies: Copies,
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("projekt");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        let repo = Repo::open(&root).unwrap();
        let copies = Copies::new(
            dir.path().join("config/arbeitskopien.json"),
            dir.path().join("home"),
            dir.path().join("kopien"),
        );
        let project = Self {
            dir,
            root,
            repo,
            copies,
        };
        project.commit(files);
        project
    }

    fn commit(&self, files: &[(&str, &str)]) {
        for (file, text) in files {
            let path = self.root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        git(&self.root, &["add", "."]);
        git(&self.root, &["commit", "-qm", "stand"]);
    }

    fn node() -> Self {
        Self::new(&[
            ("package.json", MANIFEST),
            ("package-lock.json", &lock(&[("a", "1.0.0")])),
        ])
    }

    fn desk(&self) -> Desk<'_> {
        Desk::open_at(&self.copies, &self.repo, "PR 3", "claude", "main").unwrap()
    }

    fn settings(&self, setup: &str) {
        let settings = CopySettings {
            setup: setup.into(),
            ..CopySettings::default()
        };
        self.copies.save(&self.repo, &settings).unwrap();
    }
}

fn registry() -> Registry {
    Registry::default().package("npm", "a", &[("1.0.0", OLD), ("1.1.0", OLD)])
}

fn checker<'a>(
    project: &Project,
    desk: &Desk<'_>,
    tool: &Tool,
    registry: &'a Registry,
) -> SystemChecker<'a, Tool> {
    let inspector = Inspector::new(registry, Cooldown::default(), now());
    let gate = PackageGate::with_inspector(&desk.path, inspector).compared_to(&project.root);
    SystemChecker::new(&desk.path, tool.clone())
        .guarded(gate)
        .supplied(desk.supplier().unwrap())
}

type Step = Box<dyn FnMut(&Path)>;

struct Script {
    dir: PathBuf,
    steps: Vec<Step>,
    prompts: Vec<String>,
}

impl Agent for Script {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.prompts.push(step.prompt.clone());
        self.steps.remove(0)(&self.dir);
        Ok(AgentReply {
            success: true,
            summary: "Fertig".into(),
        })
    }
}

fn writes(file: &'static str, text: String) -> Step {
    Box::new(move |dir| fs::write(dir.join(file), &text).unwrap())
}

fn work(desk: &Desk<'_>, checker: &dyn Checker, steps: Vec<Step>) -> (Outcome, Vec<String>) {
    let mut agent = Script {
        dir: desk.path.clone(),
        steps,
        prompts: Vec::new(),
    };
    let cancel = AtomicBool::new(false);
    let done = revise(&mut agent, "Auftrag".into(), true, desk, checker, &cancel).unwrap();
    (done, agent.prompts)
}

fn tests(outcome: &Outcome) -> (CheckOutcome, String) {
    let note = outcome
        .checks
        .iter()
        .find(|c| c.name.starts_with("Tests"))
        .unwrap();
    (note.outcome, note.why.clone().unwrap_or_default())
}

#[test]
fn pakete_kommen_vor_dem_agenten_und_die_tests_laufen() {
    let project = Project::node();
    let desk = project.desk();
    let (tool, registry) = (Tool::fine(), registry());
    let checker = checker(&project, &desk, &tool, &registry);
    let seen = tool.clone();
    let agent: Step = Box::new(move |dir| {
        assert_eq!(*seen.calls.borrow(), ["npm ci"], "schon vor dem Agenten");
        fs::write(dir.join("neu.js"), "1").unwrap();
    });
    let (done, prompts) = work(&desk, &checker, vec![agent]);
    assert_eq!(tests(&done), (CheckOutcome::Passed, String::new()));
    assert_eq!(tool.calls(), ["npm ci", "npm run test"]);
    assert_eq!(prompts, ["Auftrag"]);
    // `node_modules` steht hier nicht in .gitignore und zählt trotzdem nicht.
    assert_eq!(done.files, ["neu.js"]);
    // Nichts Neues, also auch keine Anfrage.
    assert!(registry.requests.lock().unwrap().is_empty());
}

#[test]
fn installationsskripte_bleiben_aus() {
    let project = Project::node();
    let desk = project.desk();
    let (tool, registry) = (Tool::fine(), registry());
    checker(&project, &desk, &tool, &registry).supply();
    for (name, value) in [
        ("npm_config_ignore_scripts", "true"),
        ("YARN_IGNORE_SCRIPTS", "true"),
        ("YARN_ENABLE_SCRIPTS", "false"),
    ] {
        assert_eq!(tool.env(name).as_deref(), Some(value));
    }
}

#[test]
fn zu_neue_pakete_des_pull_requests_werden_nicht_geholt() {
    let project = Project::node();
    let main = project.desk();
    git(&project.root, &["checkout", "-qb", "suche"]);
    project.commit(&[
        (
            "package.json",
            r#"{"scripts":{"test":"node --test"},"dependencies":{"a":"^1.0.0","frisch":"1.0.0"}}"#,
        ),
        (
            "package-lock.json",
            &lock(&[("a", "1.0.0"), ("frisch", "1.0.0")]),
        ),
    ]);
    git(&project.root, &["checkout", "-q", "main"]);
    let desk = Desk::open_at(&project.copies, &project.repo, "PR", "claude", "suche").unwrap();
    let young = registry().package("npm", "frisch", &[("1.0.0", 1)]);
    let tool = Tool::fine();
    let (done, prompts) = work(
        &desk,
        &checker(&project, &desk, &tool, &young),
        vec![writes("neu.js", "1".into())],
    );
    let (outcome, why) = tests(&done);
    assert_eq!(outcome, CheckOutcome::Unavailable);
    assert!(why.contains("„frisch 1.0.0“ ist zu neu"), "{why}");
    assert!(tool.calls().is_empty(), "nichts geholt, nichts gestartet");
    // Der Agent soll das nicht selbst nachholen und den PR nicht umbauen.
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("Do not install them yourself"));

    // Reif: Dann läuft alles.
    let ripe = registry().package("npm", "frisch", &[("1.0.0", OLD)]);
    let (done, _) = work(
        &desk,
        &checker(&project, &desk, &tool, &ripe),
        vec![writes("neu.js", "2".into())],
    );
    assert_eq!(tests(&done).0, CheckOutcome::Passed);

    // Ohne Netz lässt sich nichts beurteilen, also läuft auch nichts.
    tool.calls();
    let offline = Registry {
        offline: true,
        ..registry()
    };
    let supply = checker(&project, &desk, &tool, &offline).supply();
    assert!(supply.gaps[0].why.contains("ließen sich nicht prüfen"));
    // Der Hauptbranch bringt nichts Neues mit und braucht die Prüfung nicht.
    let supply = checker(&project, &main, &tool, &offline).supply();
    assert!(supply.gaps.is_empty());
}

#[test]
fn laesst_sich_nichts_installieren_steht_der_grund_da_und_der_rest_laeuft() {
    let project = Project::new(&[
        ("package.json", MANIFEST),
        ("package-lock.json", &lock(&[("a", "1.0.0")])),
        ("Cargo.toml", "[package]\nname = \"x\"\n"),
    ]);
    let desk = project.desk();
    let registry = registry();
    let tool = Tool::new(|_, line| Ok(line != "npm ci"));
    let (done, prompts) = work(
        &desk,
        &checker(&project, &desk, &tool, &registry),
        vec![writes("neu.js", "1".into())],
    );
    let note = |name: &str| done.checks.iter().find(|c| c.name == name).unwrap();
    assert_eq!(note("Tests (Rust)").outcome, CheckOutcome::Passed);
    let node = note("Tests (Node)");
    assert_eq!(node.outcome, CheckOutcome::Unavailable);
    let why = node.why.as_deref().unwrap();
    assert!(
        why.contains("(npm ci)") && why.contains("Fehler im Werkzeug"),
        "{why}"
    );
    // Kein Fehler des Agenten: Er wird nicht zum Nachbessern geschickt, und
    // derselbe Versuch wiederholt sich nicht.
    assert_eq!(prompts.len(), 1);
    assert_eq!(tool.calls().iter().filter(|c| *c == "npm ci").count(), 1);

    let tool = Tool::new(|_, line| match line {
        "npm ci" => Err(RunError::NotFound("npm".into())),
        _ => Ok(true),
    });
    let supply = checker(&project, &desk, &tool, &registry).supply();
    assert!(supply.gaps[0].why.contains("npm ist nicht installiert."));
    assert!(supply.broken.is_empty());
}

#[test]
fn aendert_der_agent_die_paketlisten_wird_neu_installiert() {
    let project = Project::node();
    let desk = project.desk();
    let registry = registry();
    // Eine Sperrdatei, die nicht zum Manifest passt, lehnt `npm ci` ab.
    let tool = Tool::new(|dir, line| {
        let text = |file: &str| fs::read_to_string(dir.join(file)).unwrap();
        Ok(line != "npm ci"
            || text("package.json").contains("^1.1.0")
                == text("package-lock.json").contains("1.1.0"))
    });
    let raised = MANIFEST.replace("^1.0.0", "^1.1.0");
    let (done, prompts) = work(
        &desk,
        &checker(&project, &desk, &tool, &registry),
        vec![
            writes("package.json", raised),
            writes("package-lock.json", lock(&[("a", "1.1.0")])),
        ],
    );
    assert!(prompts[1].contains("Pakete einspielen: npm ci"));
    assert!(prompts[1].contains("Fehler im Werkzeug"));
    assert_eq!(tests(&done).0, CheckOutcome::Passed);
    assert_eq!(done.files, ["package-lock.json", "package.json"]);
    assert_eq!(tool.calls(), ["npm ci", "npm ci", "npm ci", "npm run test"]);
}

#[test]
fn ohne_sperrdatei_nur_reife_versionen_und_keine_neue_datei() {
    let project = Project::new(&[("package.json", MANIFEST)]);
    let desk = project.desk();
    let (tool, registry) = (Tool::fine(), registry());
    checker(&project, &desk, &tool, &registry).supply();
    assert_eq!(
        tool.calls(),
        ["npm install --no-package-lock --before=2026-12-20T12:00:00Z"]
    );
}

#[test]
fn ohne_eigene_pakete_wird_nichts_installiert_aber_geprueft() {
    let project = Project::new(&[("package.json", r#"{"scripts":{"test":"node --test"}}"#)]);
    let desk = project.desk();
    let (tool, registry) = (Tool::fine(), registry());
    let (done, _) = work(
        &desk,
        &checker(&project, &desk, &tool, &registry),
        vec![writes("neu.js", "1".into())],
    );
    assert_eq!(tests(&done).0, CheckOutcome::Passed);
    assert_eq!(tool.calls(), ["npm run test"]);
}

#[test]
fn python_bekommt_eine_eigene_umgebung() {
    let (python, inside) = if cfg!(windows) {
        ("python", ".venv/Scripts/python.exe")
    } else {
        ("python3", ".venv/bin/python")
    };
    let project = Project::new(&[
        ("dienst/requirements.txt", "a==1.0\n"),
        ("dienst/requirements-dev.txt", "pytest\n"),
        ("uv/pyproject.toml", "[project]\nname = \"x\"\n"),
        ("uv/uv.lock", "version = 1\n"),
    ]);
    let desk = project.desk();
    let registry = Registry::default();
    let own = desk.path.join("dienst").join(inside);
    let made = own.clone();
    let tool = Tool::new(move |_, line| {
        if line.contains("-m venv") {
            fs::create_dir_all(made.parent().unwrap()).unwrap();
            fs::write(&made, "").unwrap();
        }
        Ok(true)
    });
    let checker = checker(&project, &desk, &tool, &registry);
    assert!(checker.supply().gaps.is_empty());
    assert_eq!(
        tool.calls(),
        [
            format!("{python} -m venv --system-site-packages dienst/.venv"),
            format!(
                "dienst/{inside} -m pip install --quiet -r dienst/requirements-dev.txt \
                 -r dienst/requirements.txt"
            ),
            "uv --directory uv sync --frozen".into(),
        ]
    );
    assert_eq!(
        tool.env("PIP_UPLOADED_PRIOR_TO").as_deref(),
        Some("2026-12-20T12:00:00Z")
    );
    // Danach nutzt die Prüfung diese Umgebung.
    let tests = checker.checks();
    assert_eq!(Path::new(&tests[0].program), own);

    // Auch die Probe mit eingebauten Fehlern richtet Python so ein (ADR-0083).
    let commands = project.copies.setup_commands(&project.repo).unwrap();
    assert_eq!(commands[0][..2], ["uv", "--directory"]);
    assert_eq!(commands[1][1..3], ["-m", "venv"]);
}

#[test]
fn eigene_einstellungen_gelten_auch_leer() {
    let project = Project::node();
    let registry = registry();
    project.settings("npm ci\nnpm run gen");
    let desk = project.desk();
    let tool = Tool::fine();
    let ready = checker(&project, &desk, &tool, &registry);
    assert!(ready.supply().gaps.is_empty());
    ready.supply();
    assert_eq!(tool.calls(), ["npm ci", "npm run gen"]);

    // Bewusst nichts eingestellt: Dann sagt die Prüfung, was fehlt.
    project.settings("");
    let desk = project.desk();
    let (done, _) = work(
        &desk,
        &checker(&project, &desk, &tool, &registry),
        vec![writes("neu.js", "1".into())],
    );
    let (outcome, why) = tests(&done);
    assert_eq!(outcome, CheckOutcome::Unavailable);
    assert!(why.contains("fehlen die Pakete"), "{why}");
    assert!(tool.calls().is_empty());
}

#[test]
fn nach_zeitplan_laeuft_die_einrichtung_nicht_doppelt() {
    let project = Project::node();
    project.settings("git --version");
    let desk = Desk::open(
        &project.copies,
        &project.repo,
        "Täglich",
        "claude",
        Cause::Schedule,
        None,
    )
    .unwrap();
    desk.set_up(&SetupRun {
        limit: std::time::Duration::from_secs(60),
        cancel: &AtomicBool::new(false),
    })
    .unwrap();
    let (tool, registry) = (Tool::fine(), registry());
    let checker = checker(&project, &desk, &tool, &registry);
    assert!(checker.supply().gaps.is_empty());
    assert!(tool.calls().is_empty());

    // Neue Pakete: Jetzt noch einmal, mit Skripten wie beim ersten Mal.
    fs::write(desk.path.join("package-lock.json"), lock(&[("a", "1.1.0")])).unwrap();
    checker.supply();
    assert_eq!(tool.calls(), ["git --version"]);
    assert_eq!(tool.env("npm_config_ignore_scripts"), None);
    assert!(project.dir.path().exists());
}

#[test]
fn rote_pruefung_nennt_ausgelassene_skripte() {
    let project = Project::node();
    let desk = project.desk();
    let registry = registry();
    let tool = Tool::new(|_, line| Ok(line != "npm run test"));
    let checker = checker(&project, &desk, &tool, &registry);
    checker.supply();
    let check = checker.checks().remove(0);
    assert!(!checker.run(&check).output.contains("install scripts"));

    let modules = desk.path.join("node_modules");
    for (name, text) in [
        ("a", r#"{"scripts":{"test":"x"}}"#),
        ("@b/nativ", r#"{"scripts":{"install":"node-gyp rebuild"}}"#),
    ] {
        fs::create_dir_all(modules.join(name)).unwrap();
        fs::write(modules.join(name).join("package.json"), text).unwrap();
    }
    let output = checker.run(&check).output;
    assert!(output.starts_with("Fehler im Werkzeug"));
    assert!(
        output.contains("skipped on purpose for @b/nativ."),
        "{output}"
    );
}
