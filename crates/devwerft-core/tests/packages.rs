//! Neue Pakete prüfen und die Wartefrist einhalten (ADR-0052), mit
//! nachgebauten Verzeichnissen und Paketwerkzeugen.

#[path = "common/registry.rs"]
mod registry;

use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use devwerft_core::care::{
    Cooldown, DepsError, DirRunner, Ecosystem, Held, HoldReason, Inspector, LockedPackage,
    PackageGate, Project, UpdateOutcome, check_outdated, detect_projects, update_all,
};
use devwerft_core::ecc::{CommandOutput, RunError};
use devwerft_core::flow::{Check, CheckKind, CheckOutcome, Checker, FlowError, SystemChecker};
use devwerft_core::git::Repo;
use devwerft_core::journey::{ReadyChecker, Trouble};
use registry::{Registry, now};
use tempfile::TempDir;

const HOUR: i64 = 1;
const DAY: i64 = 24;
const OLD: i64 = 400 * DAY;

fn inspector(registry: &Registry) -> Inspector<'_> {
    Inspector::new(registry, Cooldown::default(), now())
}

fn package(ecosystem: &str, name: &str, version: &str) -> LockedPackage {
    LockedPackage {
        ecosystem: ecosystem.into(),
        name: name.into(),
        version: version.into(),
        file: "lock".into(),
    }
}

fn judge(registry: &Registry, new: &[LockedPackage], old: &[LockedPackage]) -> Vec<Held> {
    inspector(registry).judge(new, old).unwrap()
}

#[test]
fn erfundene_und_frische_pakete_werden_in_allen_welten_angehalten() {
    for ecosystem in ["npm", "crates.io", "PyPI", "Go", "Packagist", "RubyGems"] {
        let name = "firma/paket";
        let name = if ecosystem == "crates.io" {
            "paket"
        } else {
            name
        };
        let registry =
            Registry::default().package(ecosystem, name, &[("1.0.0", OLD), ("1.1.0", HOUR)]);
        let held = judge(
            &registry,
            &[
                package(ecosystem, name, "1.0.0"),
                package(ecosystem, name, "1.1.0"),
                package(ecosystem, name, "9.9.9"),
                package(ecosystem, "erfunden", "1.0.0"),
            ],
            &[],
        );
        let find = |name: &str, version: &str| {
            held.iter()
                .find(|h| h.name == name && h.version == version)
                .unwrap_or_else(|| panic!("{ecosystem}: {name} {version} fehlt in {held:?}"))
        };
        assert_eq!(held.len(), 3, "{ecosystem}: {held:?}");
        assert_eq!(find("erfunden", "1.0.0").reason, HoldReason::UnknownPackage);
        assert_eq!(find(name, "9.9.9").reason, HoldReason::UnknownVersion);
        let young = find(name, "1.1.0");
        assert!(matches!(young.reason, HoldReason::TooYoung { .. }));
        assert_eq!(young.instead.as_deref(), Some("1.0.0"));
        assert!(young.explain().contains("Wartefrist bis 26.12.2026"));
        assert!(young.brief().contains("Version 1.0.0 is fine"));
    }
}

#[test]
fn schadsoftware_wird_auch_ohne_wartefrist_angehalten() {
    let registry = Registry::default()
        .package("npm", "boese", &[("1.0.0", OLD)])
        .package("npm", "jung", &[("1.0.0", HOUR)])
        .hole("MAL-2026-1", "boese", &["1.0.0"], None);
    let held = Inspector::new(&registry, Cooldown { days: 0 }, now())
        .judge(
            &[
                package("npm", "boese", "1.0.0"),
                package("npm", "jung", "1.0.0"),
            ],
            &[],
        )
        .unwrap();
    assert_eq!(held.len(), 1);
    assert!(held[0].explain().contains("MAL-2026-1"));
}

