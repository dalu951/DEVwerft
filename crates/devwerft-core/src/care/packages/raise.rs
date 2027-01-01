//! Hebt einzelne Pakete über ihren erlaubten Bereich hinaus an (ADR-0091).
//! Anders als bei der Pflege ändert sich dabei das Manifest. Installiert wird
//! nichts, und ob die neuen Pakete bleiben dürfen, prüft danach die Schranke.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use chrono::Utc;
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, TableLike, Value};

use super::probe::Probe;
use super::refresh::{Bench, before_flag, pin_crates, unreachable_registry};
use super::worlds::Limit;
use super::{Inspector, same};
use crate::care::deps::{DepsError, osv_name};
use crate::care::ecosystem::{Ecosystem, Project, SKIP, detect_projects};
use crate::care::lockfiles::{LockedPackage, locked_in, normalize};
use crate::care::npm::npm;
use crate::care::security::version_key;
use crate::care::tool::DirRunner;
use crate::ciwatch::log_excerpt;
use crate::git::overlooked;
use crate::storage::write_atomic;

const MAX_OUTPUT: usize = 5000;
pub(crate) const LOCKS: [&str; 7] = [
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "uv.lock",
    "poetry.lock",
];

/// Ein Paket und die Version, auf die es soll.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Want {
    pub name: String,
    pub target: String,
}

/// Warum die Version nicht stieg.
#[derive(Debug, thiserror::Error)]
pub enum RaiseError {
    #[error("„{0}“ steht in keinem Manifest des Projekts")]
    NotNamed(String),
    /// Das Werkzeug findet keine Versionen, die zusammenpassen.
    #[error("Die Versionen passen nicht zusammen")]
    Conflict(String),
    #[error(transparent)]
    Deps(#[from] DepsError),
}

/// Kann DEVwerft Hauptversionen dieser Paketwelt anheben und danach prüfen?
pub fn can_raise(ecosystem: Ecosystem) -> bool {
    matches!(
        ecosystem,
        Ecosystem::Cargo | Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn | Ecosystem::Python
    )
}

/// Manifeste des Projekts, die `name` mit einer Version nennen, die sich
/// anheben lässt.
pub fn manifests_naming(root: &Path, project: &Project, name: &str) -> Vec<PathBuf> {
    let want = Want {
        name: name.into(),
        target: "999999.0.0".into(),
    };
    manifests(root, project)
        .into_iter()
        .filter(|file| {
            fs::read_to_string(file).is_ok_and(|text| rewrite(file, &text, &want).is_some())
        })
        .collect()
}

/// Höchste festgeschriebene Version von `name`.
pub fn locked_version(root: &Path, project: &Project, name: &str) -> Option<String> {
    let name = known_as(project.ecosystem, name);
    locked_in(&root.join(&project.dir))
        .into_iter()
        .filter(|p| p.ecosystem == osv_name(project.ecosystem))
        .filter(|p| known_as(project.ecosystem, &p.name) == name)
        .map(|p| p.version)
        .max_by_key(|v| version_key(v))
}

fn known_as(ecosystem: Ecosystem, name: &str) -> String {
    if ecosystem == Ecosystem::Python {
        normalize(name)
    } else {
        name.to_string()
    }
}

impl Inspector<'_> {
    /// Neueste Version, die die Wartefrist hinter sich hat.
    pub fn ripe(&self, ecosystem: Ecosystem, name: &str) -> Result<Option<String>, DepsError> {
        self.newest(osv_name(ecosystem), name, |r| {
            self.cooldown.days == 0 || r.published.is_some_and(|at| !self.young(at))
        })
        .map_err(unreachable_registry)
    }

    /// Gibt es genau diese Version, und ist sie alt genug?
    pub fn is_ripe(
        &self,
        ecosystem: Ecosystem,
        name: &str,
        version: &str,
    ) -> Result<bool, DepsError> {
        let found = self
            .newest(osv_name(ecosystem), name, |r| {
                same(&r.number, version)
                    && (self.cooldown.days == 0 || r.published.is_some_and(|at| !self.young(at)))
            })
            .map_err(unreachable_registry)?;
        Ok(found.is_some())
    }
}

