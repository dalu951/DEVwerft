//! Liest die Sperrdateien aller Paketmanager für den Abgleich mit OSV
//! (ADR-0047). Was sich nicht prüfen lässt, steht mit Grund in
//! [`LockScan::unchecked`], statt still zu fehlen: Eine Prüfung ohne Funde darf
//! nur dann „alles sauber“ heißen, wenn wirklich alles gelesen wurde.

mod graph;
mod manifest;
mod node;
mod other;
mod python;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::ecosystem::SKIP;
use crate::git::{GitError, tracked_below};
pub(crate) use graph::{Start, graph};
use manifest::{Need, needs};
pub(super) use python::normalize;

/// Größere Sperrdateien gibt es praktisch nicht; so bleibt der Speicher begrenzt.
const MAX_LOCK_SIZE: u64 = 64 * 1024 * 1024;

/// Hier liegen mitgelieferte Pakete. Stehen sie in Git, zählen ihre Sperrdateien,
/// aber nicht jedes Manifest ohne eine: Das deckt die Sperrdatei des Projekts ab.
const BUNDLED: &[&str] = &["node_modules", "vendor", ".venv", "venv"];

/// Ein Paket aus einer Sperrdatei.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct LockedPackage {
    /// Ökosystem-Name wie bei OSV: `crates.io`, `npm`, `Go`, `PyPI`, `Packagist`, `RubyGems`.
    pub ecosystem: String,
    pub name: String,
    pub version: String,
    /// Sperrdatei relativ zur Wurzel.
    pub file: String,
}

/// Warum etwas nicht mit der Datenbank abgeglichen werden konnte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UncheckedReason {
    /// Es gibt Abhängigkeiten, aber keine Sperrdatei mit den genauen Versionen.
    NoLockfile,
    /// Diese Paketverwaltung oder dieses Dateiformat liest DEVwerft nicht.
    UnknownFormat,
    /// Die Datei ist beschädigt oder ein unbekannter Stand des Formats.
    Unreadable,
    /// Einträge ohne feste Version.
    Unpinned,
    /// Pakete aus Git oder von einer Adresse, die OSV nicht kennen kann.
    ForeignSource,
    /// Kein Paket: Der Verlauf fehlt, ältere Commits blieben undurchsucht (ADR-0142).
    ShallowHistory,
}

/// Etwas, das nicht geprüft wurde.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Unchecked {
    /// Datei relativ zur Wurzel.
    pub file: String,
    pub reason: UncheckedReason,
    /// Zahl betroffener Pakete, 0 wenn die ganze Datei betroffen ist.
    #[serde(default)]
    pub count: usize,
}

/// Alles, was ein Projekt an Paketen festschreibt, und was offen bleibt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LockScan {
    pub packages: Vec<LockedPackage>,
    pub unchecked: Vec<Unchecked>,
}

/// Paketmanager, die sich Pakete und Sperrdateien teilen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Family {
    Cargo,
    Node,
    Go,
    Python,
    Php,
    Ruby,
}

impl Family {
    fn osv(self) -> &'static str {
        match self {
            Self::Cargo => "crates.io",
            Self::Node => "npm",
            Self::Go => "Go",
            Self::Python => "PyPI",
            Self::Php => "Packagist",
            Self::Ruby => "RubyGems",
        }
    }
}

/// Inhalt einer gelesenen Sperrdatei.
#[derive(Debug, Default, PartialEq, Eq)]
struct Parsed {
    /// Name und genaue Version.
    packages: BTreeSet<(String, String)>,
    /// Eigene Pakete des Projekts, an denen es nichts abzugleichen gibt.
    own: BTreeSet<String>,
    foreign: BTreeSet<String>,
    unpinned: BTreeSet<String>,
    /// Weitere Dateien, auf die verwiesen wird (`-r` in requirements).
    includes: Vec<String>,
}

impl Parsed {
    /// Ordnet ein Paket nach seiner Versionsangabe ein: Nummer, eigener Ordner
    /// oder fremde Quelle.
    fn add(&mut self, name: &str, version: &str) {
        let archive = [".tgz", ".tar.gz", ".zip", ".whl"]
            .iter()
            .any(|end| version.ends_with(end));
        let local = ["file:", "link:", "portal:", "workspace:", "root:"]
            .iter()
            .any(|start| version.starts_with(start));
        if local && !archive {
            self.own.insert(name.into());
        } else if version.starts_with(|c: char| c.is_ascii_digit())
            && !version.contains(['/', ':', ' '])
        {
            self.packages.insert((name.into(), version.into()));
        } else {
            self.foreign.insert(name.into());
        }
    }