#[test]
fn sicherheitskorrektur_wartet_nicht() {
    let registry = Registry::default()
        .package(
            "npm",
            "kern",
            &[("1.0.0", OLD), ("1.0.1", 5 * HOUR), ("1.0.2", HOUR)],
        )
        .package("npm", "@kern/linux", &[("1.0.1", 5 * HOUR)])
        .package("npm", "fremd", &[("1.0.1", 5 * HOUR), ("7.0.0", HOUR)])
        .hole("GHSA-1", "kern", &["1.0.0"], Some("1.0.1"));
    let old = [package("npm", "kern", "1.0.0")];
    // Samt dem Teil, der unter derselben Nummer dazugehört.
    let fix = [
        package("npm", "kern", "1.0.1"),
        package("npm", "@kern/linux", "1.0.1"),
    ];
    assert!(judge(&registry, &fix, &old).is_empty());
    // Noch Neueres schließt die Lücke auch, ist aber nicht die Korrektur.
    let newer = judge(&registry, &[package("npm", "kern", "1.0.2")], &old);
    assert_eq!(newer[0].instead.as_deref(), Some("1.0.1"));
    // Ohne die Lücke im alten Stand gibt es keine Ausnahme.
    assert_eq!(judge(&registry, &fix[..1], &[]).len(), 1);
    assert_eq!(
        judge(&registry, &[package("npm", "fremd", "7.0.0")], &old).len(),
        1
    );
}

#[test]
fn reife_korrektur_geht_vor_junge() {
    let registry = Registry::default()
        .package(
            "npm",
            "kern",
            &[("1.0.0", OLD), ("1.0.1", HOUR), ("1.0.2", 10 * DAY)],
        )
        .hole("GHSA-1", "kern", &["1.0.0"], Some("1.0.1"));
    let old = [package("npm", "kern", "1.0.0")];
    assert_eq!(
        judge(&registry, &[package("npm", "kern", "1.0.1")], &old).len(),
        1
    );
}

#[test]
fn geschwister_ausnahme_gilt_nicht_fuer_fremde_pakete() {
    let registry = Registry::default()
        .package("npm", "kern", &[("1.0.0", OLD), ("1.0.1", 5 * HOUR)])
        .package("npm", "@kern/linux", &[("1.0.1", 5 * HOUR)])
        .package("npm", "@kern-evil/linux", &[("1.0.1", 5 * HOUR)])
        .package("npm", "fremd", &[("1.0.1", 5 * HOUR)])
        .hole("GHSA-1", "kern", &["1.0.0"], Some("1.0.1"));
    let old = [package("npm", "kern", "1.0.0")];
    let held = judge(
        &registry,
        &[
            package("npm", "kern", "1.0.1"),
            package("npm", "@kern/linux", "1.0.1"),
            package("npm", "@kern-evil/linux", "1.0.1"),
            package("npm", "fremd", "1.0.1"),
        ],
        &old,
    );
    let names: Vec<&str> = held.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["@kern-evil/linux", "fremd"]);

    // Gibt es eine reife Korrektur, darf auch das Geschwisterpaket nicht vorab durchrutschen.
    let matured = Registry::default()
        .package(
            "npm",
            "kern",
            &[("1.0.0", OLD), ("1.0.1", HOUR), ("1.0.2", 10 * DAY)],
        )
        .package("npm", "@kern/linux", &[("1.0.1", HOUR)])
        .hole("GHSA-1", "kern", &["1.0.0"], Some("1.0.1"));
    let held = judge(
        &matured,
        &[
            package("npm", "kern", "1.0.1"),
            package("npm", "@kern/linux", "1.0.1"),
        ],
        &old,
    );
    let names: Vec<&str> = held.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["@kern/linux", "kern"]);
}