/// Trägt die neuen Versionen in die Manifeste ein und löst die Sperrdatei neu
/// auf. Klappt etwas nicht, ist danach alles wie vorher.
pub fn raise<R: DirRunner>(
    root: &Path,
    project: &Project,
    wants: &[Want],
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<(), RaiseError> {
    let files = manifests(root, project);
    let before = snapshot(root, project);
    let done = write_manifests(&files, wants).and_then(|()| {
        lock(root, project, wants, runner, inspector)?;
        arrived(root, project, wants)
    });
    if done.is_err() {
        for (file, old) in before {
            if fs::read(&file).ok() == old {
                continue;
            }
            match old {
                Some(bytes) => write_atomic(&file, &bytes),
                None => fs::remove_file(&file),
            }
            .map_err(|err| failed(&file, err))?;
        }
    }
    done
}

/// Inhalt aller Manifeste und Sperrdateien des Projekts.
pub(crate) type Snapshot = Vec<(PathBuf, Option<Vec<u8>>)>;

pub(crate) fn snapshot(root: &Path, project: &Project) -> Snapshot {
    let dir = root.join(&project.dir);
    manifests(root, project)
        .into_iter()
        .chain(LOCKS.iter().map(|lock| dir.join(lock)))
        .map(|file| (file.clone(), fs::read(&file).ok()))
        .collect()
}

/// Bringt die Sperrdatei auf den Stand der Manifeste, etwa nachdem der Agent
/// dort ein Paket ergänzt hat. `raised` sind die schon angehobenen Pakete.
pub fn relock<R: DirRunner>(
    root: &Path,
    project: &Project,
    raised: &[Want],
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<(), RaiseError> {
    lock(root, project, raised, runner, inspector)
}

fn failed(file: &Path, err: impl std::fmt::Display) -> DepsError {
    DepsError::Tool {
        tool: file.display().to_string(),
        message: err.to_string(),
    }
}

fn write_manifests(files: &[PathBuf], wants: &[Want]) -> Result<(), RaiseError> {
    for want in wants {
        let mut named = false;
        for file in files {
            let Ok(text) = fs::read_to_string(file) else {
                continue;
            };
            if let Some(new) = rewrite(file, &text, want) {
                write_atomic(file, new.as_bytes()).map_err(|err| failed(file, err))?;
                named = true;
            }
        }
        if !named {
            return Err(RaiseError::NotNamed(want.name.clone()));
        }
    }
    Ok(())
}

/// Steht jetzt wirklich die gewünschte Version in der Sperrdatei? Ein
/// Werkzeug kann auch ohne Fehler beim Alten bleiben.
fn arrived(root: &Path, project: &Project, wants: &[Want]) -> Result<(), RaiseError> {
    for want in wants {
        let version = locked_version(root, project, &want.name);
        let there = version
            .as_ref()
            .is_some_and(|v| super::compatible(&want.target, v));
        if !there {
            return Err(RaiseError::Conflict(format!(
                "{} should be {}, but the lockfile has {}.",
                want.name,
                want.target,
                version.as_deref().unwrap_or("no version of it")
            )));
        }
    }
    Ok(())
}

fn lock<R: DirRunner>(
    root: &Path,
    project: &Project,
    wants: &[Want],
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<(), RaiseError> {
    let dir = root.join(&project.dir);
    let call = |tool: &str, args: &[&str]| -> Result<(), RaiseError> {
        let out = if tool == "npm" {
            npm(runner, &dir, args)
        } else {
            runner.run_in(&dir, tool, args)
        }
        .map_err(|err| DepsError::start(tool, err))?;
        if out.success {
            return Ok(());
        }
        let text = format!("{}\n{}", out.stdout, out.stderr);
        Err(RaiseError::Conflict(log_excerpt(text.trim(), MAX_OUTPUT)))
    };
    let limited = inspector.cooldown.days > 0;
    let old = locked_in(&dir);
    match project.ecosystem {
        Ecosystem::Cargo => {
            call("cargo", &["update", "--workspace"])?;
            // Zu junges Beiwerk. Was sich nicht tauschen lässt, hält die Schranke an.
            pin_crates(runner, &dir, inspector, &old, || locked_in(&dir))?;
            Ok(())
        }
        Ecosystem::Npm => {
            if let Some(lock) = ["bun.lock", "bun.lockb"]
                .iter()
                .find(|f| dir.join(f).is_file())
            {
                return Err(DepsError::UnknownLock(lock.to_string()).into());
            }
            let args = ["install", "--package-lock-only", "--ignore-scripts"];
            let limit = before_flag(inspector.cutoff());
            if limited && call("npm", &[&args[..], &[&limit]].concat()).is_ok() {
                return Ok(());
            }
            // Vielleicht steht schon Junges im Projekt. Dann urteilt die Schranke.
            call("npm", &args)
        }
        Ecosystem::Pnpm => {
            let args = [
                "install",
                "--lockfile-only",
                "--ignore-scripts",
                "--no-frozen-lockfile",
            ];
            let minutes = (Utc::now() - inspector.cutoff()).num_minutes().max(0);
            let limit = format!("--config.minimumReleaseAge={minutes}");
            if limited && call("pnpm", &[&args[..], &[&limit]].concat()).is_ok() {
                return Ok(());
            }
            call("pnpm", &args)
        }
        Ecosystem::Yarn | Ecosystem::Python => {
            lock_apart(root, project, wants, runner, inspector, &old)
        }
        Ecosystem::Go | Ecosystem::Composer | Ecosystem::Bundler => {
            Err(DepsError::UnknownLock(osv_name(project.ecosystem).into()).into())
        }
    }
}

/// Werkzeuge, die beim Auflösen Code ausführen können, sehen nur eine Kopie.
fn lock_apart<R: DirRunner>(
    root: &Path,
    project: &Project,
    wants: &[Want],
    runner: &R,
    inspector: &Inspector<'_>,
    old: &[LockedPackage],
) -> Result<(), RaiseError> {
    let probe = Probe::new(root, project)?;
    let bench = Bench {
        home: probe.root(),
        dir: probe.dir.clone(),
        ecosystem: project.ecosystem,
        runner,
        inspector,
        guard: None,
    };
    let Some(world) = bench.world()? else {
        return Ok(());
    };
    let names: Vec<&str> = wants.iter().map(|w| w.name.as_str()).collect();
    let resolve = |limit: &Limit| {
        bench
            .resolve(world, &names, limit, old)
            .map_err(|err| match err {
                DepsError::Tool { message, .. } => RaiseError::Conflict(message),
                err => err.into(),
            })
    };
    let limit = Limit {
        before: (inspector.cooldown.days > 0).then(|| inspector.cutoff()),
        stays: Vec::new(),
    };
    if limit.before.is_none() || resolve(&limit).is_err() {
        resolve(&Limit::default())?;
    }
    probe.adopt()?;
    Ok(())
}

/// Alle Manifeste des Projekts. Unterordner mit eigener Sperrdatei sind
/// eigene Projekte.
fn manifests(root: &Path, project: &Project) -> Vec<PathBuf> {
    let dir = root.join(&project.dir);
    let others: BTreeSet<PathBuf> = detect_projects(root)
        .into_iter()
        .filter(|p| p.ecosystem == project.ecosystem && p.dir != project.dir)
        .map(|p| root.join(p.dir))
        .filter(|other| other.starts_with(&dir))
        .collect();
    let foreign = others.clone();
    let mut found: BTreeSet<PathBuf> = ignore::WalkBuilder::new(&dir)
        .parents(false)
        .filter_entry(move |e| {
            e.depth() == 0
                || !(SKIP.contains(&e.file_name().to_string_lossy().as_ref())
                    || others.contains(e.path()))
        })
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(|e| e.into_path())
        .collect();
    let more = overlooked(&dir, &found, SKIP);
    found.extend(
        more.into_iter()
            .filter(|p| !p.ancestors().any(|dir| foreign.contains(dir))),
    );
    found.retain(|path| belongs(project.ecosystem, path));
    found.into_iter().collect()
}

fn belongs(ecosystem: Ecosystem, path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    match ecosystem {
        Ecosystem::Cargo => name == "Cargo.toml",
        Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn => name == "package.json",
        Ecosystem::Python => name == "pyproject.toml" || is_requirements(&name),
        Ecosystem::Go | Ecosystem::Composer | Ecosystem::Bundler => false,
    }
}

fn is_requirements(name: &str) -> bool {
    name.starts_with("requirements") && (name.ends_with(".txt") || name.ends_with(".in"))
}

/// Das Manifest mit der neuen Version, `None`, wenn es das Paket nicht nennt.
fn rewrite(file: &Path, text: &str, want: &Want) -> Option<String> {
    let name = file.file_name()?.to_string_lossy();
    match name.as_ref() {
        "package.json" => package_json(text, want),
        "Cargo.toml" => cargo_toml(text, want),
        "pyproject.toml" => pyproject(text, want),
        // Erzeugte Dateien entstehen aus ihrer Quelle neu.
        _ if text.contains("autogenerated by") || text.contains("--hash=") => None,
        _ => requirement_lines(text, want),
    }
}

/// Die ersten `count` Stellen, mindestens so viele, wie die Hauptversion braucht.
fn lead(version: &str, count: usize) -> String {
    let plain = version.split(['-', '+']).next().unwrap_or(version);
    let parts: Vec<&str> = plain.split('.').collect();
    let zeros = parts.iter().take_while(|p| **p == "0").count().min(2);
    parts[..count.max(zeros + 1).min(parts.len())].join(".")
}

/// Die erste Version, die nicht mehr zu `version` passt.
fn next_major(version: &str) -> String {
    let parts = version_key(version);
    let zeros = parts.iter().take_while(|n| **n == 0).count().min(2);
    let mut head: Vec<String> = vec!["0".into(); zeros];
    head.push((parts.get(zeros).copied().unwrap_or(0) + 1).to_string());
    head.join(".")
}

fn places(range: &str) -> usize {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(\.\d+)*").expect("Muster"));
    NUMBER
        .find(range)
        .map_or(3, |m| m.as_str().split('.').count())
}

/// Nur die Abschnitte mit Abhängigkeiten, damit etwa ein gleichnamiges Skript
/// bleibt. Alles andere an der Datei ändert sich nicht.
fn package_json(text: &str, want: &Want) -> Option<String> {
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#""(?:dependencies|devDependencies|optionalDependencies)"\s*:\s*\{[^{}]*\}"#)
            .expect("Muster")
    });
    serde_json::from_str::<serde_json::Value>(text).ok()?;
    let entry = Regex::new(&format!(
        r#"("{}"\s*:\s*")([^"]*)(")"#,
        regex::escape(&want.name)
    ))
    .ok()?;
    let mut found = false;
    let new = BLOCK.replace_all(text, |block: &Captures<'_>| {
        entry
            .replace_all(&block[0], |c: &Captures<'_>| {
                let old = c[2].trim();
                // Ordner, Git, Adressen, andere Namen und „irgendeine Version“.
                if old.contains([':', '/']) || !old.contains(|ch: char| ch.is_ascii_digit()) {
                    return c[0].to_string();
                }
                found = true;
                let target = &want.target;
                let range = if old.starts_with('~') {
                    format!("~{target}")
                } else if old.trim_start_matches(['=', 'v']).split('.').count() == 3
                    && old
                        .trim_start_matches(['=', 'v'])
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ".-+".contains(ch))
                    && !old.contains(".x")
                {
                    target.clone()
                } else {
                    format!("^{target}")
                };
                format!("{}{range}{}", &c[1], &c[3])
            })
            .into_owned()
    });
    found.then(|| new.into_owned())
}

