//! Codegesundheit (ADR-0161): messen, Verlauf, höchstens ein kleiner
//! Aufräumschritt im Monat. Echtes Git, Agent, Prüfungen und Browser sind
//! Attrappen.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use devwerft_core::automation::work::Desk;
use devwerft_core::care::health::{
    Ending, Health, HealthError, HealthStore, Kind, Kit, LONG, REST, Stage, Sum, Target, Tidied,
    choose, measure, measure_at, past, pull_request, shortened, tidy,
};
use devwerft_core::copies::Copies;
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, FlowError,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::HarnessKind;
use devwerft_core::inbox::sources;
use devwerft_core::trial::{Route, Step, keep, kept};

const DAY: i64 = 24 * 60 * 60;

// ---------------------------------------------------------------- Messen

fn health(files: &[(&str, &str)]) -> Health {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    measure(&files)
}

/// Unbenutztes als `Pfad:Name`, ganze Dateien ohne Namen.
fn unused(files: &[(&str, &str)]) -> Vec<String> {
    let mut found: Vec<String> = health(files)
        .finds
        .iter()
        .filter(|f| f.kind == Kind::Unused)
        .map(|f| {
            let name = f.name.as_deref().unwrap_or("");
            format!("{}:{name}", f.places[0].path)
        })
        .collect();
    found.sort();
    found
}

/// Eine Funktion mit `lines` Zeilen, von denen keine der anderen gleicht.
fn long_function(name: &str, lines: usize) -> String {
    let body: String = (0..lines - 2)
        .map(|n| format!("  schritt(\"{name}\", {n});\n"))
        .collect();
    format!("export function {name}() {{\n{body}}}\n")
}

#[test]
fn unbenutzt_ist_nur_was_nirgends_sonst_vorkommt() {
    let files = [
        (
            "src/preise.ts",
            "import { rund } from \"./rund\";\n\
             export const satz = 19;\n\
             export function brutto(n: number) {\n  return rund(n * satz);\n}\n\n\
             function altesFormat(n: number) {\n  return `${n} DM`;\n}\n\
             export type Rabatt = {\n  hoehe: number;\n};\n\
             const gestartet = zaehle();\n\
             export const doppelt = (n: number) =>\n  n * 2;\n",
        ),
        (
            "src/rund.ts",
            "export const rund = (n: number) => Math.round(n);\n",
        ),
        (
            "src/main.ts",
            "import { brutto } from \"./preise\";\nzeige(brutto(3));\n",
        ),
    ];
    assert_eq!(
        unused(&files),
        [
            "src/preise.ts:Rabatt",
            "src/preise.ts:altesFormat",
            "src/preise.ts:doppelt",
        ],
        "`gestartet` ruft beim Laden etwas auf und bleibt"
    );
    let found = health(&files);
    let old = found
        .finds
        .iter()
        .find(|f| f.name.as_deref() == Some("altesFormat"));
    let place = &old.unwrap().places[0];
    assert_eq!((place.from, place.to), (7, 9));
    assert_eq!((found.sum.unused, found.sum.dead), (3, 8));

    // Ein Test, eine Seite oder ein Kommentar nennt den Namen: dann bleibt er.
    for (path, text) in [
        ("src/preise.test.ts", "altesFormat; Rabatt; doppelt;"),
        (
            "index.html",
            "<b onclick=\"altesFormat(doppelt)\">Rabatt</b>",
        ),
        ("src/main.js", "// altesFormat, Rabatt, doppelt"),
    ] {
        let mut more = files.to_vec();
        more.push((path, text));
        assert_eq!(unused(&more), [""; 0], "{path}");
    }
}