#[test]
fn eigene_registry_gilt_nur_fuer_scope_und_nie_bei_fehlern() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join(".npmrc"),
        "@firma:registry=https://npm.example.org\n",
    )
    .unwrap();

    let registry = Registry::default();
    let scoped = inspector(&registry).with_registries_of(dir.path());
    let held = scoped
        .judge(
            &[
                package("npm", "@firma/intern", "1.0.0"),
                package("npm", "@firmab/evil", "1.0.0"),
                package("npm", "@fremd/paket", "1.0.0"),
                package("npm", "erfunden", "1.0.0"),
            ],
            &[],
        )
        .unwrap();
    let names: Vec<&str> = held.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, ["@firmab/evil", "@fremd/paket", "erfunden"]);
    assert!(held.iter().all(|h| h.reason == HoldReason::UnknownPackage));

    // Netz-/Serverfehler dürfen niemals zu Mature degradiert werden.
    let offline = Registry {
        offline: true,
        ..Registry::default()
    };
    let scoped_offline = inspector(&offline).with_registries_of(dir.path());
    assert!(
        scoped_offline
            .judge(&[package("npm", "@firma/intern", "1.0.0")], &[])
            .is_err()
    );

    // Auch bei ungescopter privater Registry bleiben Fehler fail-closed.
    let global_dir = TempDir::new().unwrap();
    fs::write(
        global_dir.path().join(".npmrc"),
        "registry=https://npm.example.org\n",
    )
    .unwrap();
    let global_online = inspector(&registry).with_registries_of(global_dir.path());
    assert!(
        global_online
            .judge(&[package("npm", "intern-paket", "1.0.0")], &[])
            .unwrap()
            .is_empty()
    );
    let global_offline = inspector(&offline).with_registries_of(global_dir.path());
    assert!(
        global_offline
            .judge(&[package("npm", "intern-paket", "1.0.0")], &[])
            .is_err()
    );
}

#[test]
fn untergeschobene_adressen_werden_nicht_abgefragt() {
    let registry = Registry::default();
    let held = judge(
        &registry,
        &[package("npm", "../../boese?x=1", "1.0.0")],
        &[],
    );
    assert_eq!(held[0].reason, HoldReason::UnknownPackage);
    assert!(registry.requests.lock().unwrap().is_empty());
}

// --- Pflege -----------------------------------------------------------------

type Action = dyn Fn(&Path, &str, &[&str]) -> bool;

/// Spielt ein Paketwerkzeug und merkt sich die Aufrufe.
#[derive(Clone)]
struct Tool {
    action: Rc<Action>,
    calls: Rc<RefCell<Vec<String>>>,
}

