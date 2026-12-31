//! Schließt bekannte Lücken ohne Agenten (ADR-0114): hebt betroffene Pakete auf
//! die Version, die sie behebt, samt den Paketen, die nur gemeinsam steigen. Ob
//! die neuen Versionen bleiben dürfen, prüfen danach Schranke und Tests.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::raise::{Want, can_raise, manifests_naming, raise};
use super::refresh::{refresh, unreachable_registry};
use super::{Inspector, same};
use crate::care::deps::DepsError;
use crate::care::ecosystem::{Project, detect_projects};
use crate::care::lockfiles::{LockedPackage, locked_in};
use crate::care::security::version_key;
use crate::care::tool::DirRunner;

/// Hebt an, was sich anheben lässt. Was nicht geht, bleibt, wie es war. Ein
/// Fehler heißt nur, dass sich nicht feststellen ließ, was offen ist.
pub fn close_holes<R: DirRunner>(
    root: &Path,
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<(), DepsError> {
    for project in detect_projects(root) {
        let dir = root.join(&project.dir);
        let open = |locked: &[LockedPackage]| inspector.fixes(locked).map_err(unreachable_registry);
        let locked = locked_in(&dir);
        let fixes = open(&locked)?;
        if fixes.is_empty() {
            continue;
        }
        if can_raise(project.ecosystem) {
            let mut groups = Vec::new();
            for ((_, name), fixed) in &fixes {
                let group = family(root, &project, &locked, name, fixed, inspector)?;
                if !group.is_empty() {
                    groups.push(group);
                }
            }
            let all = highest(&groups);
            if !all.is_empty()
                && raise(root, &project, &all, runner, inspector).is_err()
                && groups.len() > 1
            {
                // Eines, das nicht passt, soll die anderen nicht aufhalten.
                for group in &groups {
                    let _ = raise(root, &project, group, runner, inspector);
                }
            }
        }
        // Was nur mitgezogen wird, steigt im erlaubten Bereich.
        if !open(&locked_in(&dir))?.is_empty() {
            let _ = refresh(root, &project, runner, inspector, &super::Scope::default());
        }
    }
    Ok(())
}

/// Je Paket die höchste verlangte Version.
fn highest(groups: &[Vec<Want>]) -> Vec<Want> {
    let mut best: BTreeMap<&str, &str> = BTreeMap::new();
    for want in groups.iter().flatten() {
        let target = best.entry(&want.name).or_insert(&want.target);
        if version_key(&want.target) > version_key(target) {
            *target = &want.target;
        }
    }
    best.into_iter()
        .map(|(name, target)| Want {
            name: name.into(),
            target: target.into(),
        })
        .collect()
}

/// Das Paket mit der Lücke und seine Geschwister, soweit ein Manifest sie
/// nennt: `vitest` und `@vitest/coverage-v8` erscheinen unter derselben Nummer
/// und verlangen einander genau in dieser.
fn family(
    root: &Path,
    project: &Project,
    locked: &[LockedPackage],
    name: &str,
    fixed: &str,
    inspector: &Inspector<'_>,
) -> Result<Vec<Want>, DepsError> {
    let versions = |name: &str| -> BTreeSet<&str> {
        locked
            .iter()
            .filter(|p| p.name == name)
            .map(|p| p.version.as_str())
            .collect()
    };
    // Bei mehreren Versionen ist offen, welche davon das Manifest meint.
    let current = versions(name);
    if current.len() != 1 {
        return Ok(Vec::new());
    }
    let related: BTreeSet<&LockedPackage> = locked
        .iter()
        .filter(|p| p.name == name || stem(&p.name) == stem(name))
        .filter(|p| versions(&p.name) == current)
        .collect();
    let mut wants = Vec::new();
    for package in related {
        if manifests_naming(root, project, &package.name).is_empty() {
            continue;
        }
        let there = package.name == name
            || inspector
                .newest(&package.ecosystem, &package.name, |r| {
                    same(&r.number, fixed)
                })
                .map_err(unreachable_registry)?
                .is_some();
        if there {
            wants.push(Want {
                name: package.name.clone(),
                target: fixed.into(),
            });
        }
    }
    wants.dedup();
    Ok(wants)
}

/// `vitest` für `vitest` und `@vitest/coverage-v8`, `react` für `react-dom`.
fn stem(name: &str) -> &str {
    let name = name.trim_start_matches('@');
    name.split(['/', '-', '_']).next().unwrap_or(name)
}
