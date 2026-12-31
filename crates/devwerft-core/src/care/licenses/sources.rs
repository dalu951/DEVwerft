//! Wo die Angaben stehen: in den Sperrdateien und in den Paketen selbst, wie sie
//! auf diesem Rechner liegen. Nichts wird installiert oder aus dem Netz geholt.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::group::{LicenseGroup, group, tidy};
use super::texts;
use crate::care::lockfiles::{LockedPackage, normalize};

/// Angaben eines Pakets sind klein, alles andere wird nicht gelesen.
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_LOCK: u64 = 64 * 1024 * 1024;

/// Gemeinsame Ablagen der Paketmanager auf diesem Rechner.
#[derive(Debug, Clone, Default)]
pub struct Shelves {
    /// Cargos Ordner, sonst `~/.cargo`.
    pub cargo: Option<PathBuf>,
    /// Entpackte Go-Module, sonst `~/go/pkg/mod`.
    pub go: Option<PathBuf>,
    pub gems: Vec<PathBuf>,
}

impl Shelves {
    pub fn here() -> Self {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home = |path: &str| std::env::home_dir().map(|home| home.join(path));
        let go = var("GOPATH")
            .and_then(|path| std::env::split_paths(&path).next())
            .map(|path| path.join("pkg/mod"));
        Self {
            cargo: var("CARGO_HOME").or_else(|| home(".cargo")),
            go: var("GOMODCACHE").or(go).or_else(|| home("go/pkg/mod")),
            gems: var("GEM_HOME").into_iter().collect(),
        }
    }
}

type Key = (&'static str, String, String);

fn key(package: &LockedPackage) -> Key {
    let ecosystem = match package.ecosystem.as_str() {
        "npm" => "npm",
        "PyPI" => "PyPI",
        "Packagist" => "Packagist",
        _ => "",
    };
    (ecosystem, package.name.clone(), package.version.clone())
}

/// Alles, was sich über die Pakete eines Projekts nachlesen lässt.
pub(super) struct Sources<'a> {
    roots: &'a [&'a Path],
    shelves: &'a Shelves,
    /// Angaben aus Sperrdateien.
    stated: HashMap<Key, String>,
    /// Pakete, die sich nur durch Nachsehen finden lassen.
    installed: HashMap<Key, PathBuf>,
    /// Cargos Ablagen je Verzeichnis.
    crates: Vec<PathBuf>,
}

