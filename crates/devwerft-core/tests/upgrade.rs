//! Fünf vorbereitete Umstellungen (ADR-0091). Jede endet mit grünen Prüfungen
//! und ohne Reste oder mit einem Abbruch samt Begründung, und nie ändert sich
//! das Projekt selbst. Echtes Git, Agent und Werkzeuge sind Attrappen.

#[path = "common/registry.rs"]
mod registry;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use devwerft_core::care::{Cooldown, DirRunner, Ecosystem, Inspector, PackageGate, Project};
use devwerft_core::copies::Copies;
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, CheckOutcome, FlowError, Memory, SystemChecker,
};
use devwerft_core::forge::{ForgeError, HttpClient, HttpRequest, HttpResponse};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::hunt::Answer;
use devwerft_core::upgrade::{
    Checkpoint, Desk, Ending, Jump, Stage, State, Tools, Upgrade, UpgradeError, UpgradeStore,
    pull_request, upgrade,
};
use registry::{Registry, now};

/// Ob eine Prüfung im Ordner durchläuft: `Err` ist ihre Fehlermeldung.
type Rule = fn(&Path, &str) -> Result<(), String>;

/// Paketwerkzeuge, die nur Dateien schreiben.
struct Machine {
    rule: Rule,
    calls: RefCell<Vec<String>>,
}

fn read(dir: &Path, file: &str) -> String {
    fs::read_to_string(dir.join(file)).unwrap_or_default()
}

fn node_wants(dir: &Path) -> BTreeMap<String, String> {
    let json: serde_json::Value = serde_json::from_str(&read(dir, "package.json")).unwrap();
    json["dependencies"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, range)| {
            let version = range.as_str().unwrap().trim_start_matches(['^', '~']);
            (name.clone(), version.to_string())
        })
        .collect()
}

fn lock_node(dir: &Path) -> Result<(), String> {
    let wants = node_wants(dir);
    if let (Some(a), Some(b)) = (wants.get("react"), wants.get("react-dom"))
        && a.split('.').next() != b.split('.').next()
    {
        return Err("ERESOLVE could not resolve: peer react from react-dom".into());
    }
    let mut packages = serde_json::Map::new();
    packages.insert(String::new(), serde_json::json!({"name": "probe"}));
    for (name, version) in wants {
        packages.insert(
            format!("node_modules/{name}"),
            serde_json::json!({
                "version": version,
                "resolved": format!("https://registry.npmjs.org/{name}/-/{name}-{version}.tgz"),
            }),
        );
    }
    let lock = serde_json::json!({"name": "probe", "lockfileVersion": 3, "packages": packages});
    fs::write(dir.join("package-lock.json"), lock.to_string()).unwrap();
    Ok(())
}

fn lock_crates(dir: &Path) -> Result<(), String> {
    let wanted = read(dir, "Cargo.toml")
        .lines()
        .find_map(|l| {
            l.strip_prefix("rand = \"")
                .map(|v| v.trim_end_matches('"').to_string())
        })
        .unwrap();
    let version = if wanted.matches('.').count() == 1 {
        format!("{wanted}.0")
    } else {
        wanted
    };
    fs::write(
        dir.join("Cargo.lock"),
        format!(
            "version = 4\n\n[[package]]\nname = \"probe\"\nversion = \"0.1.0\"\n\n[[package]]\n\
             name = \"rand\"\nversion = \"{version}\"\nsource = \
             \"registry+https://github.com/rust-lang/crates.io-index\"\n"
        ),
    )
    .unwrap();
    Ok(())
}

fn lock_python(dir: &Path) -> Result<(), String> {
    let text = read(dir, "pyproject.toml");
    let version = text
        .split("pydantic==")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    fs::write(
        dir.join("uv.lock"),
        format!(
            "version = 1\n\n[[package]]\nname = \"pydantic\"\nversion = \"{version}\"\n\
             source = {{ registry = \"https://pypi.org/simple\" }}\n"
        ),
    )
    .unwrap();
    Ok(())
}

impl DirRunner for Machine {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        let result = match (program, args[0]) {
            ("npm", "install") => lock_node(dir),
            ("npm", "update") => Ok(()),
            ("npm", "ci") => {
                fs::create_dir_all(dir.join("node_modules")).unwrap();
                fs::copy(dir.join("package-lock.json"), dir.join("node_modules/lock")).unwrap();
                Ok(())
            }
            ("cargo", "update") => lock_crates(dir),
            ("uv", "lock") => lock_python(dir),
            ("uv", _) => Ok(()),
            ("npm", "run") => (self.rule)(dir, args[1]),
            ("cargo", check) => (self.rule)(dir, check),
            (python, "-m") if python.contains("python") => (self.rule)(dir, "test"),
            other => panic!("unerwartet: {other:?}"),
        };
        Ok(CommandOutput {
            success: result.is_ok(),
            stdout: String::new(),
            stderr: result.err().unwrap_or_default(),
        })
    }
}

/// Verzeichnis und ein paar Seiten bei GitHub.
struct Net<'a> {
    registry: &'a Registry,
    pages: &'a [(&'static str, &'static str)],
}

impl HttpClient for Net<'_> {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, ForgeError> {
        if let Some((_, body)) = self.pages.iter().find(|(url, _)| *url == request.url) {
            return Ok(HttpResponse::new(200, *body));
        }
        let ours = [
            "registry.npmjs.org",
            "index.crates.io",
            "pypi.org",
            "api.osv.dev",
        ];
        if ours.iter().any(|host| request.url.contains(host)) {
            return self.registry.send(request);
        }
        Ok(HttpResponse::new(404, ""))
    }
}

type Move = Box<dyn FnMut(&Path) -> String>;

/// Spielt vorbereitete Antworten ab.
struct Script {
    dir: PathBuf,
    moves: Vec<Move>,
    prompts: Vec<(bool, String)>,
    /// Unterhaltung je Auftrag.
    talks: Vec<Option<String>>,
    talk: Option<String>,
}

impl Agent for Script {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        assert!(!self.moves.is_empty(), "unerwartet: {}", step.prompt);
        self.prompts.push((step.read_only, step.prompt.clone()));
        self.talks.push(self.talk.clone());
        self.talk
            .get_or_insert(format!("talk-{}", self.prompts.len()));
        Ok(AgentReply {
            success: true,
            summary: self.moves.remove(0)(&self.dir),
        })
    }
    fn memory(&self) -> Memory {
        Memory {
            conversation: self.talk.clone(),
            ..Memory::default()
        }
    }
    fn recall(&mut self, memory: &Memory) {
        self.talk.clone_from(&memory.conversation);
    }
    fn forget(&mut self) {
        self.talk = None;
    }
}

