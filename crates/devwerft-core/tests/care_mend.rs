//! Sammel-Updates zerlegen und frisch halten (ADR-0156): Suche nach dem Paket,
//! an dem die CI scheitert, Grenzen, und was nie angefasst wird.

#[path = "common/registry.rs"]
mod registry;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use devwerft_core::care::autopilot::{
    AutopilotStore, Built, Desk, Hold, MOST_RUNS, Made, Order, OwnProposal, ProjectAutopilot,
    Service, Settings, Size, Yard, mend, prepare_update_proposal, rebuild_proposal, tend,
    without_shelved,
};
use devwerft_core::care::{Cooldown, DirRunner, Inspector, Scope, Step};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::forge::{CiCheck, CiState, ForgeError, Gate, PullState, Standing};
use devwerft_core::git::Repo;
use registry::{Registry, now};

const MINUTE: i64 = 60;
const DAY: i64 = 24 * 60 * MINUTE;
const START: i64 = 1_000_000;

fn step(name: &str) -> Step {
    Step {
        ecosystem: "npm".into(),
        name: name.into(),
        from: vec!["1.0.0".into()],
        to: vec!["1.1.0".into()],
    }
}

fn check(name: &str, state: CiState) -> CiCheck {
    CiCheck {
        name: name.into(),
        state,
        url: None,
        log: None,
        skipped: false,
    }
}

type Broken = Box<dyn Fn(&BTreeSet<String>) -> bool>;

/// Dienst, Rechner und CI in einem. Die CI ist rot, wenn `broken` es sagt.
struct World {
    packages: RefCell<Vec<String>>,
    broken: Broken,
    /// Lassen sich nur zusammen bewegen.
    tied: Vec<Vec<String>>,
    commits: RefCell<BTreeMap<String, BTreeSet<String>>>,
    branch: RefCell<String>,
    main: RefCell<String>,
    main_state: Cell<CiState>,
    state: Cell<PullState>,
    draft: Cell<bool>,
    gate: Cell<Gate>,
    /// Neustart der CI: unmöglich, bleibt rot, wird grün.
    rerun: Cell<Option<bool>>,
    reruns: Cell<usize>,
    healed: Cell<bool>,
    silent: Cell<bool>,
    pushes: Cell<usize>,
    builds: Cell<usize>,
    /// Der nächste Push kommt an, aber die Antwort geht verloren.
    lost: Cell<bool>,
    said: RefCell<Vec<String>>,
}

impl World {
    fn new(packages: &[&str], broken: impl Fn(&BTreeSet<String>) -> bool + 'static) -> Self {
        let all: BTreeSet<String> = packages.iter().map(|p| p.to_string()).collect();
        Self {
            packages: RefCell::new(all.iter().cloned().collect()),
            broken: Box::new(broken),
            tied: Vec::new(),
            commits: RefCell::new(BTreeMap::from([("own-0".to_string(), all)])),
            branch: RefCell::new("own-0".into()),
            main: RefCell::new("main-1".into()),
            main_state: Cell::new(CiState::Success),
            state: Cell::new(PullState::Open),
            draft: Cell::new(false),
            gate: Cell::new(Gate::Free),
            rerun: Cell::new(None),
            reruns: Cell::new(0),
            healed: Cell::new(false),
            silent: Cell::new(false),
            pushes: Cell::new(0),
            builds: Cell::new(0),
            lost: Cell::new(false),
            said: RefCell::default(),
        }
    }

    fn shown(&self) -> Vec<String> {
        let commits = self.commits.borrow();
        commits[&*self.branch.borrow()].iter().cloned().collect()
    }
}

impl Service for World {
    fn standing(&self, _: u64) -> Result<Standing, ForgeError> {
        Ok(Standing {
            state: self.state.get(),
            draft: self.draft.get(),
            head: "pflege/abhaengigkeiten-1".into(),
            base: "main".into(),
            sha: self.branch.borrow().clone(),
            gate: self.gate.get(),
            landed: None,
        })
    }
    fn merge(&self, _: u64, _: &str) -> Result<(), ForgeError> {
        panic!("ein Zwischenstand darf nie zusammengeführt werden")
    }
    fn head(&self, _: &str) -> Result<String, ForgeError> {
        Ok(self.main.borrow().clone())
    }
    fn checks(&self, sha: &str) -> Result<Vec<CiCheck>, ForgeError> {
        if sha.starts_with("main") {
            return Ok(vec![check("test", self.main_state.get())]);
        }
        if self.silent.get() {
            return Ok(Vec::new());
        }
        let red = (self.broken)(&self.commits.borrow()[sha]) && !self.healed.get();
        let state = if red {
            CiState::Failure
        } else {
            CiState::Success
        };
        Ok(vec![check("lint", CiState::Success), check("test", state)])
    }
}