    fn names(&self) -> BTreeSet<String> {
        self.packages
            .iter()
            .map(|(name, _)| name)
            .chain(&self.own)
            .chain(&self.foreign)
            .chain(&self.unpinned)
            .cloned()
            .collect()
    }
}

/// `None` heißt: Das ist nicht das erwartete Format.
type Parser = fn(&str) -> Option<Parsed>;

const FORMATS: &[(&str, Family, Parser)] = &[
    ("Cargo.lock", Family::Cargo, other::cargo),
    ("package-lock.json", Family::Node, node::npm),
    ("npm-shrinkwrap.json", Family::Node, node::npm),
    ("pnpm-lock.yaml", Family::Node, node::pnpm),
    ("yarn.lock", Family::Node, node::yarn),
    ("bun.lock", Family::Node, node::bun),
    ("go.mod", Family::Go, other::go_mod),
    ("uv.lock", Family::Python, python::uv),
    ("poetry.lock", Family::Python, python::poetry),
    ("composer.lock", Family::Php, other::composer),
    ("Gemfile.lock", Family::Ruby, other::bundler),
    ("gems.locked", Family::Ruby, other::bundler),
];

/// Eine Sperrdatei, soweit sie andere Manifeste mit abdecken kann.
struct Lock {
    dir: String,
    family: Family,
    names: BTreeSet<String>,
    /// Gilt auch ohne Namensvergleich für das Manifest im selben Ordner.
    /// requirements-Dateien tun das nicht, sie können Beliebiges enthalten.
    whole: bool,
    /// Steht selbst schon unter „nicht geprüft“.
    opaque: bool,
}

/// Liest alle Sperrdateien unterhalb von `root` und nennt, was offen bleibt.
pub fn scan_packages(root: &Path) -> LockScan {
    let mut scan = Scan {
        root,
        packages: BTreeSet::new(),
        unchecked: BTreeSet::new(),
        locks: Vec::new(),
    };
    let mut dirs = folders(root);
    if add_tracked(root, &mut dirs).is_err() {
        // Was in Git steht, ist dann unbekannt, also auch nicht geprüft.
        scan.skip(".git/index", UncheckedReason::Unreadable, 0);
    }
    for (dir, files) in &dirs {
        scan.known_formats(dir);
        scan.requirements(dir, files);
        scan.unknown_formats(dir, files);
    }
    scan.manifests(&dirs);
    LockScan {
        packages: scan.packages.into_iter().collect(),
        unchecked: scan.unchecked.into_iter().collect(),
    }
}

/// Nur die Pakete, die in `dir` selbst festgeschrieben sind.
pub(super) fn locked_in(dir: &Path) -> Vec<LockedPackage> {
    let mut scan = Scan {
        root: dir,
        packages: BTreeSet::new(),
        unchecked: BTreeSet::new(),
        locks: Vec::new(),
    };
    scan.known_formats("");
    let files = super::requirements::files(dir)
        .iter()
        .filter_map(|f| Some(f.file_name()?.to_string_lossy().into_owned()))
        .collect();
    scan.requirements("", &files);
    scan.packages.into_iter().collect()
}

/// Alle Pakete, die Manifeste beim Namen nennen, auch ohne Sperrdatei. Die
/// Version ist leer, wenn das Manifest keine genaue vorgibt.
pub(super) fn declared_packages(root: &Path) -> BTreeSet<LockedPackage> {
    let mut found = BTreeSet::new();
    let mut members = BTreeSet::new();
    let mut dirs = folders(root);
    // Ohne lesbaren Index bleibt es bei dem, was offen liegt.
    let _ = add_tracked(root, &mut dirs);
    for (dir, files) in dirs {
        for name in files {
            let file = join(&dir, &name);
            let read = || fs::read_to_string(root.join(&file)).ok();
            let folder = dir.rsplit('/').next() == Some("requirements");
            let Some(declared) = manifest::declared(&name, folder, read) else {
                continue;
            };
            if declared.family == Family::Node {
                members.extend(declared.member);
            }
            found.extend(
                declared
                    .packages
                    .into_iter()
                    .map(|(name, version)| LockedPackage {
                        ecosystem: declared.family.osv().into(),
                        name,
                        version,
                        file: file.clone(),
                    }),
            );
        }
    }
    found.retain(|p| p.ecosystem != Family::Node.osv() || !members.contains(&p.name));
    found
}

/// Ordner relativ zur Wurzel mit ihren Dateien.
type Folders = BTreeMap<String, BTreeSet<String>>;

/// Ergänzt alles, was in Git steht, gleich in welchem Ordner (ADR-0096).
fn add_tracked(root: &Path, dirs: &mut Folders) -> Result<(), GitError> {
    for file in tracked_below(root)? {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", &file));
        let bundled = dir.split('/').any(|part| BUNDLED.contains(&part));
        let lock = FORMATS.iter().any(|(lock, ..)| *lock == name) || manifest::unknown_lock(name);
        if !bundled || lock {
            dirs.entry(dir.into()).or_default().insert(name.into());
        }
    }
    Ok(())
}