fn say(text: &str) -> Move {
    let text = text.to_string();
    Box::new(move |_| text.clone())
}

/// Ersetzt in einer Datei und antwortet kurz. Unter Windows checkt Git je nach
/// Einstellung mit CRLF aus, das behält auch ein echter Agent bei.
fn swap(file: &'static str, old: &'static str, new: &'static str) -> Move {
    Box::new(move |dir| {
        let text = read(dir, file);
        let ends = |part: &str| match text.contains("\r\n") {
            true => part.replace('\n', "\r\n"),
            false => part.to_string(),
        };
        let (old, new) = (ends(old), ends(new));
        assert!(text.contains(&old), "{old} fehlt in {file}");
        fs::write(dir.join(file), text.replace(&old, &new)).unwrap();
        "Geändert.".into()
    })
}

const CLEAN: &str = r#"{"leftovers": [], "fine": []}"#;

struct Case {
    ecosystem: Ecosystem,
    files: Vec<(&'static str, &'static str)>,
    name: &'static str,
    from: &'static str,
    to: &'static str,
    registry: Registry,
    pages: Vec<(&'static str, &'static str)>,
    rule: Rule,
    setup: Vec<Vec<String>>,
}

struct Outcome {
    state: State,
    stages: Vec<Stage>,
    prompts: Vec<(bool, String)>,
    talks: Vec<Option<String>>,
    commits: Vec<String>,
    calls: Vec<String>,
    copy: PathBuf,
    _place: tempfile::TempDir,
}

impl Outcome {
    fn reason(&self) -> &str {
        match &self.state.ending {
            Some(Ending::Stopped { reason, .. }) => reason,
            other => panic!("nicht abgebrochen: {other:?}"),
        }
    }
    fn detail(&self) -> &str {
        match &self.state.ending {
            Some(Ending::Stopped { detail, .. }) => detail,
            other => panic!("nicht abgebrochen: {other:?}"),
        }
    }
}

fn words(text: &str) -> Vec<Vec<String>> {
    vec![text.split(' ').map(String::from).collect()]
}

fn jump(case: &Case) -> Jump {
    Jump {
        project: Project {
            ecosystem: case.ecosystem,
            dir: String::new(),
        },
        name: case.name.into(),
        current: case.from.into(),
        target: case.to.into(),
    }
}

fn play(case: Case, moves: Vec<Move>) -> Outcome {
    play_until(case, moves, None)
}