#[test]
fn was_andere_aufrufen_gilt_nicht_als_unbenutzt() {
    let function = "export function laden() {\n  return 1;\n}\n";
    for path in [
        "src/routes/+page.ts",
        "pages/api/hallo.ts",
        "vite.config.ts",
        "bin/start.js",
        "tests/fixtures/alt.js",
        "src/lib/zaehler.test.ts",
        "node_modules/x/lib/y.js",
        "src/lib/Knopf.svelte.min.js",
    ] {
        assert_eq!(unused(&[(path, function)]), [""; 0], "{path}");
    }
    let library = (
        "package.json",
        r#"{"name": "teile", "exports": "./src/teile.js"}"#,
    );
    let private = (
        "package.json",
        r#"{"name": "teile", "private": true, "exports": "./src/teile.js"}"#,
    );
    let used = (
        "src/start.js",
        "import \"./teile.js\";\nimport \"./start.js\";\n",
    );
    let file = ("src/teile.js", function);
    assert_eq!(unused(&[library, file, used]), [""; 0]);
    assert_eq!(
        unused(&[private, file, used, ("README.html", "start")]),
        ["src/teile.js:laden"]
    );

    // Eigenschaften einer Komponente setzt, wer sie einbindet.
    let button = "<script>\n  export let farbe;\n  function weg() {}\n</script>\n<b>{farbe2}</b>\n";
    let page = "<script>\n  import Knopf from \"./Knopf.svelte\";\n</script>\n<Knopf />\n";
    assert_eq!(
        unused(&[
            ("src/Knopf.svelte", button),
            ("src/App.svelte", page),
            ("src/main.js", "import \"./App.svelte\";")
        ]),
        ["src/Knopf.svelte:weg"]
    );
}

#[test]
fn eine_datei_die_niemand_nennt_ist_unbenutzt() {
    let old = ("src/altes.js", "export const a = 1;\nexport const b = a;\n");
    let main = ("src/main.js", "import \"./neues.js\";\n");
    let new = ("src/neues.js", "starten();\n");
    assert_eq!(unused(&[old, main, new]), ["src/altes.js:"]);
    let page = ("index.html", "<script src=\"src/altes.js\"></script>");
    assert_eq!(unused(&[old, main, new, page]), ["src/altes.js:b"]);
    // Dann weiß erst das laufende Programm, was es lädt.
    let glob = ("src/main.js", "import.meta.glob(\"./*.js\");\n");
    assert_eq!(unused(&[old, glob, new]), ["src/altes.js:b"]);
}

