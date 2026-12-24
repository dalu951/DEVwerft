//! Testen die Tests wirklich etwas (ADR-0083)? Ohne echte Programme: Der
//! Ausführer urteilt nach dem, was in der Kopie steht.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use devwerft_core::care::DirRunner;
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::git::Repo;
use devwerft_core::proof::{
    Activity, AlarmKind, Bench, Gap, Outcome, ProofState, Reason, Verdict, compare, inventory,
    look, prove,
};
use tempfile::TempDir;

const PRICE: &str = "export function preis(menge, mitglied) {
  if (menge > 10 && mitglied) {
    return menge * 2;
  }
  return menge * 3;
}
";
const TEST: &str = "test('viele', () => {\n  assert.equal(preis(20, true), 40);\n});\n";
const PACKAGE: &str = r#"{"scripts":{"test":"node --test"}}"#;

fn out(success: bool, text: &str) -> Result<CommandOutput, RunError> {
    Ok(CommandOutput {
        success,
        stdout: text.into(),
        stderr: String::new(),
    })
}

type Judge = Rc<dyn Fn(&str) -> Result<CommandOutput, RunError>>;

/// Führt `npm run test` aus, indem `judge` den Quelltext in der Kopie liest.
#[derive(Clone)]
struct Fake {
    judge: Judge,
    /// Nicht ausgeführte Zeilen von `src/preis.js`. Ohne misst es nichts.
    missed: Option<Vec<u32>>,
    calls: Rc<RefCell<Vec<(PathBuf, String)>>>,
}

impl Fake {
    fn new(judge: impl Fn(&str) -> Result<CommandOutput, RunError> + 'static) -> Self {
        Self {
            judge: Rc::new(judge),
            missed: None,
            calls: Rc::default(),
        }
    }

    fn commands(&self) -> Vec<String> {
        self.calls.borrow().iter().map(|(_, c)| c.clone()).collect()
    }
}

impl DirRunner for Fake {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let command = format!("{program} {}", args.join(" "));
        self.calls
            .borrow_mut()
            .push((dir.to_path_buf(), command.clone()));
        if program == "node" {
            if let Some(missed) = &self.missed {
                let lines: String = (1..=6)
                    .map(|n| format!("DA:{n},{}\n", u32::from(!missed.contains(&n))))
                    .collect();
                let text = format!("SF:src/preis.js\n{lines}end_of_record\n");
                fs::write(dir.join(".devwerft-abdeckung/lcov.info"), text).unwrap();
            }
            return out(true, "");
        }
        if command == "npm ci" {
            fs::create_dir_all(dir.join("node_modules")).unwrap();
            return out(true, "");
        }
        (self.judge)(&fs::read_to_string(dir.join("src/preis.js")).unwrap())
    }
}

/// Diese Tests merken nur, wenn der Mitgliedspreis falsch ist.
fn weak() -> Fake {
    Fake::new(|text| {
        let good = text.contains("return menge * 2") && text.contains("menge > 10 && mitglied");
        out(good, "# tests 1\n# pass 1")
    })
}

struct Place {
    dir: TempDir,
    room: TempDir,
    repo: Repo,
    base: String,
    cancel: Arc<AtomicBool>,
}

impl Place {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let repo = Repo::init(dir.path()).unwrap();
        repo.set_identity("Test Person", "test@example.com")
            .unwrap();
        let mut place = Self {
            dir,
            room: TempDir::new().unwrap(),
            repo,
            base: String::new(),
            cancel: Arc::default(),
        };
        place.write("package.json", PACKAGE);
        place.write("package-lock.json", "{}");
        place.write("tests/preis.test.js", TEST);
        place.base = place.commit();
        place
    }

    fn write(&self, path: &str, text: &str) {
        let file = self.dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    /// Direkt mit libgit2, damit es ohne `git` und ohne Hooks geht.
    fn commit(&self) -> String {
        let git = git2::Repository::open(self.dir.path()).unwrap();
        let mut index = git.index().unwrap();
        index
            .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
        let tree = git.find_tree(index.write_tree().unwrap()).unwrap();
        let who = git.signature().unwrap();
        let head = git.head().ok().map(|h| h.peel_to_commit().unwrap());
        let parents: Vec<_> = head.iter().collect();
        git.commit(Some("HEAD"), &who, &who, "stand", &tree, &parents)
            .unwrap()
            .to_string()
    }

    fn stage(&self) -> PathBuf {
        self.room.path().join("kopie")
    }

    fn prove_with(&self, fake: &Fake, budget: Duration, setup: &[&str]) -> ProofState {
        let runner = |_: Duration| fake.clone();
        let bench = Bench {
            repo: &self.repo,
            project: self.dir.path(),
            place: &self.stage(),
            base: &self.base,
            setup: setup
                .iter()
                .map(|s| s.split(' ').map(String::from).collect())
                .collect(),
            runner: &runner,
            limit: Duration::from_secs(60),
            budget,
            cancel: &self.cancel,
        };
        prove(&bench, &mut |_| {}).unwrap()
    }

    fn prove(&self, fake: &Fake) -> ProofState {
        self.prove_with(fake, Duration::from_secs(600), &[])
    }

    /// Alle Dateien samt Inhalt, auch die von Git.
    fn everything(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(dir: &Path, found: &mut Vec<(PathBuf, Vec<u8>)>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, found);
                } else {
                    found.push((path.clone(), fs::read(path).unwrap()));
                }
            }
        }
        let mut found = Vec::new();
        walk(self.dir.path(), &mut found);
        found.sort();
        found
    }
}