/// Alles außer erzeugten und von Git ignorierten Ordnern.
fn folders(root: &Path) -> Folders {
    let mut out = Folders::new();
    let walk = ignore::WalkBuilder::new(root)
        .parents(false)
        .ignore(false)
        .git_global(false)
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_some_and(|t| t.is_dir())
                || !SKIP.contains(&e.file_name().to_string_lossy().as_ref())
        })
        .build();
    for entry in walk.filter_map(Result::ok) {
        let rel = super::ecosystem::relative(root, entry.path());
        let Some(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            out.entry(rel).or_default();
        } else if kind.is_file() {
            let (dir, name) = rel.rsplit_once('/').unwrap_or(("", &rel));
            out.entry(dir.into()).or_default().insert(name.into());
        }
    }
    out
}

fn join(dir: &str, file: &str) -> String {
    if dir.is_empty() {
        file.to_string()
    } else {
        format!("{dir}/{file}")
    }
}

/// Liegt `dir` in `parent` oder ist derselbe Ordner?
fn within(dir: &str, parent: &str) -> bool {
    parent.is_empty()
        || dir == parent
        || dir
            .strip_prefix(parent)
            .is_some_and(|rest| rest.starts_with('/'))
}

struct Scan<'a> {
    root: &'a Path,
    packages: BTreeSet<LockedPackage>,
    unchecked: BTreeSet<Unchecked>,
    locks: Vec<Lock>,
}