impl<'a> Sources<'a> {
    /// `roots`: Ordner, in denen dieselben Sperrdateien und ihre Pakete liegen
    /// können, etwa eine Kopie ohne Pakete und das Projekt.
    pub fn new(roots: &'a [&'a Path], packages: &[LockedPackage], shelves: &'a Shelves) -> Self {
        let mut found = Self {
            roots,
            shelves,
            stated: HashMap::new(),
            installed: HashMap::new(),
            crates: shelves
                .cargo
                .iter()
                .flat_map(|cargo| folders(&cargo.join("registry/src")))
                .collect(),
        };
        let files: BTreeSet<(&str, &str)> = packages
            .iter()
            .map(|p| (p.ecosystem.as_str(), p.file.as_str()))
            .collect();
        for root in roots {
            for (ecosystem, file) in &files {
                let path = root.join(file);
                let dir = path.parent().unwrap_or(root);
                match *ecosystem {
                    "npm" => {
                        if file.ends_with(".json") {
                            found.npm_lock(&path);
                        }
                        found.node_modules(&dir.join("node_modules"));
                    }
                    "Packagist" => found.composer_lock(&path),
                    "PyPI" => found.site_packages(dir),
                    _ => {}
                }
            }
        }
        found
    }

    /// Wo das Paket auf diesem Rechner liegt.
    pub fn folder(&self, package: &LockedPackage) -> Option<PathBuf> {
        let (name, version) = (&package.name, &package.version);
        let beside = |rest: String| {
            self.roots.iter().map(move |root| {
                root.join(&package.file)
                    .parent()
                    .unwrap_or(root)
                    .join(&rest)
            })
        };
        let candidates: Vec<PathBuf> = match package.ecosystem.as_str() {
            "crates.io" => beside(format!("vendor/{name}-{version}"))
                .chain(
                    beside(format!("vendor/{name}"))
                        .filter(|dir| cargo_field(dir, "version").as_ref() == Some(version)),
                )
                .chain(
                    self.crates
                        .iter()
                        .map(|dir| dir.join(format!("{name}-{version}"))),
                )
                .collect(),
            "Go" => beside(format!("vendor/{name}"))
                .chain(
                    self.shelves
                        .go
                        .iter()
                        .map(|dir| dir.join(format!("{}@v{version}", go_path(name)))),
                )
                .collect(),
            "RubyGems" => self
                .gem_homes(package)
                .map(|home| home.join(format!("gems/{name}-{version}")))
                .collect(),
            "Packagist" => beside(format!("vendor/{name}")).collect(),
            _ => return self.installed.get(&key(package)).cloned(),
        };
        candidates.into_iter().find(|dir| dir.is_dir())
    }

    /// Die Angabe des Pakets in einheitlicher Schreibweise.
    pub fn license(&self, package: &LockedPackage, folder: Option<&Path>) -> Option<String> {
        let own = folder.and_then(|dir| match package.ecosystem.as_str() {
            "crates.io" => cargo_field(dir, "license")
                // Ältere Schreibweise, bei Cargo als „oder“ festgelegt.
                .map(|text| text.replace('/', " OR ")),
            "Go" => texts::recognise(&texts::find(dir)),
            "PyPI" => python(&read(&dir.join("METADATA"), MAX_FILE)?),
            "npm" => npm(&json(&dir.join("package.json"), MAX_FILE)?),
            _ => None,
        });
        let own = own.or_else(|| {
            (package.ecosystem == "RubyGems")
                .then(|| {
                    self.gem_homes(package).find_map(|home| {
                        let file = format!(
                            "specifications/{}-{}.gemspec",
                            package.name, package.version
                        );
                        gem(&read(&home.join(file), MAX_FILE)?)
                    })
                })
                .flatten()
        });
        own.or_else(|| self.stated.get(&key(package)).cloned())
            .map(|text| tidy(&text))
            .filter(|text| !text.is_empty())
    }

    fn gem_homes(&self, package: &LockedPackage) -> impl Iterator<Item = PathBuf> {
        self.roots
            .iter()
            .flat_map(|root| {
                let dir = root.join(&package.file);
                folders(&dir.parent().unwrap_or(root).join("vendor/bundle/ruby"))
            })
            .chain(self.shelves.gems.iter().cloned())
            .collect::<Vec<_>>()
            .into_iter()
    }

    fn npm_lock(&mut self, file: &Path) {
        let Some(lock) = json(file, MAX_LOCK) else {
            return;
        };
        for (path, entry) in lock["packages"].as_object().into_iter().flatten() {
            let Some((_, folder)) = path.rsplit_once("node_modules/") else {
                continue;
            };
            let name = entry["name"].as_str().unwrap_or(folder);
            if let (Some(version), Some(license)) = (entry["version"].as_str(), npm(entry)) {
                self.stated
                    .insert(("npm", name.into(), version.into()), license);
            }
        }
    }

    fn composer_lock(&mut self, file: &Path) {
        let Some(lock) = json(file, MAX_LOCK) else {
            return;
        };
        for entry in ["packages", "packages-dev"]
            .iter()
            .filter_map(|list| lock[list].as_array())
            .flatten()
        {
            if let (Some(name), Some(version), Some(license)) = (
                entry["name"].as_str(),
                entry["version"].as_str(),
                // Mehrere Lizenzen stehen bei Composer zur Wahl.
                any_of(&entry["license"]),
            ) {
                let version = version.strip_prefix('v').unwrap_or(version);
                self.stated
                    .insert(("Packagist", name.to_lowercase(), version.into()), license);
            }
        }
    }

    /// Alle Pakete unterhalb von `node_modules`, auch verschachtelte und die
    /// Ablagen von pnpm und Bun. Verlinkungen werden nicht verfolgt.
    fn node_modules(&mut self, dir: &Path) {
        for path in folders(dir) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name == ".pnpm" || name == ".bun" {
                for package in folders(&path) {
                    self.node_modules(&package.join("node_modules"));
                }
            } else if name.starts_with('@') {
                for package in folders(&path) {
                    self.node_package(package);
                }
            } else if !name.starts_with('.') {
                self.node_package(path);
            }
        }
    }

    fn node_package(&mut self, dir: PathBuf) {
        self.node_modules(&dir.join("node_modules"));
        if let Some(manifest) = json(&dir.join("package.json"), MAX_FILE)
            && let (Some(name), Some(version)) =
                (manifest["name"].as_str(), manifest["version"].as_str())
        {
            self.installed
                .insert(("npm", name.into(), version.into()), dir);
        }
    }

    fn site_packages(&mut self, dir: &Path) {
        for venv in [".venv", "venv"] {
            let venv = dir.join(venv);
            let mut sites = vec![venv.join("Lib/site-packages")];
            sites.extend(
                folders(&venv.join("lib"))
                    .into_iter()
                    .map(|python| python.join("site-packages")),
            );
            for info in sites.iter().flat_map(|site| folders(site)) {
                let folder = info.file_name().unwrap_or_default().to_string_lossy();
                if let Some((name, version)) = folder
                    .strip_suffix(".dist-info")
                    .and_then(|f| f.rsplit_once('-'))
                {
                    let key = ("PyPI", normalize(name), version.to_string());
                    self.installed.insert(key, info.clone());
                }
            }
        }
    }
}

