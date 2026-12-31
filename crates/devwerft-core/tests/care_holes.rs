//! Lücken in Paketen ohne Agenten schließen (ADR-0114).

#[path = "common/registry.rs"]
mod registry;

use std::cell::RefCell;
use std::fs;
use std::path::Path;

use devwerft_core::care::{Cooldown, DirRunner, Inspector, close_holes};
use devwerft_core::ecc::{CommandOutput, RunError};
use registry::{Registry, now};
use serde_json::{Value, json};

/// npm, das genau die Version einspielt, die das Manifest nennt. Mitgezogenes
/// steht in `pulled` und steigt nur mit `npm update`.
#[derive(Default)]
struct Npm {
    calls: RefCell<Vec<String>>,
    /// Zusammen mit diesem Paket löst npm nichts auf.
    refuses: Option<(&'static str, &'static str)>,
}

fn read(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

impl DirRunner for Npm {
    fn run_in(&self, dir: &Path, program: &str, args: &[&str]) -> Result<CommandOutput, RunError> {
        assert_eq!(program, "npm");
        self.calls.borrow_mut().push(args[0].into());
        let done = |success: bool, stdout: &str| {
            Ok(CommandOutput {
                success,
                stdout: stdout.into(),
                stderr: if success { "" } else { "npm error ERESOLVE" }.into(),
            })
        };
        let manifest = read(&dir.join("package.json"));
        let mut lock = read(&dir.join("package-lock.json"));
        let wants = manifest["devDependencies"].as_object().unwrap();
        match args[0] {
            "install" => {
                if let Some((name, version)) = self.refuses
                    && wants.get(name).is_some_and(|v| v == version)
                {
                    return done(false, "");
                }
                for (name, range) in wants {
                    let version = range.as_str().unwrap().trim_start_matches('^');
                    lock["packages"][format!("node_modules/{name}")] = json!({"version": version});
                }
            }
            "update" => {
                if let Some(pulled) = lock["packages"].get_mut("node_modules/mitgezogen") {
                    *pulled = json!({"version": "1.0.1"});
                }
            }
            _ => return done(true, "{}"),
        }
        fs::write(dir.join("package-lock.json"), lock.to_string()).unwrap();
        done(true, "")
    }
}

fn project(direct: &[(&str, &str)], pulled: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut wants = serde_json::Map::new();
    let mut packages = serde_json::Map::new();
    for (name, version) in direct {
        wants.insert(name.to_string(), json!(format!("^{version}")));
    }
    for (name, version) in direct.iter().chain(pulled) {
        packages.insert(format!("node_modules/{name}"), json!({"version": version}));
    }
    let write = |file: &str, value: Value| {
        fs::write(dir.path().join(file), value.to_string()).unwrap();
    };
    write("package.json", json!({"devDependencies": wants}));
    write(
        "package-lock.json",
        json!({"lockfileVersion": 3, "packages": packages}),
    );
    dir
}

fn close(dir: &Path, npm: &Npm, registry: &Registry) {
    let inspector = Inspector::new(registry, Cooldown::default(), now());
    close_holes(dir, npm, &inspector).unwrap();
}

fn wanted(dir: &Path, name: &str) -> String {
    let manifest = read(&dir.join("package.json"));
    manifest["devDependencies"][name].as_str().unwrap().into()
}

#[test]
fn geschwister_steigen_gemeinsam_andere_bleiben() {
    let old = [("2.1.9", 9000), ("4.1.11", 900)];
    let registry = Registry::default()
        .package("npm", "vitest", &old)
        .package("npm", "@vitest/coverage-v8", &old)
        .package("npm", "@vitest/mocker", &old)
        .package("npm", "zufall", &old)
        // Die Lücke steckt nur im mitgezogenen Paket.
        .hole("GHSA-1", "@vitest/mocker", &["2.1.9"], Some("4.1.11"));
    let dir = project(
        &[
            ("vitest", "2.1.9"),
            ("@vitest/coverage-v8", "2.1.9"),
            ("zufall", "2.1.9"),
        ],
        &[("@vitest/mocker", "2.1.9")],
    );
    close(dir.path(), &Npm::default(), &registry);
    assert_eq!(wanted(dir.path(), "vitest"), "^4.1.11");
    assert_eq!(wanted(dir.path(), "@vitest/coverage-v8"), "^4.1.11");
    assert_eq!(wanted(dir.path(), "zufall"), "^2.1.9");
}

#[test]
fn ein_unpassendes_paket_haelt_die_anderen_nicht_auf() {
    let list = [("1.0.0", 9000), ("2.0.0", 900), ("3.0.0", 800)];
    let registry = Registry::default()
        .package("npm", "gut", &list)
        .package("npm", "sperrig", &list)
        .hole("GHSA-1", "gut", &["1.0.0"], Some("2.0.0"))
        // Zwei Lücken: Erst die höhere Version schließt beide.
        .hole("GHSA-2", "gut", &["1.0.0"], Some("3.0.0"))
        .hole("GHSA-3", "sperrig", &["1.0.0"], Some("2.0.0"));
    let dir = project(&[("gut", "1.0.0"), ("sperrig", "1.0.0")], &[]);
    let npm = Npm {
        refuses: Some(("sperrig", "^2.0.0")),
        ..Npm::default()
    };
    close(dir.path(), &npm, &registry);
    assert_eq!(wanted(dir.path(), "gut"), "^3.0.0");
    assert_eq!(wanted(dir.path(), "sperrig"), "^1.0.0");
}

#[test]
fn mitgezogenes_steigt_im_erlaubten_bereich() {
    let registry = Registry::default()
        .package("npm", "direkt", &[("1.0.0", 9000)])
        .package("npm", "mitgezogen", &[("1.0.0", 9000), ("1.0.1", 900)])
        .hole("GHSA-1", "mitgezogen", &["1.0.0"], Some("1.0.1"));
    let dir = project(&[("direkt", "1.0.0")], &[("mitgezogen", "1.0.0")]);
    close(dir.path(), &Npm::default(), &registry);
    let lock = read(&dir.path().join("package-lock.json"));
    assert_eq!(
        lock["packages"]["node_modules/mitgezogen"]["version"],
        "1.0.1"
    );
    assert_eq!(wanted(dir.path(), "direkt"), "^1.0.0");
}

#[test]
fn ohne_luecken_laeuft_kein_werkzeug() {
    let registry = Registry::default().package("npm", "gut", &[("1.0.0", 9000)]);
    let dir = project(&[("gut", "1.0.0")], &[]);
    let npm = Npm::default();
    close(dir.path(), &npm, &registry);
    assert!(npm.calls.borrow().is_empty());
}