fn verdicts(state: &ProofState) -> Vec<(u32, &str, Verdict)> {
    state
        .faults
        .iter()
        .map(|f| (f.line, f.after.as_str(), f.verdict))
        .collect()
}

#[test]
fn findet_was_die_tests_nicht_bemerken() {
    let place = Place::new();
    place.write("src/preis.js", PRICE);
    let before = place.everything();
    let fake = weak();
    let state = place.prove(&fake);

    assert_eq!(state.outcome, Some(Outcome::Done { left: 0 }));
    let survived: Vec<_> = state.survivors().map(|f| (f.line, &*f.after)).collect();
    assert!(survived.contains(&(5, "return menge / 3;")), "{survived:?}");
    assert!(!survived.iter().any(|(line, _)| *line < 5), "{survived:?}");
    assert!(verdicts(&state).contains(&(3, "return menge / 2;", Verdict::Caught)));
    assert_eq!(state.planned, state.faults.len());
    assert_eq!(state.coverage, None);

    // Alles lief in der Kopie, und im Projekt blieb jedes Byte gleich.
    let project = dunce::canonicalize(place.dir.path()).unwrap();
    assert!(
        fake.calls
            .borrow()
            .iter()
            .all(|(dir, _)| !dir.starts_with(&project))
    );
    assert_eq!(place.everything(), before);
    assert!(!place.stage().exists());
}

#[test]
fn nur_geaenderte_zeilen_auch_aus_commits_seit_dem_ausgangspunkt() {
    let mut place = Place::new();
    place.write("src/preis.js", PRICE);
    place.base = place.commit();
    place.write("src/preis.js", &PRICE.replace("menge * 3", "menge * 4"));
    place.commit();
    let state = place.prove(&weak());
    assert!(!state.faults.is_empty());
    assert!(state.faults.iter().all(|f| f.line == 5));
}

/// Die App stirbt, während ein Fehler eingebaut ist.
#[test]
fn nach_einem_absturz_ist_das_projekt_unveraendert() {
    let place = Place::new();
    place.write("src/preis.js", PRICE);
    let before = place.everything();
    let fake = Fake::new(|text| {
        assert_eq!(text, PRICE, "Absturz mit eingebautem Fehler");
        out(true, "")
    });
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| place.prove(&fake)));
    assert!(crashed.is_err());
    assert_eq!(place.everything(), before);

    // Reste einer früheren Probe stören die nächste nicht.
    fs::create_dir_all(place.stage().join("stand/src")).unwrap();
    fs::write(place.stage().join("stand/src/preis.js"), "kaputt").unwrap();
    let state = place.prove(&weak());
    assert_eq!(state.outcome, Some(Outcome::Done { left: 0 }));
}