const TABLE: &str = "  const kopf = document.createElement(\"thead\");
  const zeile = document.createElement(\"tr\");
  for (const name of spalten) {
    const zelle = document.createElement(\"th\");
    zelle.textContent = name.toUpperCase();
    zeile.append(zelle);
  }
  kopf.append(zeile);
  tabelle.append(kopf);
  tabelle.dataset.fertig = \"ja\";
";

#[test]
fn doppeltes_zaehlt_trotz_anderer_abstaende() {
    let one = format!("export function a(tabelle, spalten) {{\n{TABLE}}}\n");
    let two = format!(
        "// anders\n\nexport function b(tabelle, spalten) {{\n  eigenes(1);\n{}}}\n",
        TABLE.replace("  ", "\t\t")
    );
    let main = "import { a } from \"./a\";\nimport { b } from \"./b\";\na(b);\n";
    let found = health(&[
        ("src/a.ts", &one),
        ("src/b.ts", &two),
        ("src/main.ts", main),
    ]);
    let [double] = &found.finds[..] else {
        panic!("{:?}", found.finds)
    };
    assert_eq!(double.kind, Kind::Double);
    assert_eq!((double.places[0].from, double.places[0].to), (2, 11));
    assert_eq!((double.places[1].from, double.places[1].to), (5, 14));
    assert_eq!(double.places[1].path, "src/b.ts");
    assert_eq!(
        (double.lines, found.sum.doubled),
        (9, 9),
        "`}}` zählt nicht"
    );

    // Gleiche Importe und sich wiederholende Zeilen sind nichts Doppeltes.
    let imports: String = (0..20)
        .map(|n| format!("import {{ teil{n} }} from \"./teile/nummer-{n}\";\n"))
        .collect();
    let rows = "  zeile(\"immer dieselbe Zeile, lang genug\");\n".repeat(14);
    let text = format!("{imports}\nfunction f() {{\n{rows}}}\nf();\n");
    let found = health(&[("src/x.ts", &text), ("src/main.ts", &imports)]);
    assert_eq!(found.sum.doubled, 0, "{:?}", found.finds);
}

#[test]
fn lang_ist_eine_datei_nach_zeilen_mit_code() {
    let code = long_function("viel", LONG + 10);
    let commented = format!("{}{code}", "// Erklärung\n\n".repeat(300));
    let values: String = (0..900)
        .map(|n| format!("  \"wort{n}\": \"{n}\",\n"))
        .collect();
    let words = format!("export const worte = {{\n{values}}};\n");
    let main =
        "import { viel } from \"./viel\";\nimport { worte } from \"./worte\";\nviel(worte);\n";
    let found = health(&[
        ("src/viel.ts", &commented),
        ("src/worte.ts", &words),
        ("src/main.ts", main),
        ("src/viel.test.ts", &code),
        ("src/gen.ts", &format!("// @generated\n{code}")),
    ]);
    assert_eq!((found.sum.long, found.sum.excess), (1, 10));
    let [long] = &found.finds[..] else {
        panic!("{:?}", found.finds)
    };
    assert_eq!((long.kind, long.lines), (Kind::Long, 10));
    assert_eq!(found.sum.files, 3);

    // Alles in weniger, längere Zeilen zu schreiben, macht nichts kürzer.
    let lines: Vec<&str> = code.lines().collect();
    let squeezed: Vec<String> = lines.chunks(20).map(|part| part.concat()).collect();
    let less = health(&[("src/viel.ts", &squeezed.join("\n")), ("src/main.ts", main)]);
    assert!(less.sum.lines > 80, "{:?}", less.sum);
}

#[test]
fn gezeigt_werden_nur_die_groessten_funde_je_art() {
    let text: String = (0..80)
        .map(|n| format!("function weg{n}() {{}}\n"))
        .collect();
    let found = health(&[("src/main.ts", &text)]);
    assert_eq!(found.finds.len(), 80);
    let short = shortened(found.clone());
    assert_eq!((short.finds.len(), short.sum), (60, found.sum));
}

// ---------------------------------------------------------------- Welt

fn git(dir: &Path, args: &[&str], at: i64) {
    let date = format!("{at} +0000");
    let done = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?}: {done:?}");
}

#[test]
fn der_verlauf_kommt_aus_git() {
    let place = tempfile::tempdir().unwrap();
    let dir = place.path();
    let repo = Repo::init(dir).unwrap();
    let now = 1_800_000_000;
    fs::write(dir.join("main.js"), "los();\n").unwrap();
    for (days, more) in [(150, 0), (70, 3), (40, 5), (0, 9)] {
        let text = "los();\n".repeat(1 + more);
        fs::write(dir.join("main.js"), text).unwrap();
        fs::write(dir.join("tage.txt"), days.to_string()).unwrap();
        git(dir, &["add", "."], now);
        git(dir, &["commit", "-qm", "Stand"], now - days * DAY);
    }
    let head = repo.log(1).unwrap()[0].id.clone();
    let points: Vec<(i64, usize)> = past(&repo, &head, now)
        .unwrap()
        .iter()
        .map(|p| ((now - p.at) / DAY, p.sum.lines))
        .collect();
    assert_eq!(points, [(150, 1), (70, 4), (40, 6)]);
    assert_eq!(measure_at(&repo, &head).unwrap().sum.lines, 10);
}

type Move<'a> = Box<dyn Fn(&Path) + 'a>;

struct Script<'a> {
    dir: PathBuf,
    moves: Vec<Move<'a>>,
    prompts: Vec<String>,
}

impl Agent for Script<'_> {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        assert!(!step.read_only);
        self.prompts.push(step.prompt.clone());
        self.moves.remove(0)(&self.dir);
        Ok(AgentReply {
            success: true,
            summary: "Aufgeräumt.".into(),
        })
    }
}

/// Prüfungen, die nach Wörtern in `src/main.js` urteilen.
struct Bench {
    root: PathBuf,
    kinds: Vec<CheckKind>,
}