impl Desk for World {
    fn rerun(&self, _: &str, _: &[CiCheck]) -> Result<bool, ForgeError> {
        let Some(helps) = self.rerun.get() else {
            return Ok(false);
        };
        self.reruns.set(self.reruns.get() + 1);
        self.healed.set(helps);
        Ok(true)
    }
    fn comment(&self, _: u64, text: &str) -> Result<(), ForgeError> {
        self.said.borrow_mut().push(text.into());
        Ok(())
    }
    fn close(&self, _: u64, text: &str) -> Result<(), ForgeError> {
        self.said.borrow_mut().push(text.into());
        self.state.set(PullState::Closed);
        Ok(())
    }
}

impl Yard for World {
    fn build(&self, order: &Order) -> Result<Option<Built>, String> {
        self.builds.set(self.builds.get() + 1);
        let allowed = |name: &String| {
            let listed = order
                .scope
                .only
                .as_ref()
                .is_none_or(|only| only.contains(&("npm".to_string(), name.clone())));
            listed && !order.scope.without.iter().any(|s| s.name == *name)
        };
        let mut set: BTreeSet<String> = self
            .packages
            .borrow()
            .iter()
            .filter(|p| allowed(p))
            .cloned()
            .collect();
        for tied in &self.tied {
            if !tied.iter().all(|t| set.contains(t)) {
                set.retain(|p| !tied.contains(p));
            }
        }
        if set.is_empty() {
            return Ok(None);
        }
        let sha = format!("own-{}", self.builds.get());
        let steps = set.iter().map(|p| step(p)).collect();
        self.commits.borrow_mut().insert(sha.clone(), set);
        Ok(Some(Built {
            sha,
            size: Size::Small,
            steps,
        }))
    }

    fn replace(&self, branch: &str, expected: &str, sha: &str) -> Result<(), String> {
        assert_eq!(branch, "pflege/abhaengigkeiten-1");
        if *self.branch.borrow() != expected {
            return Err("stale info".into());
        }
        *self.branch.borrow_mut() = sha.into();
        self.pushes.set(self.pushes.get() + 1);
        if self.lost.replace(false) {
            return Err("Verbindung weg".into());
        }
        Ok(())
    }
}

struct Bench {
    _dir: tempfile::TempDir,
    store: AutopilotStore,
    clock: Cell<i64>,
}

impl Bench {
    fn new(world: &World) -> Self {
        Self::with(world, Settings::default())
    }

    fn with(world: &World, settings: Settings) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = AutopilotStore::new(&dir.path().join("autopilot.json"));
        let settings = Settings {
            enabled: true,
            ..settings
        };
        store.set_settings("/p", settings, START).unwrap();
        let own = OwnProposal {
            number: 7,
            title: "chore(deps): x".into(),
            url: "https://git/7".into(),
            branch: "pflege/abhaengigkeiten-1".into(),
            base: "main".into(),
            sha: "own-0".into(),
            size: Size::Small,
            opened: START,
            hold: None,
            asked: None,
            made: Made {
                start: "main-1".into(),
                as_of: START,
                steps: world.packages.borrow().iter().map(|p| step(p)).collect(),
            },
            search: None,
            runs: 0,
            rerun: None,
            stuck: false,
            refreshed: None,
            refreshes: 0,
            rest_until: 0,
            next: None,
        };
        store.proposed("/p", own).unwrap();
        Self {
            _dir: dir,
            store,
            clock: Cell::new(START),
        }
    }

    fn entry(&self) -> ProjectAutopilot {
        self.store.load().unwrap().projects["/p"].clone()
    }

    fn own(&self) -> OwnProposal {
        self.entry().pending.unwrap()
    }

    fn shelved(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .entry()
            .shelved
            .into_iter()
            .map(|s| s.step.name)
            .collect();
        names.sort();
        names
    }

    fn look(&self, world: &World, later: i64) -> Result<(), String> {
        self.clock.set(self.clock.get() + later);
        mend(&self.store, "/p", world, world, self.clock.get())
    }

    /// Sieht alle zehn Minuten nach, bis die Suche vorbei ist.
    fn search(&self, world: &World) {
        for _ in 0..40 {
            self.look(world, 10 * MINUTE).unwrap();
            assert!(world.pushes.get() + world.reruns.get() <= usize::from(MOST_RUNS));
        }
        let own = self.entry().pending;
        assert!(own.is_none_or(|o| o.search.is_none() && o.next.is_none()));
    }
}