/// Ein Verweis in der Kopie, der ins Projekt führt, darf nichts durchlassen.
#[cfg(unix)]
#[test]
fn schreibt_nie_durch_verweise_hinaus() {
    let place = Place::new();
    place.write("src/preis.js", PRICE);
    let source = place.dir.path().join("src");
    let before = place.everything();
    let fake = Fake::new(|_| out(true, ""));
    let calls = Rc::clone(&fake.calls);
    let judge = Fake {
        judge: Rc::new(move |_| {
            // Ein Test ersetzt in der Kopie den Ordner durch einen Verweis.
            let stage = calls.borrow().last().unwrap().0.join("src");
            if !stage.is_symlink() {
                fs::remove_dir_all(&stage).unwrap();
                std::os::unix::fs::symlink(&source, &stage).unwrap();
            }
            out(true, "")
        }),
        ..fake
    };
    let runner = |_: Duration| judge.clone();
    let result = prove(
        &Bench {
            repo: &place.repo,
            project: place.dir.path(),
            place: &place.stage(),
            base: &place.base,
            setup: Vec::new(),
            runner: &runner,
            limit: Duration::from_secs(60),
            budget: Duration::from_secs(600),
            cancel: &place.cancel,
        },
        &mut |_| {},
    );
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("nicht in der Kopie")
    );
    assert_eq!(place.everything(), before);
}

#[test]
fn abdeckung_nennt_luecken_und_spart_dort_fehler() {
    let place = Place::new();
    place.write("src/preis.js", PRICE);
    let fake = Fake {
        missed: Some(vec![5]),
        ..weak()
    };
    let state = place.prove(&fake);
    let coverage = state.coverage.as_ref().unwrap();
    // Zeile 4 und 6 sind nur Klammern.
    assert_eq!((coverage.lines, coverage.covered), (4, 3));
    assert_eq!(
        coverage.gaps,
        [Gap {
            path: "src/preis.js".into(),
            ranges: vec![(5, 5)]
        }]
    );
    assert!(state.faults.iter().all(|f| f.line != 5));

    // Eine Datei, die kein Test lädt, fehlt im Ergebnis ganz.
    place.write("src/neu.js", "export const doppelt = (x) => x * 2;\n");
    let state = place.prove(&fake);
    assert!(
        state
            .coverage
            .unwrap()
            .gaps
            .iter()
            .any(|g| g.path == "src/neu.js" && g.ranges == [(1, 1)])
    );
}