impl Tool {
    fn new(action: impl Fn(&Path, &str, &[&str]) -> bool + 'static) -> Self {
        Self {
            action: Rc::new(action),
            calls: Rc::default(),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl DirRunner for Tool {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        Ok(CommandOutput {
            success: (self.action)(dir, program, args),
            stdout: String::new(),
            stderr: "gescheitert".into(),
        })
    }
}

fn cargo_lock(dir: &Path, list: &[(&str, &str)]) {
    let mut text = "version = 4\n".to_string();
    for (name, version) in list {
        text.push_str(&format!(
            "\n[[package]]\nname = \"{name}\"\nversion = \"{version}\"\n\
             source = \"registry+https://github.com/rust-lang/crates.io-index\"\n"
        ));
    }
    fs::write(dir.join("Cargo.lock"), text).unwrap();
}

fn npm_lock(dir: &Path, list: &[(&str, &str)]) {
    let packages: serde_json::Map<String, serde_json::Value> = list
        .iter()
        .map(|(n, v)| {
            (
                format!("node_modules/{n}"),
                serde_json::json!({"version": v}),
            )
        })
        .collect();
    let lock = serde_json::json!({"lockfileVersion": 3, "packages": packages});
    fs::write(dir.join("package-lock.json"), lock.to_string()).unwrap();
}

fn repo(write: impl Fn(&Path)) -> (TempDir, Repo) {
    let dir = TempDir::new().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    repo.set_identity("Test", "t@example.org").unwrap();
    write(dir.path());
    let files: Vec<String> = repo.status().unwrap().into_iter().map(|c| c.path).collect();
    repo.stage(&files.iter().map(String::as_str).collect::<Vec<_>>())
        .unwrap();
    repo.commit("chore: Start").unwrap();
    (dir, repo)
}

fn update(
    dir: &TempDir,
    repo: &Repo,
    tool: &Tool,
    registry: &Registry,
) -> Result<UpdateOutcome, DepsError> {
    update_all(
        repo,
        &detect_projects(dir.path()),
        "pflege/x",
        tool,
        &inspector(registry),
    )
}

fn cargo_project(dir: &Path, lock: &[(&str, &str)]) {
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    cargo_lock(dir, lock);
}

/// `cargo update` holt immer das Neueste, `--precise` genau eine Version.
fn cargo(newest: &'static [(&'static str, &'static str)]) -> Tool {
    Tool::new(move |dir, program, args| {
        assert_eq!(program, "cargo");
        match args {
            ["update"] => cargo_lock(dir, newest),
            ["update", spec, "--precise", version] => {
                let (name, current) = spec.split_once('@').unwrap();
                let text = fs::read_to_string(dir.join("Cargo.lock")).unwrap();
                fs::write(
                    dir.join("Cargo.lock"),
                    text.replace(
                        &format!("name = \"{name}\"\nversion = \"{current}\""),
                        &format!("name = \"{name}\"\nversion = \"{version}\""),
                    ),
                )
                .unwrap();
            }
            _ => return false,
        }
        true
    })
}

#[test]
fn cargo_nimmt_die_neueste_reife_version() {
    let registry = Registry::default()
        .package(
            "crates.io",
            "serde",
            &[("1.0.0", OLD), ("1.0.5", 10 * DAY), ("1.0.6", HOUR)],
        )
        .package("crates.io", "neu", &[("0.1.0", OLD)]);
    let (dir, repo) = repo(|d| cargo_project(d, &[("serde", "1.0.0")]));
    let tool = cargo(&[("serde", "1.0.6"), ("neu", "0.1.0")]);

    let outcome = update(&dir, &repo, &tool, &registry).unwrap();

    assert_eq!(outcome.files, ["Cargo.lock"]);
    let lock = fs::read_to_string(dir.path().join("Cargo.lock")).unwrap();
    assert!(lock.contains("1.0.5") && !lock.contains("1.0.6"), "{lock}");
    assert_eq!(
        tool.calls(),
        ["cargo update", "cargo update serde@1.0.6 --precise 1.0.5"]
    );
}

#[test]
fn cargo_uebernimmt_eine_sicherheitskorrektur_sofort() {
    let registry = Registry::default()
        .package(
            "crates.io",
            "serde",
            &[("1.0.0", OLD), ("1.0.1", 5 * HOUR), ("1.0.2", HOUR)],
        )
        .hole("RUSTSEC-1", "serde", &["1.0.0"], Some("1.0.1"));
    let (dir, repo) = repo(|d| cargo_project(d, &[("serde", "1.0.0")]));

    update(&dir, &repo, &cargo(&[("serde", "1.0.2")]), &registry).unwrap();

    let lock = fs::read_to_string(dir.path().join("Cargo.lock")).unwrap();
    assert!(lock.contains("1.0.1"), "{lock}");
}

#[test]
fn nur_zu_junges_laesst_alles_beim_alten_und_sagt_warum() {
    let registry =
        Registry::default().package("crates.io", "a", &[("1.0.0", OLD), ("1.0.1", HOUR)]);
    let (dir, repo) = repo(|d| cargo_project(d, &[("a", "1.0.0")]));
    // Das Werkzeug kann nicht zurück, etwa weil ein anderes Paket es verlangt.
    let tool = Tool::new(|dir, _, args| {
        if args == ["update"] {
            cargo_lock(dir, &[("a", "1.0.1")]);
        }
        args.len() < 3
    });

    let err = update(&dir, &repo, &tool, &registry).unwrap_err();

    assert!(
        matches!(&err, DepsError::Waiting(held) if held.len() == 1),
        "{err}"
    );
    assert!(err.to_string().contains("„a 1.0.1“ ist zu neu"), "{err}");
    let lock = fs::read_to_string(dir.path().join("Cargo.lock")).unwrap();
    assert!(lock.contains("1.0.0"), "{lock}");
    assert!(repo.status().unwrap().is_empty());
}

#[test]
fn ohne_verzeichnis_bleibt_alles_wie_es_ist() {
    let registry = Registry {
        offline: true,
        ..Registry::default()
    };
    let (dir, repo) = repo(|d| cargo_project(d, &[("a", "1.0.0")]));
    let err = update(&dir, &repo, &cargo(&[("a", "1.0.1")]), &registry).unwrap_err();
    assert!(matches!(err, DepsError::Registry(_)));
    assert!(repo.status().unwrap().is_empty());
}

fn node_project(dir: &Path, manifest: &str, lock: &[(&str, &str)]) {
    fs::write(dir.join("package.json"), manifest).unwrap();
    npm_lock(dir, lock);
}

const MANIFEST: &str = r#"{"scripts":{"test":"x"},"dependencies":{"a":"^1.0.0","b":"^1.0.0"}}"#;

#[test]
fn npm_bekommt_die_frist_und_nie_installationsskripte() {
    let registry = Registry::default()
        .package("npm", "a", &[("1.0.0", OLD), ("1.0.5", 9 * DAY)])
        .package("npm", "b", &[("1.0.0", OLD), ("1.0.1", 5 * HOUR)])
        .hole("GHSA-1", "b", &["1.0.0"], Some("1.0.1"));
    let (dir, repo) = repo(|d| node_project(d, MANIFEST, &[("a", "1.0.0"), ("b", "1.0.0")]));
    let tool = Tool::new(|dir, _, args| {
        if args[1] == "b" {
            npm_lock(dir, &[("a", "1.0.5"), ("b", "1.0.1")]);
        } else {
            npm_lock(dir, &[("a", "1.0.5"), ("b", "1.0.0")]);
        }
        true
    });

    let outcome = update(&dir, &repo, &tool, &registry).unwrap();

    assert!(outcome.held.is_empty());
    assert_eq!(
        tool.calls(),
        [
            "npm update --package-lock-only --ignore-scripts --before=2026-12-20T12:00:00Z",
            // Die Korrektur erschien um 7 Uhr, Neueres bleibt draußen.
            "npm update b --package-lock-only --ignore-scripts --before=2026-12-23T07:00:01Z",
        ]
    );
    let lock = fs::read_to_string(dir.path().join("package-lock.json")).unwrap();
    assert!(lock.contains("1.0.5") && lock.contains("1.0.1"), "{lock}");
}

#[test]
fn frische_korrektur_wird_nicht_wieder_zurueckgenommen() {
    let registry = Registry::default()
        .package("npm", "a", &[("1.0.0", OLD), ("1.0.5", 9 * DAY)])
        .package("npm", "b", &[("1.0.0", OLD), ("1.0.1", 5 * HOUR)]);
    let (dir, repo) = repo(|d| node_project(d, MANIFEST, &[("a", "1.0.0"), ("b", "1.0.1")]));
    // npm setzt bei `update` auch schon Eingespieltes auf den Stand der Frist.
    let tool = Tool::new(|dir, _, args| {
        match args[..2] {
            ["update", "a"] => npm_lock(dir, &[("a", "1.0.5"), ("b", "1.0.1")]),
            ["update", _] => npm_lock(dir, &[("a", "1.0.5"), ("b", "1.0.0")]),
            _ => {}
        }
        true
    });
    // `npm outdated` meldet hier nichts, also bleibt alles beim Alten.
    let err = update(&dir, &repo, &tool, &registry).unwrap_err();
    assert!(matches!(err, DepsError::NothingToUpdate));
    let lock = fs::read_to_string(dir.path().join("package-lock.json")).unwrap();
    assert!(lock.contains("1.0.1"), "{lock}");
}

#[test]
fn go_holt_nur_reife_module() {
    let registry = Registry::default()
        .package(
            "Go",
            "example.org/a",
            &[("1.0.0", OLD), ("1.1.0", 9 * DAY), ("1.2.0", HOUR)],
        )
        .package("Go", "example.org/b", &[("1.0.0", OLD), ("1.0.1", HOUR)]);
    let go_mod = |dir: &Path, a: &str| {
        fs::write(
            dir.join("go.mod"),
            format!("module x\n\nrequire example.org/a v{a}\nrequire example.org/b v1.0.0\n"),
        )
        .unwrap();
    };
    let (dir, repo) = repo(|d| go_mod(d, "1.0.0"));
    #[derive(Clone)]
    struct Go(Tool);
    impl DirRunner for Go {
        fn run_in(&self, dir: &Path, p: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
            let mut out = self.0.run_in(dir, p, args)?;
            if args[0] == "list" {
                out.stdout = ["a", "b"]
                    .iter()
                    .zip(["v1.2.0", "v1.0.1"])
                    .map(|(n, v)| {
                        format!(
                            r#"{{"Path":"example.org/{n}","Version":"v1.0.0","Update":{{"Version":"{v}"}}}}"#
                        )
                    })
                    .collect();
                out.stderr.clear();
            }
            Ok(out)
        }
    }
    let tool = Go(Tool::new(move |dir, _, args| {
        if args[0] == "get" {
            go_mod(dir, "1.1.0");
        }
        true
    }));
    let outcome = update_all(
        &repo,
        &detect_projects(dir.path()),
        "pflege/x",
        &tool,
        &inspector(&registry),
    )
    .unwrap();
    assert_eq!(
        tool.0.calls()[1..],
        ["go get -- example.org/a@v1.1.0", "go mod tidy"]
    );
    assert_eq!(outcome.held.len(), 1);
    assert_eq!(outcome.held[0].name, "example.org/b");
}

#[test]
fn uebersicht_nennt_wartende_und_sofortige_versionen() {
    struct Outdated;
    impl DirRunner for Outdated {
        fn run_in(&self, _: &Path, _: &str, _: &[&str]) -> Result<CommandOutput, RunError> {
            Ok(CommandOutput {
                success: false,
                stdout: r#"{"jung":{"wanted":"1.0.1","latest":"1.0.1"},
                    "zwischen":{"current":"1.0.0","wanted":"1.0.9","latest":"1.0.9"},
                    "luecke":{"current":"1.0.0","wanted":"1.0.1","latest":"2.0.0"}}"#
                    .into(),
                stderr: String::new(),
            })
        }
    }
    let registry = Registry::default()
        .package("npm", "jung", &[("1.0.0", OLD), ("1.0.1", DAY)])
        .package(
            "npm",
            "zwischen",
            &[("1.0.0", OLD), ("1.0.8", 9 * DAY), ("1.0.9", HOUR)],
        )
        .package("npm", "luecke", &[("1.0.0", OLD), ("1.0.1", HOUR)])
        .hole("GHSA-1", "luecke", &["1.0.0"], Some("1.0.1"));
    let dir = TempDir::new().unwrap();
    npm_lock(
        dir.path(),
        &[
            ("jung", "1.0.0"),
            ("zwischen", "1.0.0"),
            ("luecke", "1.0.0"),
        ],
    );
    let project = Project {
        ecosystem: Ecosystem::Npm,
        dir: String::new(),
    };
    let list = check_outdated(dir.path(), &project, &Outdated, &inspector(&registry)).unwrap();
    let find = |name: &str| list.iter().find(|o| o.name == name).unwrap();

    assert_eq!(find("jung").current, "1.0.0");
    assert_eq!(find("jung").ready_on.unwrap().to_string(), "2026-12-25");
    assert!(!find("jung").ready());
    assert_eq!(find("zwischen").target, "1.0.8");
    assert!(find("zwischen").ready() && !find("zwischen").security);
    assert!(find("luecke").ready() && find("luecke").security);
}

// --- Schranke im Ablauf -----------------------------------------------------

fn guarded<'a>(root: &Path, tool: &Tool, registry: &'a Registry) -> SystemChecker<'a, Tool> {
    SystemChecker::new(root, tool.clone())
        .guarded(PackageGate::with_inspector(root, inspector(registry)))
}