fn put(item: &mut Item, text: String) {
    if let Some(value) = item.as_value_mut() {
        put_value(value, text);
    }
}

fn put_value(value: &mut Value, text: String) {
    let decor = value.decor().clone();
    *value = Value::from(text);
    *value.decor_mut() = decor;
}

fn cargo_toml(text: &str, want: &Want) -> Option<String> {
    let mut doc: DocumentMut = text.parse().ok()?;
    let mut found = cargo_tables(doc.as_table_mut(), want);
    if let Some(workspace) = doc.get_mut("workspace").and_then(Item::as_table_like_mut) {
        found |= cargo_tables(workspace, want);
    }
    if let Some(targets) = doc.get_mut("target").and_then(Item::as_table_like_mut) {
        for (_, target) in targets.iter_mut() {
            if let Some(table) = target.as_table_like_mut() {
                found |= cargo_tables(table, want);
            }
        }
    }
    found.then(|| doc.to_string())
}

fn cargo_tables(table: &mut dyn TableLike, want: &Want) -> bool {
    let mut found = false;
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        let Some(list) = table.get_mut(key).and_then(Item::as_table_like_mut) else {
            continue;
        };
        for (name, spec) in list.iter_mut() {
            let real = spec
                .get("package")
                .and_then(Item::as_str)
                .unwrap_or(name.get())
                .to_string();
            if real != want.name {
                continue;
            }
            let place = if spec.is_str() {
                Some(spec)
            } else {
                spec.get_mut("version")
            };
            if let Some(place) = place
                && let Some(old) = place.as_str()
            {
                let old = old.trim();
                let op = ["=", "~", "^"]
                    .into_iter()
                    .find(|op| old.starts_with(op))
                    .unwrap_or("");
                let count = if op == "=" { 3 } else { places(old) };
                let range = format!("{op}{}", lead(&want.target, count));
                put(place, range);
                found = true;
            }
        }
    }
    found
}