const TEN: [&str; 10] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];

#[test]
fn findet_das_schuldige_paket_und_bringt_den_rest_gruen_durch() {
    for culprit in TEN {
        let world = World::new(&TEN, move |set| set.contains(culprit));
        let bench = Bench::new(&world);
        bench.search(&world);
        assert_eq!(bench.shelved(), [culprit]);
        let rest: Vec<&str> = TEN.into_iter().filter(|p| *p != culprit).collect();
        assert_eq!(world.shown(), rest);
        let entry = bench.entry();
        assert_eq!(entry.shelved[0].checks, ["test"]);
        assert_eq!(entry.shelved[0].url, "https://git/7");
        let said = world.said.borrow();
        assert_eq!(said.len(), 1);
        assert!(said[0].contains(&format!("`{culprit}` `1.0.0` → `1.1.0`")));
        // Das nächste Sammel-Update lässt es weg, eine neuere Version nicht.
        let scope = without_shelved(&entry.shelved);
        assert_eq!(scope.without[0].name, culprit);
        bench.store.unshelve("/p", "npm", culprit).unwrap();
        assert!(bench.shelved().is_empty());
    }
}

#[test]
fn findet_auch_zwei_und_solche_die_nur_zusammen_gehen() {
    let world = World::new(&TEN, |set| set.contains("b") || set.contains("g"));
    let bench = Bench::new(&world);
    bench.search(&world);
    assert_eq!(bench.shelved(), ["b", "g"]);
    assert_eq!(world.shown().len(), 8);

    // d und e hängen aneinander. Welches stört, lässt sich nicht trennen.
    let mut world = World::new(&TEN, |set| set.contains("e"));
    world.tied = vec![vec!["d".into(), "e".into()]];
    let bench = Bench::new(&world);
    bench.search(&world);
    assert_eq!(bench.shelved(), ["d", "e"]);
    assert_eq!(world.shown().len(), 8);

    // Jedes für sich ist in Ordnung, nur beide zusammen nicht.
    let world = World::new(&TEN, |set| set.contains("c") && set.contains("h"));
    let bench = Bench::new(&world);
    bench.search(&world);
    assert_eq!(bench.shelved().len(), 1);
    assert_eq!(world.shown().len(), 9);
}

#[test]
fn die_zahl_der_laeufe_ist_begrenzt() {
    let many: Vec<String> = (0..200).map(|i| format!("p{i:03}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let world = World::new(&many, |set| {
        ["p030", "p090", "p150"].iter().any(|p| set.contains(*p))
    });
    world.rerun.set(Some(false));
    let bench = Bench::new(&world);
    bench.search(&world);
    let runs = world.pushes.get() + world.reruns.get();
    assert!(runs <= usize::from(MOST_RUNS), "{runs}");
    // Was am Ende dasteht, war schon einmal grün.
    let shown: BTreeSet<String> = world.shown().into_iter().collect();
    assert!(!shown.is_empty() && !(world.broken)(&shown));
    assert!(world.said.borrow()[0].contains("nicht mehr prüfen"));
    // Und es fängt nicht wieder von vorn an.
    let before = world.pushes.get();
    bench.look(&world, DAY).unwrap();
    assert_eq!(world.pushes.get(), before);
}