#[test]
fn erfundenes_und_frisches_paket_haelt_die_pruefungen_an() {
    let registry = Registry::default()
        .package("npm", "a", &[("1.0.0", OLD)])
        .package("npm", "frisch", &[("0.0.1", HOUR)]);
    let dir = TempDir::new().unwrap();
    node_project(
        dir.path(),
        r#"{"dependencies":{"a":"1"}}"#,
        &[("a", "1.0.0")],
    );
    let tool = Tool::new(|_, _, _| true);
    let checker = guarded(dir.path(), &tool, &registry);
    assert_eq!(checker.gate().unwrap(), None);
    assert!(registry.requests.lock().unwrap().is_empty());

    fs::write(
        dir.path().join("package.json"),
        r#"{"dependencies":{"a":"1","erfunden-xyz":"^1.0.0","frisch":"^0.0.1"}}"#,
    )
    .unwrap();
    let result = checker.gate().unwrap().unwrap();
    assert_eq!(result.outcome, CheckOutcome::Failed);
    assert!(
        result
            .name
            .contains("„erfunden-xyz“ gibt es im Verzeichnis npm nicht")
    );
    assert!(result.name.contains("„frisch“ ist zu neu"));
    assert!(result.output.contains("does not exist"));
    assert!(tool.calls().is_empty());
}