/// Bereich nach Art von pip: genau bleibt genau, sonst ab der neuen Version bis
/// vor die nächste große.
fn python_range(old: &str, target: &str) -> String {
    let old = old.trim();
    if old.starts_with("==") && !old.contains('*') && !old.contains(',') {
        format!("=={target}")
    } else if old.starts_with("~=") {
        format!("~={}", lead(target, places(old).max(2)))
    } else {
        format!(">={target},<{}", next_major(target))
    }
}

/// Eine Angabe wie `pydantic[email]>=1.10,<2 ; python_version > "3.8"`.
fn python_spec(text: &str, want: &Want) -> Option<String> {
    static SPEC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(\s*)([A-Za-z0-9][\w.-]*)(\s*(?:\[[^\]]*\])?\s*)\(?((?:[<>=!~]=?=?[^;#)]*)?)\)?(\s*(?:[;#\\].*)?)$")
            .expect("Muster")
    });
    let c = SPEC.captures(text)?;
    let old = c[4].trim_end();
    if normalize(&c[2]) != normalize(&want.name) || old.is_empty() {
        return None;
    }
    let gap = &c[4][old.len()..];
    let range = python_range(old, &want.target);
    Some(format!("{}{}{}{range}{gap}{}", &c[1], &c[2], &c[3], &c[5]))
}

fn requirement_lines(text: &str, want: &Want) -> Option<String> {
    let mut found = false;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let (body, end) = match line.strip_suffix('\r') {
                Some(body) => (body, "\r"),
                None => (line, ""),
            };
            match python_spec(body, want) {
                Some(new) => {
                    found = true;
                    format!("{new}{end}")
                }
                None => line.to_string(),
            }
        })
        .collect();
    found.then(|| lines.join("\n"))
}