impl Checker for Bench {
    fn checks(&self) -> Vec<Check> {
        let name = |kind| match kind {
            CheckKind::Test => "Tests",
            _ => "Lint",
        };
        self.kinds
            .iter()
            .map(|kind| Check {
                name: name(*kind).into(),
                kind: *kind,
                dir: self.root.clone(),
                program: "git".into(),
                args: Vec::new(),
            })
            .collect()
    }
    fn run(&self, check: &Check) -> CheckResult {
        let text = fs::read_to_string(self.root.join("src/main.js")).unwrap();
        let red = match check.kind {
            CheckKind::Test => text.contains("KAPUTT"),
            _ => text.contains("UNSAUBER"),
        };
        let outcome = if red {
            CheckOutcome::Failed
        } else {
            CheckOutcome::Passed
        };
        CheckResult {
            name: check.name.clone(),
            outcome,
            output: format!("{} sind rot", check.name),
            count: None,
        }
    }
}

const PROJECT: [(&str, &str); 4] = [
    (
        "src/main.js",
        "import { gruss } from \"./gruss.js\";\nzeige(gruss());\n",
    ),
    (
        "src/gruss.js",
        "export function gruss() {\n  return \"Hallo\";\n}\n\n\
         export function abschied() {\n  const wort = \"Tschüss\";\n  return wort;\n}\n",
    ),
    ("src/gruss.test.js", "test(\"grüßt\", () => gruss());\n"),
    ("package.json", "{\"private\": true}\n"),
];

fn route(feature: &str) -> Route {
    Route {
        feature: feature.into(),
        steps: vec![
            Step::Click { on: "Los".into() },
            Step::Expect {
                text: "Hallo".into(),
            },
        ],
    }
}

struct World<'a> {
    files: Vec<(&'a str, String)>,
    kinds: Vec<CheckKind>,
    routes: Vec<Route>,
    /// Was der Browser beim ersten, zweiten … Mal sagt.
    plays: Vec<Result<Vec<String>, String>>,
    stop: Option<Stage>,
}

struct Played {
    result: Result<Tidied, FlowError>,
    target: Target,
    prompts: Vec<String>,
    stages: Vec<Stage>,
    plays: usize,
    changed: Vec<String>,
    left: usize,
}

impl Default for World<'_> {
    fn default() -> Self {
        Self {
            files: PROJECT
                .map(|(path, text)| (path, text.to_string()))
                .to_vec(),
            kinds: vec![CheckKind::Lint, CheckKind::Test],
            routes: Vec::new(),
            plays: Vec::new(),
            stop: None,
        }
    }
}