#[test]
fn reifes_paket_kommt_durch_und_wird_nur_einmal_geprueft() {
    let registry = Registry::default().package("PyPI", "flask", &[("3.0.0", OLD)]);
    let dir = TempDir::new().unwrap();
    let checker = guarded(dir.path(), &Tool::new(|_, _, _| true), &registry);
    fs::write(dir.path().join("requirements.txt"), "Flask>=3\n").unwrap();
    assert_eq!(
        checker.gate().unwrap().unwrap().outcome,
        CheckOutcome::Passed
    );
    let asked = registry.requests.lock().unwrap().len();
    assert_eq!(checker.gate().unwrap(), None);
    assert_eq!(registry.requests.lock().unwrap().len(), asked);
}

#[test]
fn cargo_loest_vor_dem_bauen_auf_und_tauscht_mitgezogenes() {
    let registry = Registry::default()
        .package("crates.io", "gewollt", &[("1.0.0", OLD)])
        .package("crates.io", "tief", &[("2.0.0", OLD), ("2.0.1", HOUR)]);
    let dir = TempDir::new().unwrap();
    cargo_project(dir.path(), &[]);
    let tool = Tool::new(|dir, _, args| {
        match args {
            ["update", "--workspace"] => {
                cargo_lock(dir, &[("gewollt", "1.0.0"), ("tief", "2.0.1")])
            }
            ["update", "tief@2.0.1", "--precise", "2.0.0"] => {
                cargo_lock(dir, &[("gewollt", "1.0.0"), ("tief", "2.0.0")]);
            }
            _ => return false,
        }
        true
    });
    let checker = guarded(dir.path(), &tool, &registry);
    fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"x\"\n[dependencies]\ngewollt = \"1\"\n",
    )
    .unwrap();
    assert_eq!(
        checker.gate().unwrap().unwrap().outcome,
        CheckOutcome::Passed
    );
    let lock = fs::read_to_string(dir.path().join("Cargo.lock")).unwrap();
    assert!(!lock.contains("2.0.1"), "{lock}");
}