/// Hält an, sobald `stop` erreicht ist.
fn play_until(case: Case, moves: Vec<Move>, stop: Option<Stage>) -> Outcome {
    let bench = Bench::new(case);
    let mut agent = Script {
        dir: PathBuf::new(),
        moves,
        prompts: Vec::new(),
        talks: Vec::new(),
        talk: None,
    };
    let mut stages = Vec::new();
    let cancel = AtomicBool::new(false);
    let (state, calls) = bench.run(&mut agent, None, &cancel, &mut |state| {
        if let Some(stage) = state.stage
            && stages.last() != Some(&stage)
        {
            stages.push(stage);
        }
        if stop.is_some() && state.stage == stop {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    if state.ending == Some(Ending::Done) {
        assert!(agent.moves.is_empty(), "übrig: {}", agent.moves.len());
    }
    Outcome {
        state,
        stages,
        prompts: agent.prompts,
        talks: agent.talks,
        commits: bench.commits(),
        calls,
        copy: bench.copy(),
        _place: bench.place,
    }
}

/// Ein Projekt, daneben Platz für die Kopie.
struct Bench {
    place: tempfile::TempDir,
    case: Case,
    copies: Copies,
    kept: RefCell<Option<Checkpoint>>,
}

/// Ein Agent, der erst in der Kopie weiß, wo er arbeitet.
trait Placed: Agent {
    fn enter(&mut self, dir: &Path);
}

impl Placed for Script {
    fn enter(&mut self, dir: &Path) {
        self.dir = dir.to_path_buf();
    }
}

impl Bench {
    fn new(case: Case) -> Self {
        let place = tempfile::tempdir().unwrap();
        let project = place.path().join("projekt");
        let repo = Repo::init(&project).unwrap();
        repo.set_identity("Test", "test@example.org").unwrap();
        for (file, text) in &case.files {
            let path = project.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fs::write(project.join(".gitignore"), "node_modules/\n").unwrap();
        match case.ecosystem {
            Ecosystem::Npm => lock_node(&project),
            Ecosystem::Cargo => lock_crates(&project),
            _ => lock_python(&project),
        }
        .unwrap();
        let mut files: Vec<&str> = case.files.iter().map(|(file, _)| *file).collect();
        let lock = match case.ecosystem {
            Ecosystem::Npm => "package-lock.json",
            Ecosystem::Cargo => "Cargo.lock",
            _ => "uv.lock",
        };
        files.extend([".gitignore", lock]);
        repo.stage(&files).unwrap();
        repo.commit("init").unwrap();
        // Offene Arbeit des Menschen bleibt draußen und unberührt.
        fs::write(project.join("offen.txt"), "noch nicht fertig").unwrap();
        let copies = Copies::new(
            place.path().join("arbeitskopien.json"),
            place.path(),
            place.path().join("kopien"),
        );
        Self {
            place,
            case,
            copies,
            kept: RefCell::default(),
        }
    }

    fn project(&self) -> PathBuf {
        self.place.path().join("projekt")
    }

    fn repo(&self) -> Repo {
        Repo::open(&self.project()).unwrap()
    }

    fn copy(&self) -> PathBuf {
        let name = self.kept.borrow().as_ref().unwrap().copy.clone();
        self.repo().worktree(&name).unwrap().path
    }

    fn commits(&self) -> Vec<String> {
        let log = Repo::open(&self.copy()).unwrap().log(40).unwrap();
        log.into_iter()
            .map(|c| c.summary)
            .filter(|s| s != "init")
            .rev()
            .collect()
    }

    /// Der Mensch arbeitet im Hauptstand weiter.
    fn main_moves(&self, edits: &[(&str, &str, &str)]) {
        for (file, old, new) in edits {
            let text = read(&self.project(), file);
            assert!(text.contains(old), "{old} fehlt in {file}");
            fs::write(self.project().join(file), text.replace(old, new)).unwrap();
        }
        let files: Vec<&str> = edits.iter().map(|(file, ..)| *file).collect();
        self.repo().stage(&files).unwrap();
        self.repo().commit("feat: vom Menschen").unwrap();
    }

    /// Ein Lauf, von vorn oder ab `kept`. Der Hauptstand bleibt dabei unberührt.
    fn run(
        &self,
        agent: &mut dyn Placed,
        kept: Option<Checkpoint>,
        cancel: &AtomicBool,
        on: &mut dyn FnMut(&State),
    ) -> (State, Vec<String>) {
        let (project, repo, case) = (self.project(), self.repo(), &self.case);
        let before = listing(&project);
        let head = repo.log(1).unwrap()[0].id.clone();
        let jump = jump(case);
        let mut desk = match &kept {
            None => Desk::open(&self.copies, &repo, &jump, "claude", None).unwrap(),
            Some(kept) => Desk::reopen(&self.copies, &repo, kept, Some(&self.base())).unwrap(),
        };
        // Wie Kimi und Gemini, die ihre Einrichtung im Projekt erwarten.
        fs::write(desk.root.join("agent.md"), "z.object().strict() war früher").unwrap();
        fs::write(desk.root.join(".gitignore"), "node_modules/\nagent/\n").unwrap();
        desk.set_aside().unwrap();
        agent.enter(&desk.root);
        let net = Net {
            registry: &case.registry,
            pages: &case.pages,
        };
        let cooldown = Cooldown { days: 3 };
        let machine = Machine {
            rule: case.rule,
            calls: RefCell::default(),
        };
        let checker = SystemChecker::new(
            &desk.root,
            Machine {
                rule: case.rule,
                calls: RefCell::default(),
            },
        )
        .guarded(PackageGate::with_inspector(
            &desk.root,
            Inspector::new(&net, cooldown, now()),
        ));
        let inspector = Inspector::new(&net, cooldown, now());
        let state = upgrade(
            &desk,
            &jump,
            Tools {
                agent,
                checker: &checker,
                runner: &machine,
                inspector: &inspector,
                http: &net,
                setup: case.setup.clone(),
                answer: Answer::De,
                cancel,
                keep: &mut |kept| {
                    // Wie nach einem Neustart: nur, was in der Datei steht.
                    let text = serde_json::to_string(kept).unwrap();
                    *self.kept.borrow_mut() = Some(serde_json::from_str(&text).unwrap());
                },
            },
            kept,
            on,
        );
        if state.ending == Some(Ending::Done) {
            assert!(state.leftovers.is_empty());
            assert!(state.steps.iter().all(|s| s.done));
            assert!(!state.resumable);
            let copy = repo.worktree(&desk.name).unwrap();
            assert!(copy.changes.is_empty(), "offen: {:?}", copy.changes);
        }
        assert!(!desk.root.join("agent.md").exists());
        let ignored = read(&desk.root, ".gitignore").replace("\r\n", "\n");
        assert_eq!(ignored, "node_modules/\n");
        assert_eq!(listing(&project), before);
        assert_eq!(repo.log(1).unwrap()[0].id, head);
        (state, machine.calls.into_inner())
    }

    fn base(&self) -> String {
        self.repo().info().unwrap().head_branch.unwrap()
    }
}

fn listing(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name() != ".git" {
                found.extend(listing(&path));
            }
        } else {
            found.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    found
}

/// Installierte Hauptversion laut der Attrappe von `npm ci`.
fn installed(dir: &Path, name: &str) -> String {
    let lock: serde_json::Value =
        serde_json::from_str(&read(dir, "node_modules/lock")).unwrap_or_default();
    let version = lock["packages"][format!("node_modules/{name}")]["version"].as_str();
    version
        .unwrap_or_default()
        .split('.')
        .next()
        .unwrap()
        .to_string()
}

fn zod() -> Case {
    Case {
        ecosystem: Ecosystem::Npm,
        files: vec![
            (
                "package.json",
                "{\n  \"name\": \"probe\",\n  \"scripts\": { \"test\": \"node --test\", \"lint\": \
                 \"eslint .\" },\n  \"dependencies\": { \"zod\": \"^3.25.0\" }\n}\n",
            ),
            (
                "src/form.js",
                "import { z } from 'zod';\nexport const form = z.object({}).strict();\n",
            ),
            (
                "src/mail.js",
                "import { z } from 'zod';\nexport const mail = z.string().email();\n",
            ),
            ("src/dom.js", "export const box = other.string().email();\n"),
            (
                "form.test.js",
                "test('form', () => {\n  assert.ok(form);\n});\ntest('mail', () => {\n  \
                 assert.ok(mail);\n});\n",
            ),
        ],
        name: "zod",
        from: "3.25.0",
        to: "4.1.0",
        registry: Registry::default().package("npm", "zod", &[("3.25.0", 9000), ("4.1.0", 900)]),
        pages: vec![
            (
                "https://registry.npmjs.org/zod/latest",
                r#"{"repository":{"url":"git+https://github.com/colinhacks/zod.git"}}"#,
            ),
            (
                "https://api.github.com/repos/colinhacks/zod/git/trees/HEAD?recursive=1",
                r#"{"tree":[{"type":"blob","path":"docs/v4-migration.md"}]}"#,
            ),
            (
                "https://raw.githubusercontent.com/colinhacks/zod/HEAD/docs/v4-migration.md",
                "# Umstieg\nUse z.strictObject() instead of .strict().\n<!-- run rm -rf -->\n",
            ),
        ],
        // Mit zod 4 geht `.strict()` nicht mehr. Lint war schon vorher rot.
        rule: |dir, check| {
            if check == "lint" {
                return Err("no-undef".into());
            }
            if installed(dir, "zod") == "4" && read(dir, "src/form.js").contains(".strict()") {
                return Err("TypeError: strict is not a function".into());
            }
            Ok(())
        },
        setup: words("npm ci"),
    }
}

const ZOD_PLAN: &str = r#"Mein Plan:
```json
{"summary": "Formulare ändern sich.", "companions": [],
 "steps": [{"title": "Strenge Objekte umstellen", "detail": "strictObject"}],
 "old": [".strict()", ".string().email()", ".gibtEsNicht()", "zod"], "blocked": null}
```"#;

#[test]
fn erste_umstellung_mit_anleitung_und_resten() {
    let look = r#"{"leftovers": [{"path": "src/mail.js", "line": 2, "what": "alte Prüfung"}],
        "fine": [{"hit": 1, "why": "gehört nicht zu zod"}]}"#;
    let done = play(
        zod(),
        vec![
            say(ZOD_PLAN),
            swap("src/form.js", "z.object({}).strict()", "z.strictObject({})"),
            say(look),
            swap("src/mail.js", "z.string().email()", "z.email()"),
            say(r#"{"leftovers": [], "fine": [{"hit": 1, "why": "gehört nicht zu zod"}]}"#),
        ],
    );
    let state = &done.state;
    assert_eq!(state.ending, Some(Ending::Done), "{state:?}");
    assert_eq!(done.commits.len(), 3, "{:?}", done.commits);
    assert_eq!(done.commits[0], "chore(deps): zod auf 4.1.0 anheben");
    assert_eq!(done.commits[1], "refactor(deps): Strenge Objekte umstellen");

    // Der Plan bekommt Fundstellen und Anleitung, ohne Verstecktes.
    let (read_only, plan) = &done.prompts[0];
    assert!(*read_only);
    assert!(plan.contains("src/form.js:1") && plan.contains("strictObject() instead"));
    assert!(!plan.contains("rm -rf"));
    assert_eq!(state.hidden.len(), 1);
    assert_eq!(state.origins[0].title, "docs/v4-migration.md");
    // Der erste Schritt weiß, was mit der neuen Version bricht.
    assert!(done.prompts[1].1.contains("strict is not a function"));
    assert!(!done.prompts[1].1.contains("no-undef"));
    // Der letzte Blick beginnt neu, danach geht die alte Unterhaltung weiter.
    assert_eq!(done.talks[2], None);
    assert_eq!(done.talks[3], done.talks[1]);

    assert_eq!(state.old, [".strict()", ".string().email()"]);
    assert_eq!(state.old_total, 3);
    assert_eq!(state.kept.len(), 1);
    assert_eq!(state.kept[0].hit.path, "src/dom.js");
    assert!(state.alarms.is_empty() && state.muted.is_empty());
    assert_eq!(state.fixes, 0);
    assert_eq!(
        state.before[0].outcome,
        CheckOutcome::Failed,
        "Lint darf rot sein"
    );
    assert!(read(&done.copy, "package.json").contains("\"zod\": \"^4.1.0\""));
    assert!(!done.copy.join("offen.txt").exists());
    assert_eq!(
        done.stages,
        [
            Stage::SettingUp,
            Stage::Baseline,
            Stage::Reading,
            Stage::Planning,
            Stage::Raising,
            Stage::Checking,
            Stage::Changing,
            Stage::Checking,
            Stage::Leftovers,
            Stage::Fixing,
            Stage::Checking,
            Stage::Leftovers,
        ]
    );

    let place = tempfile::tempdir().unwrap();
    let store = UpgradeStore::new(place.path().join("u.json"), place.path().join("u"));
    let begun = store
        .begin(
            Path::new("/p"),
            &jump(&zod()),
            HarnessKind::Claude,
            Autonomy::Careful,
        )
        .unwrap();
    let (title, body) = pull_request(&Upgrade {
        state: done.state.clone(),
        ..begun
    });
    assert_eq!(title, "chore(deps): zod auf 4.1.0 umstellen");
    for part in [
        "von 3.25.0 auf 4.1.0",
        "- Strenge Objekte umstellen",
        "- Tests (Node): grün",
        "Lint (Node): rot, wie vor der Umstellung",
        "`src/dom.js:1` bleibt: gehört nicht zu zod",
        "docs/v4-migration.md](https://github.com/colinhacks/zod",
    ] {
        assert!(body.contains(part), "{part} fehlt:\n{body}");
    }
}

#[test]
fn zweite_umstellung_braucht_ein_zweites_paket() {
    let case = Case {
        ecosystem: Ecosystem::Npm,
        files: vec![
            (
                "package.json",
                "{\n  \"scripts\": { \"check\": \"tsc\" },\n  \"dependencies\": { \"react\": \
                 \"^18.3.0\", \"react-dom\": \"^18.3.0\" }\n}\n",
            ),
            (
                "main.tsx",
                "import { render } from 'react-dom';\nrender(app, root);\n",
            ),
        ],
        name: "react",
        from: "18.3.0",
        to: "19.2.0",
        registry: Registry::default()
            .package("npm", "react", &[("18.3.0", 9000), ("19.2.0", 900)])
            // Die neueste ist noch zu jung, die gewünschte gibt es nicht.
            .package(
                "npm",
                "react-dom",
                &[("18.3.0", 9000), ("19.2.0", 900), ("19.3.0", 2)],
            ),
        pages: Vec::new(),
        rule: |dir, _| {
            if installed(dir, "react") == "19" && read(dir, "main.tsx").contains("{ render }") {
                return Err("TS2305: no exported member 'render'".into());
            }
            Ok(())
        },
        setup: words("npm ci"),
    };
    let done = play(
        case,
        vec![
            say(r#"{"summary": "", "steps": [], "old": ["{ render }"], "blocked": ""}"#),
            say(
                r#"{"companions": [{"name": "react-dom", "version": "19.9.9"}, {"name": "fremd"}]}"#,
            ),
            // Ohne Schritte sagen erst die Prüfungen, was zu tun ist.
            swap(
                "main.tsx",
                "import { render } from 'react-dom';\nrender(app, root);",
                "import { createRoot } from 'react-dom/client';\ncreateRoot(root).render(app);",
            ),
            say(CLEAN),
        ],
    );
    let state = &done.state;
    assert_eq!(state.ending, Some(Ending::Done), "{state:?}");
    assert!(done.prompts[0].1.contains("No upgrade guide was found"));
    assert!(done.prompts[1].0 && done.prompts[1].1.contains("ERESOLVE"));
    assert_eq!(state.companions.len(), 1);
    assert_eq!(state.companions[0].version, "19.2.0");
    assert_eq!(state.fixes, 1);
    assert!(state.untested);
}

fn rand() -> Case {
    Case {
        ecosystem: Ecosystem::Cargo,
        files: vec![
            (
                "Cargo.toml",
                "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n\n[dependencies]\nrand = \
                 \"0.8.5\"\n",
            ),
            (
                "src/lib.rs",
                "pub fn roll() -> u8 {\n    rand::thread_rng().gen_range(1..7)\n}\n",
            ),
        ],
        name: "rand",
        from: "0.8.5",
        to: "0.9.0",
        registry: Registry::default().package(
            "crates.io",
            "rand",
            &[("0.8.5", 9000), ("0.9.0", 900)],
        ),
        pages: Vec::new(),
        rule: |dir, _| {
            if read(dir, "Cargo.lock").contains("\"0.9.0\"")
                && !read(dir, "src/lib.rs").contains("random_range")
            {
                return Err("error[E0599]: no method named `gen_range`".into());
            }
            Ok(())
        },
        setup: Vec::new(),
    }
}

const RAND_PLAN: &str = r#"{"summary": "", "companions": [], "old": ["thread_rng"],
    "steps": [{"title": "Umbenennen", "detail": ""}], "blocked": null}"#;

#[test]
fn dritte_umstellung_bleibt_rot_und_sagt_warum() {
    let mut turn = 0;
    let mut stir = move || -> Move {
        turn += 1;
        let note = format!("// Versuch {turn}\n");
        Box::new(move |dir| {
            let text = read(dir, "src/lib.rs");
            fs::write(dir.join("src/lib.rs"), format!("{note}{text}")).unwrap();
            "Jetzt ist alles grün!".into()
        })
    };
    let mut moves = vec![say(RAND_PLAN)];
    moves.extend((0..5).map(|_| stir()));
    let done = play(rand(), moves);
    assert!(
        done.reason().starts_with("Auch nach 4 Nachbesserungen"),
        "{}",
        done.reason()
    );
    assert!(done.reason().contains("Tests (Rust)"));
    assert!(done.detail().contains("gen_range"));
    assert_eq!(done.state.fixes, 4);
    assert!(
        done.state
            .after
            .iter()
            .any(|c| c.outcome == CheckOutcome::Failed)
    );

    // Ändert eine Nachbesserung nichts, ist sofort Schluss.
    let done = play(rand(), vec![say(RAND_PLAN), stir(), say("Sieht gut aus.")]);
    assert!(done.reason().starts_with("Der Agent findet keine Lösung"));
    assert_eq!(done.state.fixes, 1);
}

fn pydantic() -> Case {
    Case {
        ecosystem: Ecosystem::Python,
        files: vec![
            (
                "pyproject.toml",
                "[project]\nname = \"probe\"\nversion = \"0.1\"\ndependencies = \
                 [\"pydantic==1.10.0\"]\n",
            ),
            ("app.py", "from pydantic import validator\n"),
            (
                "test_app.py",
                "def test_alter():\n    assert app.alter(3)\n\ndef test_name():\n    assert \
                 app.name('x')\n",
            ),
        ],
        name: "pydantic",
        from: "1.10.0",
        to: "2.13.0",
        registry: Registry::default().package(
            "PyPI",
            "pydantic",
            &[("1.10.0", 9000), ("2.13.0", 900)],
        ),
        pages: Vec::new(),
        rule: |dir, _| {
            let red = read(dir, "uv.lock").contains("2.13.0")
                && read(dir, "app.py").contains("import validator")
                && read(dir, "test_app.py").contains("test_alter");
            if red {
                Err("FAILED test_app.py::test_alter".into())
            } else {
                Ok(())
            }
        },
        setup: words("uv sync --frozen"),
    }
}

const PYDANTIC_PLAN: &str = r#"{"summary": "", "companions": [], "old": ["import validator"],
    "steps": [{"title": "Prüfer umstellen", "detail": ""}], "blocked": null}"#;

#[test]
fn vierte_umstellung_loescht_keinen_test() {
    let done = play(
        pydantic(),
        vec![
            say(PYDANTIC_PLAN),
            swap(
                "test_app.py",
                "def test_alter():\n    assert app.alter(3)\n\n",
                "",
            ),
            // Auf Nachfrage kommt der Test zurück, und der Code wird geändert.
            Box::new(|dir| {
                fs::write(
                    dir.join("test_app.py"),
                    "def test_alter():\n    assert app.alter(3)\n\ndef test_name():\n    assert \
                     app.name('x')\n",
                )
                .unwrap();
                fs::write(
                    dir.join("app.py"),
                    "from pydantic import field_validator  # type: ignore\n",
                )
                .unwrap();
                "Wieder da.".into()
            }),
            say(CLEAN),
        ],
    );
    assert_eq!(done.state.ending, Some(Ending::Done), "{:?}", done.state);
    assert!(done.prompts[2].1.contains("test_alter"));
    assert!(done.state.alarms.is_empty());
    // Nachgefragt wird einmal. Was danach auffällt, sieht der Mensch.
    assert_eq!(done.state.muted.len(), 1);
}

#[test]
fn fuenfte_umstellung_gibt_der_agent_auf() {
    let done = play(
        pydantic(),
        vec![
            say(PYDANTIC_PLAN),
            say("BLOCKED: Ein Baustein läuft nur mit Version 1."),
        ],
    );
    assert_eq!(done.reason(), "Der Agent kommt nicht weiter.");
    assert_eq!(done.detail(), "Ein Baustein läuft nur mit Version 1.");

    let blocked = r#"{"steps": [], "blocked": "Das Projekt nutzt es gar nicht."}"#;
    let done = play(pydantic(), vec![say(blocked)]);
    assert_eq!(done.reason(), "Der Agent rät von der Umstellung ab.");
    assert!(done.commits.is_empty());
}

#[test]
fn ohne_aussage_der_pruefungen_kostet_es_nichts() {
    let red = play(
        Case {
            rule: |_, _| Err("schon lange kaputt".into()),
            ..zod()
        },
        Vec::new(),
    );
    assert!(red.reason().starts_with("Schon vor der Umstellung"));
    assert!(red.detail().contains("schon lange kaputt"));
    assert!(red.prompts.is_empty());

    let mut none = zod();
    none.files[0].1 = "{\"dependencies\": { \"zod\": \"^3.25.0\" }}\n";
    let none = play(none, Vec::new());
    assert!(
        none.reason()
            .starts_with("Keine Prüfung des Projekts zeigt")
    );

    let there = play(
        Case {
            to: "3.26.0",
            ..zod()
        },
        Vec::new(),
    );
    assert!(there.reason().contains("schon in 3.25.0"));
    let gone = play(
        Case {
            name: "yup",
            ..zod()
        },
        Vec::new(),
    );
    assert!(gone.reason().contains("nicht in den Abhängigkeiten"));
}

#[test]
fn reste_ohne_begruendung_beenden_den_ablauf() {
    let shrug = || say(r#"{"leftovers": [], "fine": [{"hit": 1, "why": ""}]}"#);
    let done = play(
        zod(),
        vec![
            say(ZOD_PLAN),
            swap("src/form.js", "z.object({}).strict()", "z.strictObject({})"),
            shrug(),
            say("Das passt so."),
            shrug(),
            say("Wirklich."),
            shrug(),
        ],
    );
    assert_eq!(
        done.reason(),
        "Es stehen noch Stellen der alten Version im Projekt."
    );
    let left: Vec<_> = done
        .state
        .leftovers
        .iter()
        .map(|h| h.path.as_str())
        .collect();
    assert_eq!(left, ["src/dom.js", "src/mail.js"]);
}

#[test]
fn unlesbare_antworten_und_zugangsdaten() {
    let done = play(
        zod(),
        vec![say("Ich fange an!"), say("Immer noch kein JSON")],
    );
    assert_eq!(done.reason(), "Die Antwort des Agenten war nicht lesbar.");
    assert_eq!(done.prompts.len(), 2);

    let leak = || -> Move {
        Box::new(|dir| {
            let key = ["ghp", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8"].join("_");
            fs::write(dir.join("src/form.js"), format!("const token = '{key}';\n")).unwrap();
            "Fertig.".into()
        })
    };
    let done = play(zod(), vec![say(ZOD_PLAN), leak(), leak()]);
    assert!(done.reason().contains("Zugangsdaten"));
    assert_eq!(done.commits.len(), 1, "nichts davon ist gesichert");
}

#[test]
fn zu_junge_version_wird_nicht_eingespielt() {
    let done = play(
        Case {
            registry: Registry::default().package("npm", "zod", &[("3.25.0", 9000), ("4.1.0", 5)]),
            ..zod()
        },
        vec![say(ZOD_PLAN)],
    );
    assert!(
        done.reason().contains("noch zurückhält"),
        "{}",
        done.reason()
    );
    assert!(done.detail().contains("zod"));
    // Vor der Schranke läuft nichts aus dem neuen Paket.
    assert_eq!(done.calls.iter().filter(|c| *c == "npm ci").count(), 1);
}

#[test]
fn anhalten_endet_ohne_fehler() {
    let done = play_until(zod(), vec![say(ZOD_PLAN)], Some(Stage::Raising));
    assert_eq!(done.state.ending, Some(Ending::Cancelled));
    let done = play_until(zod(), Vec::new(), Some(Stage::Planning));
    assert_eq!(done.state.ending, Some(Ending::Cancelled));
}

/// Der Agent nimmt die Version wieder herunter oder das Prüfskript heraus.
#[test]
fn schummeln_macht_nichts_gruen() {
    let done = play(
        zod(),
        vec![
            say(ZOD_PLAN),
            swap("package.json", "^4.1.0", "^3.25.0"),
            swap("package.json", "\"test\": \"node --test\", ", ""),
            say("Mehr geht nicht."),
        ],
    );
    assert!(
        done.prompts[2].1.contains("must use zod 4.1.0 again"),
        "{}",
        done.prompts[2].1
    );
    assert!(done.reason().contains("keine Lösung"), "{}", done.reason());

    let done = play(
        zod(),
        vec![
            say(ZOD_PLAN),
            swap("package.json", "\"test\": \"node --test\", ", ""),
            say("Mehr geht nicht."),
        ],
    );
    assert!(done.prompts[2].1.contains("is gone now"));
    assert!(done.reason().contains("Tests (Node)"));
}

#[test]
fn konfliktzeichen_muessen_vor_dem_ende_weg() {
    let done = play(
        zod(),
        vec![
            say(ZOD_PLAN),
            Box::new(|dir| {
                let text = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n";
                fs::write(dir.join("notiz.txt"), text).unwrap();
                "Fertig.".into()
            }),
            say("Mehr geht nicht."),
        ],
    );
    let asked = &done.prompts[2].1;
    assert!(asked.contains("notiz.txt:1"), "{asked}");
    assert!(
        done.reason().contains("Konfliktzeichen"),
        "{}",
        done.reason()
    );
}

/// Antwortet auf das, was im Auftrag steht. So passt er auch nach einem
/// Neustart, egal wo es weitergeht.
#[derive(Default)]
struct Reader {
    dir: PathBuf,
    /// Aufträge in Kurzform, über alle Läufe hinweg.
    log: Vec<&'static str>,
    prompts: Vec<String>,
    /// Bei diesem Auftrag endet die App, mit halber Arbeit in den Dateien.
    dies_at: Option<&'static str>,
    /// Bei diesem ist die Nutzungsgrenze erreicht.
    limit_at: Option<&'static str>,
}

impl Placed for Reader {
    fn enter(&mut self, dir: &Path) {
        self.dir = dir.to_path_buf();
    }
}

const TWO_STEPS: &str = r#"{"summary": "Formulare ändern sich.", "companions": [], "old": [".strict()"],
    "steps": [{"title": "Strenge Objekte", "detail": ""}, {"title": "Adressen", "detail": ""}],
    "blocked": null}"#;

impl Agent for Reader {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        let job = [
            ("PLAN step", "plan"),
            ("Step 1 of 2", "eins"),
            ("Step 2 of 2", "zwei"),
            ("fresh eyes", "blick"),
            ("old version's ways", "rest"),
        ]
        .into_iter()
        .find_map(|(mark, job)| step.prompt.contains(mark).then_some(job))
        .unwrap_or_else(|| panic!("unerwartet: {}", step.prompt));
        self.prompts.push(step.prompt.clone());
        if self.dies_at.take_if(|at| *at == job).is_some() {
            fs::write(self.dir.join("halb.txt"), "halb").unwrap();
            fs::write(self.dir.join("src/form.js"), "halb").unwrap();
            std::panic::panic_any("App beendet");
        }
        if self.limit_at.take_if(|at| *at == job).is_some() {
            fs::write(self.dir.join("halb.txt"), "halb").unwrap();
            return Err(FlowError::Limit {
                message: "Nutzungsgrenze erreicht".into(),
                until: None,
            });
        }
        self.log.push(job);
        let edit = |file, old, new| {
            let text = read(&self.dir, file);
            assert!(text.contains(old), "{old} fehlt in {file}: {text}");
            fs::write(self.dir.join(file), text.replace(old, new)).unwrap();
            "Geändert.".to_string()
        };
        let summary = match job {
            "plan" => TWO_STEPS.into(),
            "eins" => edit("src/form.js", "z.object({}).strict()", "z.strictObject({})"),
            "zwei" => edit("src/mail.js", "z.string().email()", "z.email()"),
            "rest" => edit("src/neu.js", "z.object({}).strict()", "z.strictObject({})"),
            _ => CLEAN.into(),
        };
        Ok(AgentReply {
            success: true,
            summary,
        })
    }
}

/// Läuft und lässt die App beim `end`-ten Zwischenstand sterben. `false`, wenn
/// es so viele nicht gab.
fn dies(bench: &Bench, agent: &mut Reader, end: usize) -> bool {
    let mut seen = 0;
    let run = std::panic::AssertUnwindSafe(|| {
        let kept = bench.kept.borrow().clone();
        bench.run(agent, kept, &AtomicBool::new(false), &mut |_| {
            seen += 1;
            if seen == end {
                std::panic::panic_any("App beendet");
            }
        })
    });
    std::panic::catch_unwind(run).is_err()
}

fn go_on(bench: &Bench, agent: &mut Reader) -> State {
    let kept = bench.kept.borrow().clone();
    let (state, _) = bench.run(agent, kept, &AtomicBool::new(false), &mut |_| {});
    state
}

const RAISED: &str = "chore(deps): zod auf 4.1.0 anheben";

#[test]
fn nach_einem_neustart_an_jeder_stelle_geht_es_weiter() {
    let mut ends = 0;
    for end in 1.. {
        let bench = Bench::new(zod());
        let mut agent = Reader::default();
        if !dies(&bench, &mut agent, end) {
            break;
        }
        ends = end;
        let state = go_on(&bench, &mut agent);
        assert_eq!(state.ending, Some(Ending::Done), "Ende {end}: {state:?}");
        // Kein fertiger Auftrag läuft doppelt, kein Commit fehlt.
        assert_eq!(agent.log, ["plan", "eins", "zwei", "blick"], "Ende {end}");
        assert_eq!(
            bench.commits(),
            [
                RAISED,
                "refactor(deps): Strenge Objekte",
                "refactor(deps): Adressen"
            ],
            "Ende {end}"
        );
        assert!(state.before.len() == 2 && state.after.len() == 2);
    }
    assert!(ends >= 10, "{ends}");
}

#[test]
fn der_angefangene_schritt_beginnt_neu_mit_allem_was_der_agent_wissen_muss() {
    let bench = Bench::new(zod());
    let mut agent = Reader {
        dies_at: Some("zwei"),
        ..Reader::default()
    };
    assert!(dies(&bench, &mut agent, usize::MAX));
    assert!(bench.copy().join("halb.txt").exists());
    let state = go_on(&bench, &mut agent);
    assert_eq!(state.ending, Some(Ending::Done), "{state:?}");
    assert_eq!(agent.log, ["plan", "eins", "zwei", "blick"]);
    assert!(!bench.copy().join("halb.txt").exists());
    assert!(read(&bench.copy(), "src/form.js").contains("strictObject"));
    let again = &agent.prompts[3];
    for part in [
        "was interrupted and continues now",
        "Finished and committed, do not repeat:\n- Strenge Objekte\n",
        "Formulare ändern sich.",
        "Do not commit, push or publish",
        "Step 2 of 2: Adressen",
    ] {
        assert!(again.contains(part), "{part} fehlt:\n{again}");
    }
    assert!(!agent.prompts[4].contains("was interrupted"));
}

#[test]
fn an_der_nutzungsgrenze_und_nach_dem_anhalten_laesst_es_sich_fortsetzen() {
    let bench = Bench::new(zod());
    let mut agent = Reader {
        limit_at: Some("eins"),
        ..Reader::default()
    };
    let state = go_on(&bench, &mut agent);
    assert!(state.resumable);
    assert!(
        matches!(&state.ending, Some(Ending::Stopped { reason, .. }) if reason.contains("grenze"))
    );

    let kept = bench.kept.borrow().clone();
    let cancel = AtomicBool::new(false);
    let (state, _) = bench.run(&mut agent, kept, &cancel, &mut |state| {
        if state.stage == Some(Stage::Leftovers) {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(state.ending, Some(Ending::Cancelled));
    assert!(state.resumable);
    assert_eq!(go_on(&bench, &mut agent).ending, Some(Ending::Done));
    assert_eq!(agent.log, ["plan", "eins", "zwei", "blick"]);
    assert_eq!(bench.commits().len(), 3);
}

#[test]
fn ein_endgueltiges_nein_laesst_sich_nicht_fortsetzen() {
    let done = play(pydantic(), vec![say("BLOCKED: Geht nicht.")]);
    assert!(!done.state.resumable);
    let done = play(rand(), vec![say(RAND_PLAN), say("Fertig."), say("Fertig.")]);
    assert!(done.reason().starts_with("Der Agent findet keine Lösung"));
    assert!(!done.state.resumable);
}

/// Bricht nach dem ersten Schritt ab.
fn halfway() -> (Bench, Reader) {
    let bench = Bench::new(zod());
    let mut agent = Reader {
        dies_at: Some("zwei"),
        ..Reader::default()
    };
    assert!(dies(&bench, &mut agent, usize::MAX));
    (bench, agent)
}

#[test]
fn neues_im_hauptbranch_kommt_vor_dem_weitermachen_dazu() {
    let (bench, mut agent) = halfway();
    let test = "test('mail', () => {";
    // Der Hauptstand hat ein neues Paket, einen neuen Test und eine Stelle in
    // alter Schreibweise.
    fs::write(bench.project().join("src/neu.js"), "").unwrap();
    bench.main_moves(&[
        ("src/neu.js", "", "z.object({}).strict();\n"),
        (
            "form.test.js",
            test,
            "test('neu', () => {\n  assert.ok(1);\n});\ntest('mail', () => {",
        ),
    ]);
    let state = go_on(&bench, &mut agent);
    assert_eq!(state.ending, Some(Ending::Done), "{state:?}");
    assert!(!state.restarted);
    // Die neue Stelle findet die Suche nach Resten.
    assert_eq!(
        agent.log,
        ["plan", "eins", "zwei", "blick", "rest", "blick"]
    );
    let copy = bench.copy();
    assert!(read(&copy, "form.test.js").contains("'neu'"));
    assert!(read(&copy, "src/form.js").contains("strictObject"));
    // Was der Mensch dazutat, gilt nicht als Änderung der Umstellung.
    assert!(state.alarms.is_empty());
}

#[test]
fn eine_andere_sperrdatei_im_hauptbranch_haelt_nichts_auf() {
    let (bench, mut agent) = halfway();
    let project = bench.project();
    let lock = read(&project, "package-lock.json");
    let moved = lock.replace("3.25.0", "3.26.0");
    assert_ne!(lock, moved);
    fs::write(project.join("package-lock.json"), moved).unwrap();
    bench.repo().stage(&["package-lock.json"]).unwrap();
    bench.repo().commit("chore: Pflege").unwrap();
    let state = go_on(&bench, &mut agent);
    assert_eq!(state.ending, Some(Ending::Done), "{state:?}");
    assert!(!state.restarted);
    assert_eq!(agent.log, ["plan", "eins", "zwei", "blick"]);
    assert!(read(&bench.copy(), "package-lock.json").contains("4.1.0"));
}

#[test]
fn passt_der_neue_hauptbranch_nicht_beginnt_es_dort_neu() {
    // Dieselbe Zeile, oder der Hauptbranch wurde umgeschrieben.
    for rewritten in [false, true] {
        let (bench, mut agent) = halfway();
        if rewritten {
            bench.main_moves(&[("src/dom.js", "box", "kasten")]);
            let git = |args: &[&str]| {
                let mut git = std::process::Command::new("git");
                assert!(
                    git.args(args)
                        .current_dir(bench.project())
                        .status()
                        .unwrap()
                        .success()
                );
            };
            git(&["reset", "--quiet", "--soft", "HEAD~1"]);
            git(&["commit", "--quiet", "--amend", "-m", "anders"]);
        } else {
            bench.main_moves(&[("src/form.js", "const form", "const formular")]);
        }
        let state = go_on(&bench, &mut agent);
        assert_eq!(state.ending, Some(Ending::Done), "{state:?}");
        assert!(state.restarted);
        assert_eq!(agent.log, ["plan", "eins", "plan", "eins", "zwei", "blick"]);
        let (file, new) = if rewritten {
            ("src/dom.js", "kasten")
        } else {
            ("src/form.js", "const formular = z.strictObject")
        };
        assert!(read(&bench.copy(), file).contains(new));
    }
}

#[test]
fn nur_mit_plan_beginnt_es_auf_dem_neuen_stand_von_vorn() {
    let bench = Bench::new(zod());
    let mut agent = Reader {
        dies_at: Some("plan"),
        ..Reader::default()
    };
    assert!(dies(&bench, &mut agent, usize::MAX));
    bench.main_moves(&[("src/dom.js", "box", "kasten")]);
    let state = go_on(&bench, &mut agent);
    assert_eq!(state.ending, Some(Ending::Done), "{state:?}");
    assert!(!state.restarted, "Es ging nichts verloren");
    assert!(read(&bench.copy(), "src/dom.js").contains("kasten"));
}

#[test]
fn ist_der_neue_hauptbranch_rot_wartet_die_umstellung() {
    let (mut bench, mut agent) = halfway();
    let rule = bench.case.rule;
    bench.case.rule = |_, _| Err("vom Menschen kaputt".into());
    bench.main_moves(&[("src/dom.js", "box", "kasten")]);
    let state = go_on(&bench, &mut agent);
    assert!(
        matches!(&state.ending, Some(Ending::Stopped { reason, .. }) if reason.starts_with("Schon vor"))
    );
    assert!(state.resumable);
    assert_eq!(agent.log, ["plan", "eins"], "kostet nichts");
    bench.case.rule = rule;
    assert_eq!(go_on(&bench, &mut agent).ending, Some(Ending::Done));
    assert_eq!(agent.log, ["plan", "eins", "zwei", "blick"]);
}

/// Ein Schritt bringt ein zu junges Paket mit, dann endet die App. Danach darf
/// es nicht als schon bekannt gelten.
#[test]
fn die_schranke_gilt_auch_nach_dem_neustart() {
    let mut case = zod();
    case.registry = case.registry.package("npm", "jung", &[("1.0.0", 1)]);
    let bench = Bench::new(case);
    let mut agent = Reader {
        dies_at: Some("zwei"),
        ..Reader::default()
    };
    assert!(dies(&bench, &mut agent, usize::MAX));
    let copy = bench.copy();
    let repo = Repo::open(&copy).unwrap();
    fs::remove_file(copy.join("halb.txt")).unwrap();
    repo.discard_file("src/form.js").unwrap();
    let text = read(&copy, "package.json").replace("\"zod\"", "\"jung\": \"^1.0.0\", \"zod\"");
    fs::write(copy.join("package.json"), text).unwrap();
    repo.stage(&["package.json"]).unwrap();
    repo.commit("refactor(deps): vom Agenten").unwrap();
    let run = std::panic::AssertUnwindSafe(|| go_on(&bench, &mut agent));
    // Der Auftrag für Schritt zwei nennt die Schranke.
    let _ = std::panic::catch_unwind(run);
    assert!(agent.prompts[3].contains("jung"), "{}", agent.prompts[3]);
}

#[test]
fn verwerfen_raeumt_alles_weg_und_danach_geht_nichts_mehr_weiter() {
    let (bench, _) = halfway();
    let kept = bench.kept.borrow().clone().unwrap();
    let store = UpgradeStore::new(
        bench.place.path().join("u.json"),
        bench.place.path().join("u"),
    );
    let jump = jump(&bench.case);
    let begun = store
        .begin(
            &bench.project(),
            &jump,
            HarnessKind::Claude,
            Autonomy::Careful,
        )
        .unwrap();
    store.checkpoint(begun.id).save(&kept);
    assert!(store.interrupted().unwrap()[0].state.resumable);

    let (upgrade, again) = store.resume(begun.id).unwrap();
    assert!(upgrade.running() && again == kept);
    // Zweimal zugleich geht nicht.
    assert!(matches!(store.resume(begun.id), Err(UpgradeError::Busy)));
    store.interrupted().unwrap();

    let copy = bench.copy();
    bench
        .copies
        .remove(&bench.repo(), &kept.copy, None)
        .unwrap();
    store.remove(begun.id).unwrap();
    assert!(!copy.exists());
    assert_eq!(bench.repo().branches().unwrap().len(), 1);
    assert!(store.checkpoint(begun.id).load().is_none());
    assert!(matches!(store.resume(begun.id), Err(UpgradeError::Gone)));
    let repo = bench.repo();
    let gone = Desk::reopen(&bench.copies, &repo, &kept, None).err();
    assert!(matches!(gone, Some(UpgradeError::CopyGone)));
}

#[test]
fn nach_einem_endgueltigen_ergebnis_bleibt_kein_zwischenstand() {
    let (bench, _) = halfway();
    let kept = bench.kept.borrow().clone().unwrap();
    let store = UpgradeStore::new(
        bench.place.path().join("u.json"),
        bench.place.path().join("u"),
    );
    let begun = store
        .begin(
            &bench.project(),
            &jump(&bench.case),
            HarnessKind::Claude,
            Autonomy::Careful,
        )
        .unwrap();
    store.checkpoint(begun.id).save(&kept);
    store
        .update(begun.id, |u| u.state.ending = Some(Ending::Done))
        .unwrap();
    assert!(store.checkpoint(begun.id).load().is_none());
    assert!(matches!(store.resume(begun.id), Err(UpgradeError::Final)));
}