impl Scan<'_> {
    fn skip(&mut self, file: &str, reason: UncheckedReason, count: usize) {
        self.unchecked.insert(Unchecked {
            file: file.into(),
            reason,
            count,
        });
    }

    /// `None`, wenn es die Datei nicht gibt oder sie kein lesbarer Text ist.
    fn read(&self, file: &str) -> Option<String> {
        let path = self.root.join(file);
        let size = fs::metadata(&path).ok()?.len();
        (size <= MAX_LOCK_SIZE)
            .then(|| fs::read_to_string(&path).ok())
            .flatten()
    }

    fn exists(&self, file: &str) -> bool {
        self.root.join(file).is_file()
    }

    /// Sperrdateien zählen auch dann, wenn Git sie ignoriert.
    fn known_formats(&mut self, dir: &str) {
        for (name, family, parse) in FORMATS {
            let file = join(dir, name);
            if !self.exists(&file) {
                continue;
            }
            let parsed = self
                .read(&file)
                .filter(|text| !conflicted(text))
                .and_then(|text| parse(&text));
            self.locks.push(Lock {
                dir: dir.into(),
                family: *family,
                names: parsed.as_ref().map(Parsed::names).unwrap_or_default(),
                whole: true,
                opaque: parsed.is_none(),
            });
            match parsed {
                Some(parsed) => self.take(&file, *family, parsed),
                None => self.skip(&file, UncheckedReason::Unreadable, 0),
            }
        }
    }

    fn take(&mut self, file: &str, family: Family, parsed: Parsed) {
        self.packages.extend(
            parsed
                .packages
                .into_iter()
                .map(|(name, version)| LockedPackage {
                    ecosystem: family.osv().into(),
                    name,
                    version,
                    file: file.into(),
                }),
        );
        for (names, reason) in [
            (parsed.foreign, UncheckedReason::ForeignSource),
            (parsed.unpinned, UncheckedReason::Unpinned),
        ] {
            if !names.is_empty() {
                self.skip(file, reason, names.len());
            }
        }
    }

    /// `requirements*.txt`, Dateien im Ordner `requirements` und alles, worauf
    /// sie mit `-r` oder `-c` verweisen.
    fn requirements(&mut self, dir: &str, files: &BTreeSet<String>) {
        let folder = dir.rsplit('/').next() == Some("requirements");
        let mut open: Vec<String> = files
            .iter()
            .filter(|f| f.ends_with(".txt") && (folder || f.starts_with("requirements")))
            .map(|f| join(dir, f))
            .collect();
        let plain = join(dir, "requirements.txt");
        if !open.contains(&plain) && self.exists(&plain) {
            open.push(plain);
        }
        let mut seen: BTreeMap<String, Parsed> = BTreeMap::new();
        while let Some(file) = open.pop() {
            if seen.contains_key(&file) {
                continue;
            }
            let Some(mut parsed) = self
                .read(&file)
                .filter(|text| !conflicted(text))
                .map(|text| python::requirements(&text))
            else {
                self.skip(&file, UncheckedReason::Unreadable, 0);
                seen.insert(file, Parsed::default());
                continue;
            };
            let base = file.rsplit_once('/').map_or("", |(dir, _)| dir);
            for include in std::mem::take(&mut parsed.includes) {
                match inside(base, &include) {
                    Some(path) => open.push(path),
                    None => self.skip(&file, UncheckedReason::ForeignSource, 1),
                }
            }
            seen.insert(file, parsed);
        }
        if seen.is_empty() {
            return;
        }
        // Lose Angaben sind geklärt, wenn eine Sperrdatei oder Einschränkung
        // daneben die genaue Version nennt.
        let mut pinned: BTreeSet<String> = self
            .locks
            .iter()
            .filter(|l| l.family == Family::Python && l.dir == dir)
            .flat_map(|l| l.names.iter().cloned())
            .collect();
        pinned.extend(
            seen.values()
                .flat_map(|p| p.packages.iter().map(|(name, _)| name.clone())),
        );
        let mut names = BTreeSet::new();
        for (file, mut parsed) in seen {
            parsed.unpinned.retain(|name| !pinned.contains(name));
            names.extend(parsed.names());
            self.take(&file, Family::Python, parsed);
        }
        names.extend(pinned);
        self.locks.push(Lock {
            dir: dir.into(),
            family: Family::Python,
            names,
            whole: false,
            opaque: false,
        });
    }

    fn unknown_formats(&mut self, dir: &str, files: &BTreeSet<String>) {
        let filled = |name: &str| {
            fs::metadata(self.root.join(join(dir, name))).is_ok_and(|meta| meta.len() > 0)
        };
        let locks: Vec<&String> = files
            .iter()
            .filter(|name| manifest::unknown_lock(name))
            // Leere `.lock`-Dateien sind Sperren laufender Programme.
            .filter(|name| filled(name))
            .filter(|name| *name != "bun.lockb" || !files.contains("bun.lock"))
            .collect();
        for name in &locks {
            self.skip(&join(dir, name), UncheckedReason::UnknownFormat, 0);
            if let Some(family) = manifest::lock_family(name) {
                self.locks.push(Lock {
                    dir: dir.into(),
                    family,
                    names: BTreeSet::new(),
                    whole: true,
                    opaque: true,
                });
            }
        }
        if !locks.is_empty() {
            return;
        }
        for name in files {
            let file = join(dir, name);
            if manifest::unknown_manifest(name, || self.read(&file)) {
                self.skip(&file, UncheckedReason::UnknownFormat, 0);
            }
        }
    }

    /// Manifeste mit Abhängigkeiten, deren Versionen nirgends feststehen.
    fn manifests(&mut self, dirs: &Folders) {
        let mut open: Vec<(String, Need)> = Vec::new();
        let mut members = BTreeSet::new();
        for (dir, files) in dirs {
            for name in files {
                let file = join(dir, name);
                if let Some(need) = needs(name, || self.read(&file)) {
                    members.extend(need.member.clone());
                    open.push((file, need));
                }
            }
        }
        // Gemeldete Wurzeln eines Arbeitsbereichs sprechen für ihre Mitglieder.
        let mut roots: Vec<(String, Family)> = Vec::new();
        for (file, need) in open {
            let dir = file.rsplit_once('/').map_or("", |(dir, _)| dir);
            let missing: BTreeSet<&String> = need
                .names
                .iter()
                .filter(|name| need.family != Family::Node || !members.contains(*name))
                .collect();
            let covered = (missing.is_empty() && !need.workspace)
                || self.locks.iter().any(|lock| {
                    let same = lock.dir == dir;
                    lock.family == need.family
                        && within(dir, &lock.dir)
                        && (same || need.shared)
                        && ((same && lock.whole)
                            || lock.opaque
                            || missing.iter().all(|name| lock.names.contains(*name)))
                })
                || roots
                    .iter()
                    .any(|(root, family)| *family == need.family && within(dir, root));
            if covered {
                continue;
            }
            if need.workspace {
                roots.push((dir.into(), need.family));
            }
            self.skip(&file, UncheckedReason::NoLockfile, 0);
        }
    }
}

/// Ein nicht aufgelöster Merge macht jede Sperrdatei unzuverlässig.
fn conflicted(text: &str) -> bool {
    text.lines().any(|line| line.starts_with("<<<<<<< "))
}

/// Löst einen Verweis relativ zu `base` auf, `None` außerhalb des Projekts.
fn inside(base: &str, path: &str) -> Option<String> {
    if path.contains("://") || path.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Teilt `name@version`, auch bei Namen mit Bereich (`@hapi/hoek@8.5.0`).
fn split_spec(spec: &str) -> Option<(&str, &str)> {
    let at = spec.get(1..)?.find('@')? + 1;
    Some((&spec[..at], &spec[at + 1..]))
}