#[test]
fn ohne_je_gruene_ci_wird_kein_paket_beschuldigt() {
    let world = World::new(&TEN, |_| true);
    world.main_state.set(CiState::None);
    let bench = Bench::new(&world);
    bench.search(&world);
    assert!(bench.shelved().is_empty());
    assert_eq!(world.shown(), TEN, "der ganze Vorschlag steht wieder da");
    assert!(bench.own().stuck);
}

#[test]
fn ein_einzelnes_schuldiges_paket_schliesst_den_vorschlag() {
    let world = World::new(&["a"], |set| set.contains("a"));
    let bench = Bench::new(&world);
    bench.search(&world);
    assert_eq!(bench.shelved(), ["a"]);
    assert_eq!(world.state.get(), PullState::Closed);
    assert!(bench.entry().pending.is_none());
    assert_eq!(world.pushes.get(), 0);
}

#[test]
fn zufaellig_rot_loest_keine_suche_aus() {
    let world = World::new(&TEN, |_| true);
    world.rerun.set(Some(true));
    let bench = Bench::new(&world);
    bench.search(&world);
    assert_eq!((world.reruns.get(), world.pushes.get()), (1, 0));
    assert!(bench.shelved().is_empty());
}

#[test]
fn was_ein_mensch_angefasst_hat_bleibt_liegen() {
    type Change = fn(&World);
    let changes: [Change; 3] = [
        |w| {
            let set = BTreeSet::from(["a".to_string()]);
            w.commits.borrow_mut().insert("fremd".into(), set);
            *w.branch.borrow_mut() = "fremd".into();
        },
        |w| w.draft.set(true),
        // Dann hilft auch Zerlegen nicht.
        |w| w.main_state.set(CiState::Failure),
    ];
    for change in changes {
        let world = World::new(&TEN, |_| true);
        world.gate.set(Gate::Behind);
        *world.main.borrow_mut() = "main-2".into();
        change(&world);
        let bench = Bench::new(&world);
        bench.search(&world);
        bench.look(&world, 30 * DAY).unwrap();
        assert_eq!((world.pushes.get(), world.reruns.get()), (0, 0));
    }

    // Auch mitten in der Suche.
    let world = World::new(&TEN, |set| set.contains("c"));
    let bench = Bench::new(&world);
    bench.look(&world, 10 * MINUTE).unwrap();
    assert_eq!(world.pushes.get(), 1);
    changes[0](&world);
    for _ in 0..5 {
        bench.look(&world, 10 * MINUTE).unwrap();
    }
    assert_eq!(world.pushes.get(), 1);

    // Und mit ausgeschaltetem Schalter.
    let world = World::new(&TEN, |_| true);
    let off = Settings {
        mend_updates: false,
        ..Settings::default()
    };
    let bench = Bench::with(&world, off);
    assert!(!bench.entry().needs_look());
    bench.search(&world);
    assert!(Bench::new(&world).entry().needs_look());
    assert_eq!(world.pushes.get(), 0);
}

#[test]
fn zwischenstaende_werden_nie_zusammengefuehrt() {
    let world = World::new(&TEN, |set| set.contains("a"));
    let merging = Settings {
        merge_updates: true,
        ..Settings::default()
    };
    let bench = Bench::with(&world, merging);
    for _ in 0..3 {
        bench.look(&world, 10 * MINUTE).unwrap();
        let later = bench.clock.get() + 5 * DAY;
        // `World::merge` bricht den Test ab.
        tend(&bench.store, "/p", &world, later, |_| unreachable!()).unwrap();
        assert!(bench.own().search.is_some());
        assert_eq!(bench.own().hold, Some(Hold::Searching));
    }
}

#[test]
fn nach_einem_abbruch_beim_uebertragen_geht_es_weiter() {
    let world = World::new(&TEN, |set| set.contains("c"));
    let bench = Bench::new(&world);
    world.lost.set(true);
    assert!(bench.look(&world, 10 * MINUTE).is_err());
    assert_eq!(world.pushes.get(), 1);
    assert!(bench.own().next.is_some());
    bench.look(&world, 10 * MINUTE).unwrap();
    assert_eq!(bench.own().sha, *world.branch.borrow());
    bench.search(&world);
    assert_eq!(bench.shelved(), ["c"]);
}

