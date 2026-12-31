//! Was in Python-, PHP-, Ruby- und Yarn-Projekten veraltet ist (ADR-0084). Die
//! Antwort kommt aus einem Probelauf an einer Kopie: So nennt die Prüfung genau
//! das, was die Aktualisierung später ändern würde.

use std::collections::BTreeMap;
use std::path::Path;

use super::Inspector;
use super::compatible;
use super::probe::Probe;
use super::refresh::{Bench, unreachable_registry};
use super::worlds::{Limit, World};
use crate::care::deps::{DepsError, Outdated, UpdateKind, check, osv_name, parse_yarn};
use crate::care::ecosystem::Project;
use crate::care::lockfiles::LockedPackage;
use crate::care::security::version_key;
use crate::care::tool::DirRunner;

pub(in crate::care) fn survey<R: DirRunner>(
    root: &Path,
    project: &Project,
    runner: &R,
    inspector: &Inspector<'_>,
) -> Result<Vec<Outdated>, DepsError> {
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
        return Ok(Vec::new());
    };
    if world == World::YarnClassic {
        // Yarn 1 müsste zum Auflösen alle Pakete laden, sein Bericht nicht.
        let out = bench.apart("yarn", &["outdated", "--json"], &[])?;
        return parse_yarn(&check("yarn", out, true)?);
    }
    let old = bench.locked();
    bench.resolve(world, &[], &Limit::default(), &old)?;
    let (before, after) = (newest(&old), newest(&bench.locked()));
    let mut list: Vec<Outdated> = after
        .iter()
        .filter_map(|(name, target)| {
            let current = before.get(name)?;
            (version_key(target) > version_key(current)).then(|| {
                Outdated::new(
                    name.clone(),
                    current.clone(),
                    target.clone(),
                    UpdateKind::Compatible,
                )
            })
        })
        .collect();

    let ecosystem = osv_name(project.ecosystem);
    for name in bench.direct() {
        let (Some(current), Some(reached)) = (before.get(&name), after.get(&name)) else {
            continue;
        };
        let beyond = inspector
            .newest(ecosystem, &name, |r| {
                version_key(&r.number) > version_key(reached)
                    && !compatible(reached, &r.number)
                    && r.published.is_some_and(|at| !inspector.young(at))
            })
            .map_err(unreachable_registry)?;
        if let Some(target) = beyond {
            list.push(Outdated::new(
                name,
                current.clone(),
                target,
                UpdateKind::Major,
            ));
        }
    }
    Ok(list)
}

/// Höchste Version je Paket.
fn newest(list: &[LockedPackage]) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for p in list {
        let best = out
            .entry(p.name.clone())
            .or_insert_with(|| p.version.clone());
        if version_key(&p.version) > version_key(best) {
            *best = p.version.clone();
        }
    }
    out
}
