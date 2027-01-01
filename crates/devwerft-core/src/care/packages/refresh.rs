//! Abhängigkeiten eines Projekts im erlaubten Bereich aktualisieren, ohne dass
//! eine zu junge oder gemeldete Version hineinkommt. Es ändern sich nur Manifest
//! und Sperrdatei. Installiert und ausgeführt wird dabei nichts.
//!
//! Jeder Schritt gilt nur, wenn alles bestanden hat, was er neu hineinbringt.
//! Sonst kommt der Stand davor zurück.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, SecondsFormat, Utc};

use super::probe::Probe;
use super::scope::{Guard, Scope, steps};
use super::{Held, HoldReason, Inspector, added, same};
use crate::care::deps::{DepsError, Outdated, UpdateKind, outdated, run};
use crate::care::ecosystem::{Ecosystem, Project};
use crate::care::lockfiles::{LockedPackage, locked_in};
use crate::care::requirements;
use crate::care::security::version_key;
use crate::care::tool::DirRunner;
use crate::storage::write_atomic;

/// Was die Werkzeuge im Projektordner selbst ändern dürfen.
const FILES: [&str; 7] = [
    "Cargo.lock",
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "go.mod",
    "go.sum",
];
/// Sperrdateien der Paketwelten, die in einem Probeordner aufgelöst werden.
const PROBED: [&str; 6] = [
    "yarn.lock",
    "uv.lock",
    "poetry.lock",
    "composer.lock",
    "Gemfile.lock",
    "gems.locked",
];

/// Was aus einem Probeordner zurück ins Projekt darf.
pub(super) fn lock_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = PROBED.iter().map(|file| dir.join(file)).collect();
    files.extend(requirements::files(dir));
    files
}

/// So viele Pakete werden höchstens einzeln versucht, wenn alle zusammen nicht
/// gehen.
const MAX_SINGLE: usize = 60;

pub(super) struct Bench<'a, 'h, R> {
    /// Wurzel, unter der `dir` liegt.
    pub home: &'a Path,
    pub dir: PathBuf,
    pub ecosystem: Ecosystem,
    pub runner: &'a R,
    pub inspector: &'a Inspector<'h>,
    /// Gesetzt, wenn nicht alles mitdarf.
    pub guard: Option<Guard<'a>>,
}

pub(super) enum Attempt {
    Kept,
    /// Zurückgenommen, mit den Gründen. Leer, wenn etwas älter geworden wäre.
    Undone(Vec<Held>),
}

pub(super) fn unreachable_registry(err: crate::forge::ForgeError) -> DepsError {
    DepsError::Registry(err.to_string())
}

/// Aktualisiert ein Projekt. Gibt zurück, was warten muss.
pub(in crate::care) fn refresh<R: DirRunner>(
    root: &Path,
    project: &Project,
    runner: &R,
    inspector: &Inspector<'_>,
    scope: &Scope,
) -> Result<Vec<Held>, DepsError> {
    if project.ecosystem.needs_probe() {
        let probe = Probe::new(root, project)?;
        let mut bench = Bench {
            home: probe.root(),
            dir: probe.dir.clone(),
            ecosystem: project.ecosystem,
            runner,
            inspector,
            guard: None,
        };
        let Some(world) = bench.world()? else {
            return Ok(Vec::new());
        };
        let held = bench.within(scope, |bench| bench.renew(world))?;
        probe.adopt()?;
        return Ok(tidy(held, &bench.locked()));
    }
    let mut bench = Bench {
        home: root,
        dir: root.join(&project.dir),
        ecosystem: project.ecosystem,
        runner,
        inspector,
        guard: None,
    };
    let start = bench.locked();
    let newer = match project.ecosystem {
        Ecosystem::Go => outdated(root, project, runner)?,
        _ => Vec::new(),
    };
    let held = bench.within(scope, |bench| match project.ecosystem {
        Ecosystem::Cargo => bench.cargo(),
        Ecosystem::Npm | Ecosystem::Pnpm => bench.node(),
        Ecosystem::Go => bench.go(&newer),
        _ => Ok(Vec::new()),
    })?;
    let now = bench.locked();
    bench.install(&start, &now);
    Ok(tidy(held, &now))
}

/// Was am Ende doch in einer anderen Version ankam, wartet nicht mehr.
fn tidy(mut held: Vec<Held>, now: &[LockedPackage]) -> Vec<Held> {
    held.retain(|h| {
        !now.iter()
            .any(|p| p.name == h.name && same(&p.version, &h.version))
    });
    let mut seen = BTreeSet::new();
    held.retain(|h| seen.insert((h.name.clone(), h.version.clone())));
    held
}