/// Echte Unterordner, keine Verlinkungen.
fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

fn read(file: &Path, limit: u64) -> Option<String> {
    let small = fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() <= limit);
    let bytes = small.then(|| fs::read(file).ok())??;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn json(file: &Path, limit: u64) -> Option<Value> {
    serde_json::from_str(&read(file, limit)?).ok()
}

/// Eine Angabe aus dem Abschnitt `[package]`.
fn cargo_field(dir: &Path, name: &str) -> Option<String> {
    let manifest: toml_edit::DocumentMut = read(&dir.join("Cargo.toml"), MAX_FILE)?.parse().ok()?;
    let field = manifest.get("package")?.get(name)?;
    field.as_str().map(str::to_string)
}

/// Im Ordnernamen steht für jeden Großbuchstaben `!` und der kleine.
fn go_path(name: &str) -> String {
    name.chars()
        .flat_map(|c| {
            let mark = c.is_ascii_uppercase().then_some('!');
            mark.into_iter().chain([c.to_ascii_lowercase()])
        })
        .collect()
}

/// Text oder Liste zur Wahl.
fn any_of(value: &Value) -> Option<String> {
    let one = |value: &Value| {
        value
            .as_str()
            .or_else(|| value["type"].as_str())
            .map(tidy)
            .filter(|text| !text.is_empty())
    };
    match value.as_array() {
        Some(list) => {
            // Ein Eintrag ohne lesbaren Namen ist eine Wahl, die niemand kennt.
            let all: Vec<String> = list.iter().filter_map(one).collect();
            joined(all, "OR")
        }
        None => one(value),
    }
}