#[test]
fn eine_stumme_ci_beendet_die_suche() {
    let world = World::new(&TEN, |set| set.contains("c"));
    let bench = Bench::new(&world);
    bench.look(&world, 10 * MINUTE).unwrap();
    world.silent.set(true);
    bench.look(&world, 10 * MINUTE).unwrap();
    assert!(bench.own().search.is_some());
    bench.look(&world, 2 * DAY).unwrap();
    assert!(bench.own().search.is_none() && bench.own().stuck);
    assert_eq!(world.shown(), TEN);
}

#[test]
fn alte_vorschlaege_kommen_auf_den_neuen_stand() {
    let world = World::new(&TEN, |_| false);
    let bench = Bench::new(&world);
    // Steht nichts im Weg, bleibt er eine Woche, wie er ist.
    *world.main.borrow_mut() = "main-2".into();
    bench.look(&world, 6 * DAY).unwrap();
    assert_eq!(world.pushes.get(), 0);
    bench.look(&world, 2 * DAY).unwrap();
    assert_eq!(world.pushes.get(), 1);
    assert_eq!(bench.own().made.start, "main-2");
    assert_eq!(bench.own().runs, 0, "das zählt nicht zur Suche");

    // Steht etwas im Weg, gleich. Danach immer seltener.
    let world = World::new(&TEN, |_| false);
    world.gate.set(Gate::Conflict);
    let bench = Bench::new(&world);
    bench.look(&world, 10 * MINUTE).unwrap();
    assert_eq!(world.pushes.get(), 0, "der Hauptzweig steht noch da");
    for hour in 0..(11 * 24) {
        *world.main.borrow_mut() = format!("main-neu-{hour}");
        bench.look(&world, 60 * MINUTE).unwrap();
    }
    assert_eq!(world.pushes.get(), 5, "nach 0, 1, 3, 6 und 10 Tagen");

    // Ein roter Hauptzweig ist kein guter Ausgangspunkt.
    let world = World::new(&TEN, |_| false);
    world.gate.set(Gate::Behind);
    world.main_state.set(CiState::Failure);
    *world.main.borrow_mut() = "main-2".into();
    let bench = Bench::new(&world);
    bench.look(&world, DAY).unwrap();
    assert_eq!(world.pushes.get(), 0);
}

#[test]
fn hat_sich_alles_erledigt_schliesst_sich_der_vorschlag() {
    let world = World::new(&TEN, |_| false);
    let bench = Bench::new(&world);
    world.packages.borrow_mut().clear();
    *world.main.borrow_mut() = "main-2".into();
    bench.look(&world, 8 * DAY).unwrap();
    assert_eq!(world.state.get(), PullState::Closed);
    assert!(bench.entry().pending.is_none());
}

/// Cargo mit drei Paketen. `zeta` zieht `yota` mit.
struct FakeCargo;

const NAMES: [&str; 3] = ["alpha", "yota", "zeta"];

fn lock(versions: &BTreeMap<String, String>) -> String {
    let mut text = String::from("version = 4\n");
    for (name, version) in versions {
        text.push_str(&format!(
            "\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n\
             source = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"00\"\n"
        ));
    }
    text
}

fn versions(text: &str) -> BTreeMap<String, String> {
    NAMES
        .iter()
        .map(|name| {
            let at = text.find(&format!("name = \"{name}\"")).unwrap();
            let version = text[at..].split("version = \"").nth(1).unwrap();
            let version = version.split('"').next().unwrap();
            ((*name).to_string(), version.to_string())
        })
        .collect()
}

impl DirRunner for FakeCargo {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        assert_eq!((program, args[0]), ("cargo", "update"));
        let file = dir.join("Cargo.lock");
        let mut locked = versions(&fs::read_to_string(&file).unwrap());
        for name in NAMES {
            let named = args.get(1).map(|spec| spec.split('@').next().unwrap());
            if named.is_none_or(|n| n == name || (n == "zeta" && name == "yota")) {
                locked.insert(name.into(), "1.1.0".into());
            }
        }
        fs::write(file, lock(&locked)).unwrap();
        Ok(CommandOutput {
            success: true,
            stdout: String::new(),
            stderr: String::new(),
        })
    }
}

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn cargo_repo(root: &Path) -> Repo {
    fs::create_dir_all(root).unwrap();
    let repo = Repo::init(root).unwrap();
    repo.set_identity("Test", "test@example.com").unwrap();
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    let old = NAMES
        .iter()
        .map(|n| ((*n).to_string(), "1.0.0".to_string()));
    fs::write(root.join("Cargo.lock"), lock(&old.collect())).unwrap();
    repo.stage(&["Cargo.toml", "Cargo.lock"]).unwrap();
    repo.commit("start").unwrap();
    repo
}