/// Ist ein Paket durch den Schritt älter geworden? Dann bliebe eine schon
/// eingespielte junge Korrektur auf der Strecke.
fn downgraded(old: &[LockedPackage], new: &[LockedPackage]) -> bool {
    let top = |list: &[LockedPackage]| {
        let mut out: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        for p in list {
            let key = version_key(&p.version);
            let best = out.entry(p.name.clone()).or_default();
            if key > *best {
                *best = key;
            }
        }
        out
    };
    let (old, new) = (top(old), top(new));
    new.iter()
        .any(|(name, version)| old.get(name).is_some_and(|before| version < before))
}

impl<'a, R: DirRunner> Bench<'a, '_, R> {
    /// Aktualisiert alles. Bewegt sich dabei etwas, das `scope` nicht erlaubt,
    /// beginnt es von vorn und nimmt nur das übrige, erst zusammen, dann einzeln.
    fn within(
        &mut self,
        scope: &'a Scope,
        renew: impl Fn(&Self) -> Result<Vec<Held>, DepsError>,
    ) -> Result<Vec<Held>, DepsError> {
        let (files, start) = (self.snapshot(), self.locked());
        let mut held = renew(self)?;
        let (allowed, refused): (Vec<_>, Vec<_>) = steps(&start, &self.locked())
            .into_iter()
            .partition(|step| scope.allows(step));
        if refused.is_empty() {
            return Ok(held);
        }
        self.restore(&files)?;
        if !allowed.is_empty() {
            self.guard = Some(Guard {
                scope,
                start,
                names: allowed.into_iter().map(|step| step.name).collect(),
            });
            let second = renew(self);
            self.guard = None;
            held.extend(second?);
        }
        Ok(held)
    }

    /// Der Versuch mit allen. Darf nicht alles mit, entfällt er.
    pub(super) fn all_at_once(
        &self,
        step: impl FnOnce(&[LockedPackage]) -> Result<(), DepsError>,
    ) -> Result<Attempt, DepsError> {
        if self.guard.is_some() {
            return Ok(Attempt::Undone(Vec::new()));
        }
        self.attempt(step)
    }

    pub(super) fn locked(&self) -> Vec<LockedPackage> {
        locked_in(&self.dir)
    }

    fn call(&self, tool: &str, args: &[&str]) -> Result<(), DepsError> {
        run(self.runner, &self.dir, tool, args, false).map(|_| ())
    }

    /// Zieht vorhandene `node_modules` nach, damit sie zur Sperrdatei passen.
    /// Erst jetzt, weil nun alles geprüft ist, und ohne Installationsskripte.
    fn install(&self, before: &[LockedPackage], now: &[LockedPackage]) {
        let tool = match self.ecosystem {
            Ecosystem::Npm => "npm",
            Ecosystem::Pnpm => "pnpm",
            _ => return,
        };
        if before != now && self.dir.join("node_modules").is_dir() {
            // Der neue Stand gilt auch, wenn das Herunterladen gerade scheitert.
            let _ = self.call(tool, &["install", "--ignore-scripts"]);
        }
    }

    fn snapshot(&self) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        FILES
            .iter()
            .map(|file| self.dir.join(file))
            .chain(lock_files(&self.dir))
            .map(|path| (path.clone(), fs::read(path).ok()))
            .collect()
    }

    fn restore(&self, files: &[(PathBuf, Option<Vec<u8>>)]) -> Result<(), DepsError> {
        for (path, content) in files {
            if fs::read(path).ok() == *content {
                continue;
            }
            match content {
                Some(bytes) => write_atomic(path, bytes),
                None => fs::remove_file(path),
            }
            .map_err(|err| DepsError::Tool {
                tool: path.display().to_string(),
                message: err.to_string(),
            })?;
        }
        Ok(())
    }

    /// Führt einen Schritt aus und nimmt ihn zurück, wenn er etwas
    /// hineinbringt, das warten muss.
    pub(super) fn attempt(
        &self,
        step: impl FnOnce(&[LockedPackage]) -> Result<(), DepsError>,
    ) -> Result<Attempt, DepsError> {
        let files = self.snapshot();
        let old = self.locked();
        let judged = step(&old).and_then(|()| {
            let new = self.locked();
            let refused = self.guard.as_ref().is_some_and(|g| !g.holds(&new));
            if refused || downgraded(&old, &new) {
                return Ok(Attempt::Undone(Vec::new()));
            }
            let held = self
                .inspector
                .judge(&added(&old, &new), &old)
                .map_err(unreachable_registry)?;
            Ok(if held.is_empty() {
                Attempt::Kept
            } else {
                Attempt::Undone(held)
            })
        });
        if !matches!(judged, Ok(Attempt::Kept)) {
            self.restore(&files)?;
        }
        judged
    }

    /// Nach dem Versuch mit allen zusammen (`first`) notfalls Paket für Paket,
    /// damit ein einzelnes nicht alle anderen aufhält.
    fn then_single(
        &self,
        first: Attempt,
        names: impl FnOnce() -> Result<Vec<String>, DepsError>,
        step: impl Fn(&[&str], &[LockedPackage]) -> Result<(), DepsError>,
    ) -> Result<Vec<Held>, DepsError> {
        let mut held = match first {
            Attempt::Kept => return Ok(Vec::new()),
            Attempt::Undone(held) => held,
        };
        let names = match &self.guard {
            Some(guard) => {
                let together: Vec<&str> = guard.names.iter().map(String::as_str).collect();
                if let Ok(Attempt::Kept) = self.attempt(|old| step(&together, old)) {
                    return Ok(held);
                }
                guard.names.clone()
            }
            None => names()?,
        };
        for name in names.iter().take(MAX_SINGLE) {
            // Scheitert eins für sich, bleibt es einfach, wie es war.
            if let Ok(Attempt::Undone(more)) = self.attempt(|old| step(&[name], old)) {
                held.extend(more);
            }
        }
        Ok(held)
    }

    fn cargo(&self) -> Result<Vec<Held>, DepsError> {
        let changed = std::cell::RefCell::new(BTreeSet::new());
        let first = self.all_at_once(|old| {
            self.call("cargo", &["update"])?;
            changed
                .borrow_mut()
                .extend(added(old, &self.locked()).into_iter().map(|p| p.name));
            self.pin_young(old)
        })?;
        self.then_single(
            first,
            || Ok(changed.borrow().iter().cloned().collect()),
            |names, old| {
                for package in old.iter().filter(|p| names.contains(&p.name.as_str())) {
                    if !safe_pkg_arg(&package.name) || !safe_pkg_arg(&package.version) {
                        continue;
                    }
                    let spec = format!("{}@{}", package.name, package.version);
                    // Ein früherer Schritt kann diese Version schon ersetzt haben.
                    let _ = self.call("cargo", &["update", &spec]);
                }
                self.pin_young(old)
            },
        )
    }

    /// Setzt zu junge Crates auf die neueste reife Version. Das kann wieder
    /// andere junge hineinbringen, daher mehrere Durchgänge.
    fn pin_young(&self, old: &[LockedPackage]) -> Result<(), DepsError> {
        pin_crates(self.runner, &self.dir, self.inspector, old, || {
            self.locked()
        })
    }

    fn node(&self) -> Result<Vec<Held>, DepsError> {
        let limit = self.inspector.cutoff();
        let mut first = self.all_at_once(|_| self.node_update(&[], limit, &[]));
        // Steht schon Junges im Projekt, etwa von Hand geholt, erfüllt es die
        // Frist nicht. Bei pnpm lässt es sich ausnehmen, npm lässt es in Ruhe,
        // solange nur einzelne Pakete an der Reihe sind.
        let mut stays = Vec::new();
        if self.ecosystem == Ecosystem::Pnpm && blocked_by_young(&first) {
            stays = self.young_locked()?;
            if !stays.is_empty() {
                first = self.all_at_once(|_| self.node_update(&[], limit, &stays));
            }
        }
        if blocked_by_young(&first) {
            first = Ok(Attempt::Undone(Vec::new()));
        }
        let mut held = self.then_single(
            first?,
            || {
                let project = Project {
                    ecosystem: self.ecosystem,
                    dir: String::new(),
                };
                Ok(outdated(&self.dir, &project, self.runner)?
                    .into_iter()
                    .filter(|o| o.kind == UpdateKind::Compatible)
                    .map(|o| o.name)
                    .collect())
            },
            |names, _| self.node_update(names, limit, &stays),
        )?;

        // Sicherheitskorrekturen warten nicht. Als Grenze gilt der Zeitpunkt
        // der Korrektur: So kommt sie hinein, aber nichts noch Neueres.
        let fixes = self
            .inspector
            .fixes(&self.locked())
            .map_err(unreachable_registry)?;
        for ((ecosystem, name), fixed) in fixes {
            let at = self
                .inspector
                .published(&ecosystem, &name, &fixed)
                .map_err(unreachable_registry)?;
            // Reife Korrekturen hat schon der erste Schritt geholt, soweit der
            // erlaubte Bereich sie zulässt.
            let Some(at) = at.filter(|at| self.inspector.young(*at)) else {
                continue;
            };
            let limit = at + Duration::seconds(1);
            let attempt = self.attempt(|_| self.node_update(&[&name], limit, &stays));
            if blocked_by_young(&attempt) {
                continue;
            }
            if let Attempt::Undone(more) = attempt? {
                held.extend(more);
            }
        }
        Ok(held)
    }

    /// Was schon im Projekt steht und noch zu jung ist, als `name@version`.
    fn young_locked(&self) -> Result<Vec<String>, DepsError> {
        Ok(self
            .inspector
            .judge(&self.locked(), &[])
            .map_err(unreachable_registry)?
            .into_iter()
            .filter(|h| matches!(h.reason, HoldReason::TooYoung { .. }))
            .map(|h| format!("{}@{}", h.name, h.version))
            .collect())
    }

    fn node_update(
        &self,
        names: &[&str],
        before: DateTime<Utc>,
        stays: &[String],
    ) -> Result<(), DepsError> {
        let (dir, ecosystem) = (&self.dir, self.ecosystem);
        if ecosystem != Ecosystem::Pnpm || stays.is_empty() {
            return update_node(self.runner, dir, ecosystem, names, before, true);
        }
        check_package_names("pnpm", names)?;
        let stay_refs: Vec<&str> = stays.iter().map(String::as_str).collect();
        check_package_names("pnpm", &stay_refs)?;
        let mut args: Vec<String> = stays
            .iter()
            // Erst ab zwei Angaben liest pnpm eine Liste.
            .chain(stays.first())
            .map(|package| format!("--config.minimumReleaseAgeExclude={package}"))
            .collect();
        args.extend(update_args(ecosystem, names, before, true));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.call("pnpm", &args)
    }

    fn go(&self, list: &[Outdated]) -> Result<Vec<Held>, DepsError> {
        let locked = self.locked();
        let fixes = self
            .inspector
            .fixes(&locked)
            .map_err(unreachable_registry)?;
        let mut held = Vec::new();
        let mut wanted: BTreeMap<String, String> = BTreeMap::new();
        for package in &locked {
            let fix = fixes
                .get(&(package.ecosystem.clone(), package.name.clone()))
                .map(String::as_str);
            let newer = list.iter().find(|o| o.name == package.name);
            let Some(target) = newer.map(|o| o.target.as_str()).or(fix) else {
                continue;
            };
            let choice = self
                .inspector
                .choices("Go", &package.name, target, Some(&package.version), fix)
                .map_err(unreachable_registry)?
                .into_iter()
                .next();
            match choice {
                Some(version) => {
                    wanted.insert(package.name.clone(), version);
                }
                None => {
                    let candidate = LockedPackage {
                        version: target.into(),
                        ..package.clone()
                    };
                    held.extend(
                        self.inspector
                            .judge(&[candidate], &locked)
                            .map_err(unreachable_registry)?,
                    );
                }
            }
        }
        if wanted.is_empty() {
            return Ok(held);
        }
        let get = |names: &[&str]| {
            check_package_names("go", names)?;
            let specs: Vec<String> = names
                .iter()
                .filter_map(|name| {
                    let version = wanted.get(*name)?;
                    safe_pkg_arg(version).then(|| format!("{name}@v{version}"))
                })
                .collect();
            if specs.is_empty() {
                return Ok(());
            }
            let mut args = vec!["get", "--"];
            args.extend(specs.iter().map(String::as_str));
            self.call("go", &args)?;
            self.call("go", &["mod", "tidy"])
        };
        let first =
            self.all_at_once(|_| get(&wanted.keys().map(String::as_str).collect::<Vec<_>>()))?;
        held.extend(self.then_single(
            first,
            || Ok(wanted.keys().cloned().collect()),
            |names, _| get(names),
        )?);
        Ok(held)
    }
}