fn joined(mut list: Vec<String>, by: &str) -> Option<String> {
    match list.len() {
        0 => None,
        1 => list.pop(),
        _ => Some(
            list.iter()
                .map(|text| {
                    if text.contains(' ') && !text.starts_with('(') {
                        format!("({text})")
                    } else {
                        text.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(&format!(" {by} ")),
        ),
    }
}

/// `license`, in alten Paketen auch ein Objekt oder die Liste `licenses`.
fn npm(manifest: &Value) -> Option<String> {
    any_of(&manifest["license"]).or_else(|| any_of(&manifest["licenses"]))
}

/// Kopf der Paketangaben. `License` enthält oft den ganzen Text oder eine
/// ungenaue Bezeichnung, dann zählen die Einordnungen.
fn python(metadata: &str) -> Option<String> {
    let head = metadata.split("\n\n").next()?.replace("\r\n", "\n");
    let head = head.split("\n\n").next()?;
    let field = |name: &str| {
        head.lines()
            .filter_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
    };
    if let Some(expression) = field("License-Expression").pop() {
        return Some(expression);
    }
    let long = head
        .lines()
        .skip_while(|line| !line.starts_with("License:"))
        .nth(1)
        .is_some_and(|line| line.starts_with([' ', '\t']));
    let stated = field("License")
        .pop()
        .filter(|text| !long && text != "UNKNOWN")
        .map(|text| tidy(&text));
    if let Some(text) = &stated
        && group(text) != LicenseGroup::Unclear
    {
        return stated;
    }
    let classes = field("Classifier")
        .iter()
        .filter_map(|class| class.strip_prefix("License :: ")?.rsplit(" :: ").next())
        .filter(|class| *class != "OSI Approved")
        .map(tidy)
        .collect();
    // Ob mehrere zur Wahl stehen, sagt Python nicht. Im Zweifel gelten alle.
    joined(classes, "AND").or(stated)
}

static GEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^\s*s\.licenses?\s*=\s*\[?([^\]\n]*)").expect("gültiges Muster")
});
static QUOTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""([^"]+)"|'([^']+)'"#).expect("gültiges Muster"));

/// RubyGems lässt offen, ob mehrere Lizenzen zur Wahl stehen. Im Zweifel gelten alle.
fn gem(spec: &str) -> Option<String> {
    let list = GEM.captures(spec)?;
    let names = QUOTED
        .captures_iter(&list[1])
        .filter_map(|c| c.get(1).or_else(|| c.get(2)))
        .map(|m| tidy(m.as_str()))
        .collect();
    joined(names, "AND")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn npm_in_allen_schreibweisen() {
        for (manifest, expected) in [
            (json!({"license": "MIT"}), Some("MIT")),
            (
                json!({"license": {"type": "BSD-3-Clause", "url": "x"}}),
                Some("BSD-3-Clause"),
            ),
            (
                json!({"licenses": [{"type": "MIT"}, {"type": "GPL-2.0"}]}),
                Some("MIT OR GPL-2.0"),
            ),
            (json!({"license": ""}), None),
            (json!({}), None),
        ] {
            assert_eq!(npm(&manifest).as_deref(), expected, "{manifest}");
        }
    }

    #[test]
    fn python_nimmt_die_genaueste_angabe() {
        for (head, expected) in [
            (
                "License-Expression: MIT OR Apache-2.0\nLicense: x",
                Some("MIT OR Apache-2.0"),
            ),
            ("License: MIT License", Some("MIT")),
            (
                "License: BSD\nClassifier: License :: OSI Approved :: BSD License",
                Some("BSD License"),
            ),
            (
                "License: Copyright (c) 2020\n        Permission\nClassifier: License :: OSI Approved :: MIT License",
                Some("MIT"),
            ),
            (
                "License: UNKNOWN\nClassifier: License :: OSI Approved\nClassifier: License :: OSI Approved :: MIT License\nClassifier: License :: OSI Approved :: Apache Software License",
                Some("MIT AND Apache-2.0"),
            ),
            ("Name: x\n\nLicense: MIT", None),
        ] {
            assert_eq!(python(head).as_deref(), expected, "{head}");
            assert_eq!(python(&head.replace('\n', "\r\n")).as_deref(), expected);
        }
    }

    #[test]
    fn gemspec_und_go_pfad() {
        assert_eq!(
            gem("  s.licenses = [\"MIT\".freeze, \"GPL-3.0\".freeze]\n").as_deref(),
            Some("MIT AND GPL-3.0")
        );
        assert_eq!(gem("  s.license = 'ISC'\n").as_deref(), Some("ISC"));
        assert_eq!(gem("  s.name = \"x\"\n"), None);
        assert_eq!(
            go_path("github.com/BurntSushi/toml"),
            "github.com/!burnt!sushi/toml"
        );
    }
}