#[test]
fn ohne_gruene_tests_kein_urteil() {
    let place = Place::new();
    place.write("src/preis.js", PRICE);
    let reason = |fake: Fake| match place.prove(&fake).outcome {
        Some(Outcome::Unusable { reason, .. }) => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(reason(Fake::new(|_| out(false, "rot"))), Reason::Red);
    assert_eq!(
        reason(Fake::new(|_| out(true, "# tests 0"))),
        Reason::NoneRan
    );
    assert_eq!(
        reason(Fake::new(|_| Err(RunError::NotFound("npm".into())))),
        Reason::Missing
    );
    assert_eq!(
        reason(Fake::new(|_| Err(RunError::TimedOut("…".into())))),
        Reason::TimedOut
    );
}

#[test]
fn endlosschleifen_sind_bemerkt_und_unuebersetzbares_zaehlt_nicht() {
    let place = Place::new();
    place.write("src/preis.js", PRICE);
    let state = place.prove(&Fake::new(|text| {
        if text.contains("menge <= 10") {
            Err(RunError::TimedOut("hängt".into()))
        } else if text != PRICE {
            out(false, "error: could not compile `x`")
        } else {
            out(true, "")
        }
    }));
    let all = verdicts(&state);
    assert_eq!(all[0].2, Verdict::Caught, "{all:?}");
    assert!(all[1..].iter().all(|v| v.2 == Verdict::Unusable));
    assert_eq!(state.survivors().count(), 0);
}

#[test]
fn zeitgrenze_anhalten_und_nichts_zu_tun() {
    let place = Place::new();
    assert_eq!(place.prove(&weak()).outcome, Some(Outcome::Nothing));
    // Geänderte Tests allein sind kein Code, in den ein Fehler passt.
    place.write("tests/preis.test.js", "test('x', () => {});\n");
    assert_eq!(place.prove(&weak()).outcome, Some(Outcome::Nothing));

    place.write("src/preis.js", PRICE);
    let state = place.prove_with(&weak(), Duration::ZERO, &[]);
    assert!(
        matches!(state.outcome, Some(Outcome::Done { left }) if left > 0),
        "{:?}",
        state.outcome
    );
    assert!(state.faults.is_empty());

    place.write("lib/a.py", "x = 1 == 2\n");
    fs::remove_file(place.dir.path().join("src/preis.js")).unwrap();
    assert_eq!(place.prove(&weak()).outcome, Some(Outcome::NoTests));

    place.write("src/preis.js", PRICE);
    place.cancel.store(true, Ordering::Relaxed);
    assert_eq!(place.prove(&weak()).outcome, Some(Outcome::Stopped));
}

#[test]
fn richtet_die_kopie_einmal_ein_und_meldet_schritte() {
    let place = Place::new();
    place.write("src/preis.js", PRICE);
    let fake = weak();
    place.prove_with(&fake, Duration::from_secs(600), &["npm ci"]);
    let commands = fake.commands();
    assert_eq!(commands[0], "npm ci");
    assert_eq!(commands.iter().filter(|c| *c == "npm ci").count(), 1);
    assert_eq!(commands[1], "npm run test");

    let steps = RefCell::new(Vec::new());
    let runner = |_: Duration| fake.clone();
    prove(
        &Bench {
            repo: &place.repo,
            project: place.dir.path(),
            place: &place.stage(),
            base: &place.base,
            setup: Vec::new(),
            runner: &runner,
            limit: Duration::from_secs(60),
            budget: Duration::from_secs(600),
            cancel: &place.cancel,
        },
        &mut |state| steps.borrow_mut().push(state.activity),
    )
    .unwrap();
    let mut steps = steps.into_inner();
    steps.dedup();
    assert_eq!(
        steps,
        [
            Some(Activity::Copying),
            Some(Activity::Baseline),
            Some(Activity::Coverage),
            Some(Activity::Trying),
            None
        ]
    );
}

#[test]
fn projekt_im_unterordner() {
    let place = Place::new();
    place.write("app/package.json", PACKAGE);
    place.write("app/package-lock.json", "{}");
    place.write("app/src/preis.js", PRICE);
    let project = place.dir.path().join("app");
    let fake = weak();
    let runner = |_: Duration| fake.clone();
    let state = prove(
        &Bench {
            repo: &place.repo,
            project: &project,
            place: &place.stage(),
            base: &place.base,
            setup: Vec::new(),
            runner: &runner,
            limit: Duration::from_secs(60),
            budget: Duration::from_secs(600),
            cancel: &place.cancel,
        },
        &mut |_| {},
    )
    .unwrap();
    assert!(state.faults.iter().all(|f| f.path == "src/preis.js"));
    assert!(state.survivors().count() > 0);
    assert!(
        fake.calls
            .borrow()
            .iter()
            .all(|(dir, _)| dir.ends_with("app"))
    );
}

#[test]
fn git_nennt_beide_fassungen_und_den_ausgangspunkt() {
    let place = Place::new();
    let base = place.repo.work_base().unwrap().unwrap();
    assert_eq!((base.commit, base.branch), (place.base.clone(), None));

    let main = place.repo.info().unwrap().head_branch.unwrap();
    place.repo.create_branch("arbeit", true).unwrap();
    place.write("src/preis.js", PRICE);
    place.commit();
    fs::remove_file(place.dir.path().join("tests/preis.test.js")).unwrap();
    let base = place.repo.work_base().unwrap().unwrap();
    // `git init` nennt den ersten Branch je nach Rechner anders.
    if ["main", "master"].contains(&main.as_str()) {
        assert_eq!(base.commit, place.base);
        assert_eq!(base.branch, Some(main));
    }

    let files = place.repo.since(&place.base).unwrap();
    let paths: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["src/preis.js", "tests/preis.test.js"]);
    assert_eq!(files[0].added, [1, 2, 3, 4, 5, 6]);
    assert_eq!(files[0].before, None);
    assert_eq!(files[1].after, None);
    let (before, after) = inventory(&files);
    let alarms = compare(&before, &after);
    assert_eq!(alarms.len(), 1);
    assert_eq!(alarms[0].kind, AlarmKind::Removed);
    assert_eq!(alarms[0].name.as_deref(), Some("viele"));

    // Der Blick ohne Testlauf sagt dasselbe und nennt den Ausgangspunkt.
    let seen = look(&place.repo, place.dir.path()).unwrap().unwrap();
    assert_eq!(seen.base, base);
    assert_eq!(seen.alarms.len(), 1);
    assert_eq!(seen.testable, base.branch.is_some());
}

#[test]
fn ohne_ersten_commit_gibt_es_keinen_ausgangspunkt() {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    assert_eq!(repo.work_base().unwrap(), None);
    assert_eq!(look(&repo, dir.path()).unwrap(), None);
}