#[test]
fn baut_den_vorschlag_mit_weniger_paketen_und_uebertraegt_ihn_sicher() {
    let dir = tempfile::tempdir().unwrap();
    let home = dunce::canonicalize(dir.path()).unwrap();
    let (root, server) = (home.join("repo"), home.join("dienst.git"));
    let repo = cargo_repo(&root);
    let git = |args: &[&str]| git_in(&root, args);
    git(&["init", "-q", "--bare", &server.to_string_lossy()]);
    git(&["remote", "add", "origin", &server.to_string_lossy()]);
    let base = repo.info().unwrap().head_branch.unwrap();

    let old = 10_000;
    let registry = NAMES.iter().fold(Registry::default(), |r, name| {
        r.package("crates.io", name, &[("1.0.0", old), ("1.1.0", old)])
    });
    let inspector = || Inspector::new(&registry, Cooldown::default(), now());
    let branch = "pflege/abhaengigkeiten-1";
    let whole = prepare_update_proposal(
        &root,
        &base,
        branch,
        &home.join("wt"),
        &FakeCargo,
        &inspector(),
        &Scope::default(),
    )
    .unwrap();
    let names = |steps: &[Step]| steps.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&whole.made.steps), NAMES);
    assert_eq!(whole.made.as_of, now().timestamp());
    let first = whole.update.commit.clone();
    git(&["push", "-q", "origin", branch]);
    git(&["branch", "-D", branch]);

    let build = |scope: Scope| {
        let order = Order {
            start: whole.made.start.clone(),
            as_of: whole.made.as_of,
            scope,
        };
        rebuild_proposal(&root, &order, &home.join("wt2"), &FakeCargo, &inspector()).unwrap()
    };
    let pick = |wanted: &[&str]| {
        let steps: Vec<Step> = whole
            .made
            .steps
            .iter()
            .filter(|s| wanted.contains(&s.name.as_str()))
            .cloned()
            .collect();
        steps
    };
    let part = build(Scope::only(&pick(&["alpha", "yota"]))).unwrap();
    assert_eq!(names(&part.steps), ["alpha", "yota"]);
    assert_eq!(part.size, Size::Small);
    // zeta ginge nur mit yota: Dann bleibt es weg, alpha kommt trotzdem.
    let without = |names: &[&str]| Scope {
        only: None,
        without: pick(names),
    };
    assert_eq!(names(&build(without(&["yota"])).unwrap().steps), ["alpha"]);
    assert!(build(without(&NAMES)).is_none());
    // Eine andere Version als die zurückgelegte darf wieder mit.
    let mut other = without(&["yota"]);
    other.without[0].to = vec!["1.0.9".into()];
    assert_eq!(names(&build(other).unwrap().steps), NAMES);
    // Es bleibt kein Branch liegen und der Ordner, wie er war.
    assert_eq!(repo.branches().unwrap().len(), 1);
    assert!(repo.status().unwrap().is_empty());

    let there = || git_in(&server, &["rev-parse", branch]);
    // Auf dem Zweig steht schon etwas anderes: Es bleibt.
    let start = &whole.made.start;
    assert!(
        repo.replace_remote_branch("origin", branch, start, &part.sha, None)
            .is_err()
    );
    assert_eq!(there(), first);
    assert!(
        repo.replace_remote_branch("origin", branch, "", &part.sha, None)
            .is_err()
    );
    repo.replace_remote_branch("origin", branch, &first, &part.sha, None)
        .unwrap();
    assert_eq!(there(), part.sha);
    // Eine Kennung vom Dienst ist nie ein Schalter für Git.
    let order = Order {
        start: "--orphan".into(),
        as_of: 0,
        scope: Scope::default(),
    };
    assert!(rebuild_proposal(&root, &order, &home.join("wt3"), &FakeCargo, &inspector()).is_err());
}