#[test]
fn ohne_verzeichnis_haelt_der_ablauf_an_und_mein_produkt_wartet() {
    let registry = Registry {
        offline: true,
        ..Registry::default()
    };
    let dir = TempDir::new().unwrap();
    let checker = guarded(dir.path(), &Tool::new(|_, _, _| true), &registry);
    fs::write(dir.path().join("requirements.txt"), "flask\n").unwrap();
    let err = checker.gate().unwrap_err();
    assert!(matches!(err, FlowError::Agent(_)));
    assert!(matches!(Trouble::from(err), Trouble::Network(_)));
}

#[test]
fn mein_produkt_installiert_erst_nach_der_namenspruefung_und_mit_frist() {
    let registry = Registry::default().package("npm", "a", &[("1.0.0", OLD), ("1.0.1", HOUR)]);
    let dir = TempDir::new().unwrap();
    node_project(dir.path(), r#"{"scripts":{"test":"x"}}"#, &[]);
    let tool = Tool::new(|dir, _, args| {
        if args[0] == "install" {
            fs::create_dir_all(dir.join("node_modules")).unwrap();
            npm_lock(dir, &[("a", "1.0.0")]);
        }
        true
    });
    let gate = PackageGate::with_inspector(dir.path(), inspector(&registry));
    let checker = ReadyChecker::new(dir.path(), tool.clone()).guarded(Some(gate));

    let manifest = |name: &str| {
        let text = format!(r#"{{"scripts":{{"test":"x"}},"dependencies":{{"{name}":"^1.0.0"}}}}"#);
        fs::write(dir.path().join("package.json"), text).unwrap();
    };
    manifest("erfunden");
    assert!(checker.gate().unwrap().unwrap().failed());
    assert!(tool.calls().is_empty());

    manifest("a");
    assert!(!checker.gate().unwrap().unwrap().failed());
    checker.run(&Check {
        name: "Tests".into(),
        kind: CheckKind::Test,
        dir: dir.path().into(),
        program: "npm".into(),
        args: vec!["run".into(), "test".into()],
    });
    assert_eq!(
        tool.calls(),
        ["npm install --before=2026-12-20T12:00:00Z", "npm run test"]
    );

    // Mit der nächsten Aufgabe zählt der jetzige Stand als bekannt.
    checker.begin();
    assert_eq!(checker.gate().unwrap(), None);
}

fn pnpm_lock(dir: &Path, list: &[(&str, &str)]) {
    let mut text = String::from("lockfileVersion: '9.0'\n\npackages:\n\n");
    for (name, version) in list {
        text += &format!("  {name}@{version}:\n    resolution: {{integrity: sha512-x}}\n\n");
    }
    fs::write(dir.join("pnpm-lock.yaml"), text).unwrap();
}

#[test]
fn pnpm_laesst_schon_eingespieltes_junges_stehen() {
    let registry = Registry::default()
        .package("npm", "a", &[("1.0.0", OLD), ("1.0.5", 9 * DAY)])
        .package("npm", "b", &[("1.0.0", OLD), ("1.0.1", 5 * HOUR)]);
    let (dir, repo) = repo(|d| {
        fs::write(d.join("package.json"), MANIFEST).unwrap();
        pnpm_lock(d, &[("a", "1.0.0"), ("b", "1.0.1")]);
    });
    let tool = Tool::new(|dir, _, args| {
        let keeps = args.contains(&"--config.minimumReleaseAgeExclude=b@1.0.1");
        if keeps {
            pnpm_lock(dir, &[("a", "1.0.5"), ("b", "1.0.1")]);
        } else {
            // Ohne Ausnahme fällt es auf den Stand der Frist zurück.
            pnpm_lock(dir, &[("a", "1.0.5"), ("b", "1.0.0")]);
        }
        true
    });

    update(&dir, &repo, &tool, &registry).unwrap();

    let lock = fs::read_to_string(dir.path().join("pnpm-lock.yaml")).unwrap();
    assert!(
        lock.contains("a@1.0.5") && lock.contains("b@1.0.1"),
        "{lock}"
    );
}

/// Meldet beim Aktualisieren aller Pakete, dass der Bereich nur zu Junges
/// zulässt, wie es npm 10 tut.
struct StrictNpm;

impl DirRunner for StrictNpm {
    fn run_in(&self, dir: &Path, _: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        let (success, stdout, stderr) = match args {
            ["outdated", ..] => (
                false,
                r#"{"a": {"current": "1.0.0", "wanted": "1.0.5", "latest": "1.0.5"}}"#,
                "",
            ),
            ["update", "a", ..] => {
                npm_lock(dir, &[("a", "1.0.5"), ("b", "1.0.1")]);
                (true, "", "")
            }
            _ => (
                false,
                "",
                "npm error code ETARGET\nnpm error notarget No matching version found for b@^1.0.1\nnpm error A complete log\n",
            ),
        };
        Ok(CommandOutput {
            success,
            stdout: stdout.into(),
            stderr: stderr.into(),
        })
    }
}

#[test]
fn von_hand_geholtes_junges_haelt_die_anderen_nicht_auf() {
    let registry = Registry::default()
        .package("npm", "a", &[("1.0.0", OLD), ("1.0.5", 9 * DAY)])
        .package("npm", "b", &[("1.0.1", 5 * HOUR)]);
    let (dir, repo) = repo(|d| node_project(d, MANIFEST, &[("a", "1.0.0"), ("b", "1.0.1")]));
    update_all(
        &repo,
        &detect_projects(dir.path()),
        "pflege/x",
        &StrictNpm,
        &inspector(&registry),
    )
    .unwrap();
    let lock = fs::read_to_string(dir.path().join("package-lock.json")).unwrap();
    assert!(lock.contains("1.0.5") && lock.contains("1.0.1"), "{lock}");
}