/// Ob ein Paketname oder eine Version ohne Gefahr als Werkzeug-Argument übergeben
/// werden kann (kein führendes `-`, keine Leer- oder Steuerzeichen).
pub(super) fn safe_pkg_arg(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && !name.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Lehnt Paketnamen ab, die als Schalter missverstanden werden könnten.
pub(super) fn check_package_names(tool: &str, names: &[&str]) -> Result<(), DepsError> {
    if let Some(bad) = names.iter().find(|name| !safe_pkg_arg(name)) {
        return Err(DepsError::Tool {
            tool: tool.to_string(),
            message: format!("Ungültiger Paketname abgelehnt: {bad}"),
        });
    }
    Ok(())
}

/// Steht etwas im Weg, das schon im Projekt ist und selbst noch wartet? Dann
/// bricht das Werkzeug ab oder setzt es zurück.
pub(super) fn blocked_by_young(attempt: &Result<Attempt, DepsError>) -> bool {
    match attempt {
        Ok(Attempt::Undone(held)) => held.is_empty(),
        Err(DepsError::Tool { message, .. }) => {
            message.contains("No matching version")
                || message.contains("NO_MATURE_MATCHING_VERSION")
        }
        _ => false,
    }
}

/// `npm update` oder `pnpm update` mit einer Grenze: Was danach erschien,
/// kommt nicht infrage. Installationsskripte bleiben immer aus.
pub(super) fn update_node<R: DirRunner>(
    runner: &R,
    dir: &Path,
    ecosystem: Ecosystem,
    names: &[&str],
    before: DateTime<Utc>,
    lock_only: bool,
) -> Result<(), DepsError> {
    let tool = if ecosystem == Ecosystem::Pnpm {
        "pnpm"
    } else {
        "npm"
    };
    check_package_names(tool, names)?;
    let args = update_args(ecosystem, names, before, lock_only);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    run(runner, dir, tool, &args, false).map(|_| ())
}

fn update_args(
    ecosystem: Ecosystem,
    names: &[&str],
    before: DateTime<Utc>,
    lock_only: bool,
) -> Vec<String> {
    let pnpm = ecosystem == Ecosystem::Pnpm;
    let limit = if pnpm {
        let minutes = (Utc::now() - before).num_minutes().max(0);
        format!("--config.minimumReleaseAge={minutes}")
    } else {
        before_flag(before)
    };
    let mut args = vec!["update"];
    args.extend(names);
    if lock_only {
        args.push(if pnpm {
            "--lockfile-only"
        } else {
            "--package-lock-only"
        });
    }
    args.extend(["--ignore-scripts", &limit]);
    args.into_iter().map(String::from).collect()
}

pub(super) fn before_flag(before: DateTime<Utc>) -> String {
    format!(
        "--before={}",
        before.to_rfc3339_opts(SecondsFormat::Secs, true)
    )
}

/// Setzt Crates, die seit `old` neu und zu jung sind, auf eine reife Version.
pub(super) fn pin_crates<R: DirRunner>(
    runner: &R,
    dir: &Path,
    inspector: &Inspector<'_>,
    old: &[LockedPackage],
    locked: impl Fn() -> Vec<LockedPackage>,
) -> Result<(), DepsError> {
    const ROUNDS: usize = 4;
    let mut stuck: BTreeSet<(String, String)> = BTreeSet::new();
    for _ in 0..ROUNDS {
        let held = inspector
            .judge(&added(old, &locked()), old)
            .map_err(unreachable_registry)?;
        let open: Vec<Held> = held
            .into_iter()
            .filter(|h| matches!(h.reason, HoldReason::TooYoung { .. }))
            .filter(|h| !stuck.contains(&(h.name.clone(), h.version.clone())))
            .collect();
        if open.is_empty() {
            break;
        }
        for h in open {
            let current = locked();
            if !current
                .iter()
                .any(|p| p.name == h.name && p.version == h.version)
            {
                continue; // Eine andere Festlegung hat sie schon ersetzt.
            }
            // `instead` ist die Korrektur, wenn es um eine Lücke geht.
            let mut choices: Vec<String> = h.instead.iter().cloned().collect();
            for choice in inspector
                .choices(&h.ecosystem, &h.name, &h.version, None, None)
                .map_err(unreachable_registry)?
            {
                if !choices.contains(&choice) {
                    choices.push(choice);
                }
            }
            if !safe_pkg_arg(&h.name) || !safe_pkg_arg(&h.version) {
                stuck.insert((h.name, h.version));
                continue;
            }
            let spec = format!("{}@{}", h.name, h.version);
            let pinned = choices.iter().any(|version| {
                safe_pkg_arg(version)
                    && run(
                        runner,
                        dir,
                        "cargo",
                        &["update", &spec, "--precise", version],
                        false,
                    )
                    .is_ok()
            });
            if !pinned {
                stuck.insert((h.name, h.version));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lehnt_schalter_als_paketnamen_ab() {
        assert!(check_package_names("npm", &["lodash", "@scope/pkg"]).is_ok());
        for bad in ["", "--registry=https://evil.example", "-g", "a b", "a\nb"] {
            assert!(
                check_package_names("npm", &[bad]).is_err(),
                "sollte abgelehnt werden: {bad:?}"
            );
        }
    }
}