impl World<'_> {
    fn play(self, moves: Vec<Move<'_>>) -> Played {
        let place = tempfile::tempdir().unwrap();
        let project = place.path().join("projekt");
        let repo = Repo::init(&project).unwrap();
        repo.set_identity("Test", "test@example.org").unwrap();
        for (path, text) in &self.files {
            let path = project.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        if !self.routes.is_empty() {
            keep(&project, &self.routes, "de").unwrap();
        }
        git(&project, &["config", "core.autocrlf", "false"], 0);
        git(&project, &["add", "."], 1_800_000_000);
        git(&project, &["commit", "-qm", "init"], 1_800_000_000);
        let head = repo.log(1).unwrap()[0].id.clone();
        let main = repo.default_branch().unwrap();
        let target = choose(&measure_at(&repo, &head).unwrap(), &[]).unwrap();

        let copies = Copies::new(
            place.path().join("arbeitskopien.json"),
            place.path(),
            place.path().join("kopien"),
        );
        let desk = Desk::open_at(&copies, &repo, "Aufräumen", "claude", &main).unwrap();
        let mut agent = Script {
            dir: desk.path.clone(),
            moves,
            prompts: Vec::new(),
        };
        let cancel = AtomicBool::new(false);
        let answers = RefCell::new(self.plays);
        let plays = Cell::new(0);
        let play = |dir: &Path, routes: &[Route]| {
            assert_eq!(routes, self.routes);
            plays.set(plays.get() + 1);
            // Der Browser legt Bilder ab.
            fs::create_dir_all(dir.join(".devwerft/probelauf")).unwrap();
            fs::write(dir.join(".devwerft/probelauf/a.png"), "Bild").unwrap();
            answers.borrow_mut().remove(0)
        };
        let mut stages = Vec::new();
        let result = tidy(
            &desk,
            &copies,
            &repo,
            &target,
            &mut Kit {
                agent: &mut agent,
                checker: &Bench {
                    root: desk.path.clone(),
                    kinds: self.kinds,
                },
                play: &play,
                cancel: &cancel,
            },
            &mut |stage| {
                stages.push(stage);
                if self.stop == Some(stage) {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
        );
        // Das Projekt selbst bleibt, wie es ist.
        assert_eq!(repo.log(1).unwrap()[0].id, head);
        for (path, text) in &self.files {
            assert_eq!(&fs::read_to_string(project.join(path)).unwrap(), text);
        }
        let copy = Repo::open(&desk.path).unwrap();
        let changed = copy.since(&head).unwrap().into_iter().map(|f| f.path);
        let changed: Vec<String> = changed.collect();
        if matches!(result, Ok(Tidied::Done { .. })) {
            assert!(repo.worktree(desk.name()).unwrap().changes.is_empty());
            assert_eq!(kept(&desk.path).unwrap(), self.routes);
        }
        Played {
            result,
            target,
            stages,
            plays: plays.get(),
            changed,
            left: agent.moves.len(),
            prompts: agent.prompts,
        }
    }
}

fn swap(dir: &Path, file: &str, old: &str, new: &str) {
    let path = dir.join(file);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(old), "{old} fehlt in {file}");
    fs::write(path, text.replace(old, new)).unwrap();
}

const OLD: &str =
    "\nexport function abschied() {\n  const wort = \"Tschüss\";\n  return wort;\n}\n";

fn clean(dir: &Path) {
    swap(dir, "src/gruss.js", OLD, "");
}

fn dropped(played: &Played) -> &str {
    match &played.result {
        Ok(Tidied::Dropped(reason)) => reason,
        other => panic!("nicht verworfen: {other:?}"),
    }
}

fn failed(played: Played) -> String {
    match played.result {
        Err(FlowError::Workspace(reason)) => reason,
        other => panic!("nicht gescheitert: {other:?}"),
    }
}

// ---------------------------------------------------------------- Aufräumen

#[test]
fn unbenutztes_faellt_weg_und_alles_laeuft_noch() {
    let world = World {
        routes: vec![route("Begrüßen")],
        plays: vec![Ok(vec![]), Ok(vec![])],
        ..World::default()
    };
    let played = world.play(vec![Box::new(clean)]);
    let Ok(Tidied::Done { after, report }) = &played.result else {
        panic!("{:?}", played.result)
    };
    assert_eq!(report, "Aufgeräumt.");
    assert_eq!((played.target.before.dead, after.dead), (4, 0));
    assert_eq!(after.lines, played.target.before.lines - 4);
    assert_eq!(played.changed, ["src/gruss.js"]);
    assert_eq!(played.plays, 2, "Klickwege vorher und nachher");
    assert_eq!(
        played.stages,
        [Stage::Baseline, Stage::Changing, Stage::Checking]
    );
    assert!(played.prompts[0].contains("`abschied` in `src/gruss.js`, lines 5-8"));

    let (title, body) = pull_request(&played.target, after);
    assert_eq!(title, "refactor: Unbenutzten Code entfernen");
    assert!(body.contains("- `abschied` in `src/gruss.js`"));
    assert!(body.contains("| Unbenutzt | 4 | 0 |"), "{body}");
}

#[test]
fn wird_der_code_nicht_einfacher_verwirft_devwerft_ihn() {
    // Nur versteckt: Ein Aufruf irgendwo macht nichts einfacher.
    let hide = |dir: &Path| swap(dir, "src/main.js", "zeige(", "abschied;\nzeige(");
    let played = World::default().play(vec![Box::new(hide), Box::new(|_: &Path| {})]);
    assert!(dropped(&played).starts_with("Der Code wurde nicht kürzer"));
    assert!(played.prompts[1].contains("it must have at most"));

    // Verwickelter an anderer Stelle.
    let twist = |dir: &Path| {
        clean(dir);
        swap(
            dir,
            "src/main.js",
            "zeige(gruss());",
            "if (gruss() || 1) zeige(gruss());",
        );
    };
    let played = World::default().play(vec![Box::new(twist), Box::new(|_: &Path| {})]);
    assert_eq!(
        dropped(&played),
        "Danach wäre der Code verwickelter als vorher."
    );

    let played = World::default().play(vec![Box::new(|_: &Path| {}), Box::new(|_: &Path| {})]);
    assert_eq!(dropped(&played), "Der Agent hat nichts geändert.");
}

#[test]
fn tests_und_einstellungen_bleiben_wie_sie_sind() {
    for file in [
        "src/gruss.test.js",
        "package.json",
        "neu.md",
        "src/neu.test.js",
    ] {
        let touch = |dir: &Path| {
            clean(dir);
            let path = dir.join(file);
            let old = fs::read_to_string(&path).unwrap_or_default();
            fs::write(path, format!("{old}\n")).unwrap();
        };
        let played = World::default().play(vec![Box::new(touch), Box::new(|_: &Path| {})]);
        let reason = dropped(&played);
        assert!(
            reason.contains("die bleiben müssen") && reason.ends_with(file),
            "{reason}"
        );
    }
    // Klickwege umschreiben gilt auch nicht.
    let world = World {
        routes: vec![route("Begrüßen")],
        plays: vec![Ok(vec![])],
        ..World::default()
    };
    let rewrite = |dir: &Path| {
        clean(dir);
        keep(dir, &[route("Anderes")], "de").unwrap();
    };
    let played = world.play(vec![Box::new(rewrite), Box::new(|_: &Path| {})]);
    assert!(dropped(&played).contains("klickwege.json"));

    // Was die Messung nicht mehr liest, wäre sonst scheinbar kürzer.
    let hide = |dir: &Path| {
        clean(dir);
        swap(dir, "src/gruss.js", "export", "// @generated\nexport");
    };
    let played = World::default().play(vec![Box::new(hide), Box::new(|_: &Path| {})]);
    assert!(dropped(&played).contains("nicht mehr lesbar: src/gruss.js"));

    let mute = |dir: &Path| {
        clean(dir);
        swap(
            dir,
            "src/main.js",
            "zeige(",
            "// eslint-disable-next-line\nzeige(",
        );
    };
    let played = World::default().play(vec![Box::new(mute), Box::new(|_: &Path| {})]);
    assert!(dropped(&played).contains("stummgeschaltet: src/main.js:2"));
}

#[test]
fn einmal_darf_der_agent_nachbessern() {
    let clumsy = |dir: &Path| {
        clean(dir);
        swap(dir, "src/main.js", "zeige", "KAPUTT");
    };
    let mend = |dir: &Path| swap(dir, "src/main.js", "KAPUTT", "zeige");
    let played = World::default().play(vec![Box::new(clumsy), Box::new(mend)]);
    assert!(matches!(played.result, Ok(Tidied::Done { .. })));
    assert_eq!(played.changed, ["src/gruss.js"]);
    assert!(played.prompts[1].contains("Tests sind rot"));

    let played = World::default().play(vec![Box::new(clumsy), Box::new(|_: &Path| {})]);
    assert_eq!(
        dropped(&played),
        "Nach dem Aufräumen klappen Prüfungen nicht mehr: Tests"
    );
}

#[test]
fn klappt_ein_klickweg_nicht_mehr_wird_verworfen() {
    let broken = || Ok(vec!["Begrüßen".to_string()]);
    let world = World {
        routes: vec![route("Begrüßen")],
        plays: vec![Ok(vec![]), broken(), broken()],
        ..World::default()
    };
    let played = world.play(vec![Box::new(clean), Box::new(|_: &Path| {})]);
    assert_eq!(
        dropped(&played),
        "Nach dem Aufräumen klappt im Browser nicht mehr alles: Begrüßen"
    );
}

#[test]
fn ohne_beweis_vorher_startet_kein_agent() {
    let world = World {
        kinds: vec![CheckKind::Lint],
        ..World::default()
    };
    assert!(failed(world.play(vec![])).starts_with("Ohne laufende Tests"));

    let mut world = World::default();
    world.files[0].1.push_str("KAPUTT();\n");
    assert!(failed(world.play(vec![])).ends_with("eine Prüfung rot: Tests"));

    for (said, expected) in [
        (
            Ok(vec!["Begrüßen".to_string()]),
            "klappt im Browser nicht alles",
        ),
        (Err("Es ist kein Browser da.".to_string()), "kein Browser"),
    ] {
        let world = World {
            routes: vec![route("Begrüßen")],
            plays: vec![said],
            ..World::default()
        };
        let reason = failed(world.play(vec![]));
        assert!(reason.contains(expected), "{reason}");
    }

    // Unsauberes gab es schon vorher, das hält nicht auf.
    let mut world = World::default();
    world.files[0].1.push_str("UNSAUBER();\n");
    let played = world.play(vec![Box::new(clean)]);
    assert!(matches!(played.result, Ok(Tidied::Done { .. })));
}

#[test]
fn anhalten_geht_jederzeit() {
    for stage in [Stage::Baseline, Stage::Changing, Stage::Checking] {
        let world = World {
            stop: Some(stage),
            ..World::default()
        };
        let played = world.play(vec![Box::new(clean)]);
        assert_eq!(played.result, Err(FlowError::Cancelled), "{stage:?}");
        assert_eq!(played.left, usize::from(stage != Stage::Checking));
    }
}

#[test]
fn doppeltes_steht_danach_nur_noch_einmal() {
    let one = format!("export function a(tabelle, spalten) {{\n{TABLE}}}\n");
    let two = format!("export function b(tabelle, spalten) {{\n  eigenes(1);\n{TABLE}}}\n");
    let main = "import { a } from \"./a.js\";\nimport { b } from \"./b.js\";\na(b);\n";
    let world = World {
        files: vec![
            ("src/main.js", main.into()),
            ("src/a.js", one),
            ("src/b.js", two),
        ],
        ..World::default()
    };
    let merge = |dir: &Path| {
        let short = "import { a } from \"./a.js\";\n\nexport function b(tabelle, spalten) {\n  \
                     eigenes(1);\n  a(tabelle, spalten);\n}\n";
        fs::write(dir.join("src/b.js"), short).unwrap();
    };
    let played = world.play(vec![Box::new(merge)]);
    assert!(matches!(&played.result, Ok(Tidied::Done { after, .. }) if after.doubled == 0));
    assert!(played.prompts[0].contains("- `src/b.js`, lines 3-12"));
}

#[test]
fn aus_einer_langen_datei_kommt_ein_teil_heraus() {
    let head = "import { gross } from \"./gross.js\";\ngross();\n";
    let big = format!(
        "{}{}export const gross = () => [teil(), rest()];\n",
        long_function("teil", 100),
        long_function("rest", 350)
    );
    let world = World {
        files: vec![("src/main.js", head.into()), ("src/gross.js", big)],
        ..World::default()
    };
    let split = |dir: &Path| {
        let part = long_function("teil", 100);
        fs::write(dir.join("src/teil.js"), &part).unwrap();
        swap(
            dir,
            "src/gross.js",
            &part,
            "import { teil } from \"./teil.js\";\n",
        );
    };
    let played = world.play(vec![Box::new(split)]);
    assert_eq!(played.target.kind, Kind::Long);
    assert!(matches!(&played.result, Ok(Tidied::Done { after, .. }) if after.excess == 0));
    assert_eq!(played.changed, ["src/gross.js", "src/teil.js"]);
}

// ---------------------------------------------------------------- Merken

fn target() -> Target {
    let files = PROJECT.map(|(path, text)| (path.to_string(), text.to_string()));
    choose(&measure(&files), &[]).unwrap()
}

#[test]
fn hoechstens_ein_versuch_im_monat() {
    let place = tempfile::tempdir().unwrap();
    let store = HealthStore::new(place.path().join("codegesundheit.json"));
    let (one, two) = (Path::new("/eins"), Path::new("/zwei"));
    let begin = |project, now| store.begin(project, &target(), HarnessKind::Claude, true, now);
    let first = begin(one, 1000).unwrap();
    assert!(matches!(begin(one, 2000), Err(HealthError::Busy)));
    begin(two, 2000).unwrap();
    store
        .update(one, first.id, |t| {
            t.ending = Some(Ending::Dropped {
                reason: "Nichts gewonnen.".into(),
            });
        })
        .unwrap();
    assert!(matches!(begin(one, 2000 + DAY), Err(HealthError::TooSoon)));
    let page = store.page(one).unwrap();
    assert_eq!(page.next(), 1000 + REST);

    // Was nicht klappte, ruht länger als einen Monat.
    let shelved = page.shelved(1000 + REST);
    let files = PROJECT.map(|(path, text)| (path.to_string(), text.to_string()));
    assert_eq!(choose(&measure(&files), &shelved), None);
    assert!(page.shelved(1000 + 200 * DAY).is_empty());

    // Kam der Agent gar nicht zum Arbeiten, zählt der Versuch nicht.
    let again = begin(one, 1000 + REST).unwrap();
    store
        .update(one, again.id, |t| {
            t.free = true;
            t.ending = Some(Ending::Cancelled);
        })
        .unwrap();
    store.rest(one, 5_000_000).unwrap();
    assert!(matches!(begin(one, 4_999_999), Err(HealthError::TooSoon)));
    // Der Mensch darf trotzdem.
    let own = store.begin(one, &target(), HarnessKind::Claude, false, 4_999_999);
    assert!(own.is_ok());
}

#[test]
fn ein_neustart_beendet_was_lief() {
    let place = tempfile::tempdir().unwrap();
    let store = HealthStore::new(place.path().join("codegesundheit.json"));
    let project = Path::new("/eins");
    assert!(store.interrupted(1).unwrap().is_empty());
    let tidy = store
        .begin(project, &target(), HarnessKind::Codex, false, 10)
        .unwrap();
    store
        .update(project, tidy.id, |t| t.copy = Some("wt-1".into()))
        .unwrap();
    let broken = store.interrupted(20).unwrap();
    assert_eq!(broken[0].1.copy.as_deref(), Some("wt-1"));
    let page = store.page(project).unwrap();
    assert!(matches!(
        &page.tidies[0].ending,
        Some(Ending::Stopped { .. })
    ));
    assert_eq!(page.tidies[0].copy, None);
    assert!(store.interrupted(30).unwrap().is_empty());
}

#[test]
fn nur_ein_vorschlag_kommt_in_den_posteingang() {
    let place = tempfile::tempdir().unwrap();
    let store = HealthStore::new(place.path().join("c.json"));
    let project = Path::new("/eins");
    let mut tidy = store
        .begin(project, &target(), HarnessKind::Claude, true, 10)
        .unwrap();
    assert!(sources::health(project, &tidy).is_none());
    tidy.ending = Some(Ending::Dropped {
        reason: "Nein.".into(),
    });
    assert!(sources::health(project, &tidy).is_none());
    tidy.ending = Some(Ending::Ready);
    let item = sources::health(project, &tidy).unwrap();
    assert_eq!(item.id, sources::health_id(project));
    assert_eq!(item.subject, "src/gruss.js");
}

#[test]
fn das_ungefaehrlichste_kommt_zuerst_dran() {
    let one = format!("export function a(tabelle, spalten) {{\n{TABLE}}}\n");
    let two = format!("export function b(tabelle, spalten) {{\n{TABLE}}}\nfunction weg() {{}}\n");
    let big = long_function("gross", LONG + 50);
    let main = "import \"./a\";\nimport \"./b\";\nimport \"./gross\";\na(b, gross);\n";
    let found = health(&[
        ("src/a.ts", &one),
        ("src/b.ts", &two),
        ("src/gross.ts", &big),
        ("src/main.ts", main),
    ]);
    let mut shelved = Vec::new();
    for kind in [Kind::Unused, Kind::Double, Kind::Long] {
        let target = choose(&found, &shelved).unwrap();
        assert_eq!((target.kind, target.before), (kind, found.sum));
        shelved.extend(target.finds.iter().map(|f| f.key()));
    }
    assert_eq!(choose(&found, &shelved), None);
    assert_eq!(Sum::default().ballast(), 0);
}