fn pyproject(text: &str, want: &Want) -> Option<String> {
    let mut doc: DocumentMut = text.parse().ok()?;
    let mut found = false;
    let mut list = |item: Option<&mut Item>| {
        let Some(array) = item.and_then(Item::as_array_mut) else {
            return;
        };
        for entry in array.iter_mut() {
            if let Some(new) = entry.as_str().and_then(|old| python_spec(old, want)) {
                put_value(entry, new);
                found = true;
            }
        }
    };
    if let Some(project) = doc.get_mut("project").and_then(Item::as_table_like_mut) {
        list(project.get_mut("dependencies"));
        if let Some(groups) = project
            .get_mut("optional-dependencies")
            .and_then(Item::as_table_like_mut)
        {
            groups.iter_mut().for_each(|(_, group)| list(Some(group)));
        }
    }
    if let Some(groups) = doc
        .get_mut("dependency-groups")
        .and_then(Item::as_table_like_mut)
    {
        groups.iter_mut().for_each(|(_, group)| list(Some(group)));
    }
    if let Some(poetry) = doc
        .get_mut("tool")
        .and_then(|t| t.get_mut("poetry"))
        .and_then(Item::as_table_like_mut)
    {
        found |= poetry_table(poetry.get_mut("dependencies"), want);
        found |= poetry_table(poetry.get_mut("dev-dependencies"), want);
        if let Some(groups) = poetry.get_mut("group").and_then(Item::as_table_like_mut) {
            for (_, group) in groups.iter_mut() {
                found |= poetry_table(group.get_mut("dependencies"), want);
            }
        }
    }
    found.then(|| doc.to_string())
}

fn poetry_table(item: Option<&mut Item>, want: &Want) -> bool {
    let Some(table) = item.and_then(Item::as_table_like_mut) else {
        return false;
    };
    let mut found = false;
    for (name, spec) in table.iter_mut() {
        if normalize(name.get()) != normalize(&want.name) {
            continue;
        }
        let place = if spec.is_str() {
            Some(spec)
        } else {
            spec.get_mut("version")
        };
        let Some(place) = place else { continue };
        let Some(old) = place.as_str().map(|old| old.trim().to_string()) else {
            continue;
        };
        if !old.contains(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let target = &want.target;
        let range = if old.starts_with(|c: char| c.is_ascii_digit()) && !old.contains([',', '*']) {
            target.clone()
        } else if old.starts_with(['<', '>', '=', '!']) || old.starts_with("~=") {
            python_range(&old, target)
        } else if old.starts_with('~') {
            format!("~{target}")
        } else {
            format!("^{target}")
        };
        put(place, range);
        found = true;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(file: &str, text: &str, name: &str, target: &str) -> Option<String> {
        let want = Want {
            name: name.into(),
            target: target.into(),
        };
        rewrite(Path::new(file), text, &want)
    }

    #[test]
    fn package_json_aendert_nur_diese_eine_angabe() {
        let text = r#"{
  "name": "x",
  "scripts": { "zod": "3.1.0" },
  "dependencies": {
    "zod":   "^3.22.0",
    "zod-to-x": "^3.0.0"
  },
  "devDependencies": { "zod": "3.22.1" }
}
"#;
        let out = new("package.json", text, "zod", "4.1.2").unwrap();
        assert_eq!(
            out,
            text.replace("\"^3.22.0\"", "\"^4.1.2\"")
                .replace("\"3.22.1\"", "\"4.1.2\"")
        );
        let one = |range: &str| {
            let text = format!(r#"{{"dependencies":{{"a":"{range}"}}}}"#);
            new("package.json", &text, "a", "2.0.1").map(|t| {
                let json: serde_json::Value = serde_json::from_str(&t).unwrap();
                json["dependencies"]["a"].as_str().unwrap().to_string()
            })
        };
        assert_eq!(one("~1.2.0").unwrap(), "~2.0.1");
        assert_eq!(one("1.x").unwrap(), "^2.0.1");
        assert_eq!(one(">=1.0.0 <2").unwrap(), "^2.0.1");
        assert_eq!(one("1.2.3-beta.1").unwrap(), "^2.0.1");
        for left in ["*", "latest", "file:../a", "nutzer/a", "npm:b@^1.0.0"] {
            assert_eq!(one(left), None, "{left}");
        }
        assert!(new("package.json", "{kaputt", "a", "2.0.0").is_none());
    }

    #[test]
    fn cargo_toml_behaelt_genauigkeit_kommentare_und_umbenennung() {
        let text = r#"[package]
name = "x"

[dependencies]
rand = "0.8"          # Zufall
serde = { version = "1.0.100", features = ["derive"] }
alt = { package = "rand", version = "=0.8.5" }
eigen = { path = "../eigen" }

[workspace.dependencies]
rand = "^0.8.1"

[target.'cfg(unix)'.dependencies]
rand = { version = "0" }
"#;
        let out = new("Cargo.toml", text, "rand", "0.9.2").unwrap();
        assert!(out.contains("rand = \"0.9\"          # Zufall"), "{out}");
        assert!(out.contains("package = \"rand\", version = \"=0.9.2\""));
        assert!(out.contains("rand = \"^0.9.2\""));
        assert!(out.contains("rand = { version = \"0.9\" }"));
        assert!(out.contains("serde = { version = \"1.0.100\""));
        assert!(new("Cargo.toml", text, "eigen", "2.0.0").is_none());
        let out = new("Cargo.toml", text, "serde", "2.3.4").unwrap();
        assert!(out.contains("version = \"2.3.4\", features"));
        assert_eq!(lead("3.1.4", 1), "3");
    }

    #[test]
    fn python_angaben_in_allen_schreibweisen() {
        let one = |text: &str| new("requirements.txt", text, "pydantic", "2.13.0");
        assert_eq!(one("pydantic==1.10.2").unwrap(), "pydantic==2.13.0");
        assert_eq!(
            one("a==1\r\nPydantic[email] >=1.10,<2 ; python_version > \"3.8\"\r\n").unwrap(),
            "a==1\r\nPydantic[email] >=2.13.0,<3 ; python_version > \"3.8\"\r\n"
        );
        assert_eq!(one("pydantic~=1.10").unwrap(), "pydantic~=2.13");
        assert_eq!(one("pydantic==1.*").unwrap(), "pydantic>=2.13.0,<3");
        assert_eq!(
            one("pydantic==1.9 # fest").unwrap(),
            "pydantic==2.13.0 # fest"
        );
        for left in ["pydantic", "pydantic-core==1.0", "-r andere.txt", ""] {
            assert_eq!(one(left), None, "{left}");
        }
        assert!(one("# autogenerated by uv\npydantic==1.10.2").is_none());

        let text = r#"[project]
dependencies = [
    "httpx>=0.27,<0.28",  # Netz
    "pydantic<2",
]
[project.optional-dependencies]
x = ["pydantic>=1"]
[dependency-groups]
dev = ["pydantic==1.10.2", {include-group = "x"}]
[tool.poetry.dependencies]
python = "^3.10"
pydantic = "^1.10"
[tool.poetry.group.dev.dependencies]
pydantic = { version = "1.10.2", extras = ["email"] }
"#;
        let out = new("pyproject.toml", text, "pydantic", "2.13.0").unwrap();
        assert!(out.contains("\"httpx>=0.27,<0.28\",  # Netz"), "{out}");
        assert_eq!(out.matches("pydantic>=2.13.0,<3").count(), 2, "{out}");
        assert!(out.contains("pydantic==2.13.0"));
        assert!(out.contains("pydantic = \"^2.13.0\""));
        assert!(out.contains("version = \"2.13.0\", extras"));
        let out = new("pyproject.toml", text, "httpx", "0.28.1").unwrap();
        assert!(out.contains("httpx>=0.28.1,<0.29"));
    }

    #[test]
    fn eigene_projekte_im_unterordner_bleiben_aussen_vor() {
        let dir = tempfile::tempdir().unwrap();
        let put = |file: &str, text: &str| {
            let file = dir.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        };
        let json = r#"{"dependencies":{"a":"^1.0.0"}}"#;
        put("package.json", json);
        put("package-lock.json", "{}");
        put("packages/teil/package.json", json);
        put("andere/package.json", json);
        put("andere/package-lock.json", "{}");
        put("node_modules/a/package.json", json);
        let project = Project {
            ecosystem: Ecosystem::Npm,
            dir: String::new(),
        };
        let found: Vec<String> = manifests_naming(dir.path(), &project, "a")
            .iter()
            .map(|p| crate::care::ecosystem::relative(dir.path(), p))
            .collect();
        assert_eq!(found, ["package.json", "packages/teil/package.json"]);
        assert!(manifests_naming(dir.path(), &project, "b").is_empty());
    }

    #[test]
    fn versionierte_manifeste_in_ignorierten_ordnern_gehoeren_dazu() {
        let dir = tempfile::tempdir().unwrap();
        let json = r#"{"dependencies":{"a":"^1.0.0"}}"#;
        let files = [
            (".gitignore", "gen/\n"),
            ("package.json", json),
            ("gen/teil/package.json", json),
            ("gen/eigen/package.json", json),
            ("gen/eigen/package-lock.json", "{}"),
            ("gen/lokal/package.json", json),
        ];
        for (file, text) in files {
            // Der letzte Eintrag bleibt außerhalb von Git.
            if file.starts_with("gen/lokal") {
                crate::git::track_all(dir.path());
            }
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let project = Project {
            ecosystem: Ecosystem::Npm,
            dir: String::new(),
        };
        let found: Vec<String> = manifests_naming(dir.path(), &project, "a")
            .iter()
            .map(|p| crate::care::ecosystem::relative(dir.path(), p))
            .collect();
        assert_eq!(found, ["gen/teil/package.json", "package.json"]);
    }
}
