//! Unter welchen Lizenzen stehen die verwendeten Pakete (ADR-0131)? Ein Hinweis,
//! keine Rechtsberatung: Nichts hängt davon ab, und was sich nicht klären lässt,
//! heißt „unklar“.

mod group;
mod sources;
mod texts;

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::lockfiles::{LockedPackage, Unchecked, scan_packages};
pub use group::LicenseGroup;
pub(super) use group::is_standard;
pub use sources::Shelves;
use sources::Sources;
pub use texts::LicenseTexts;

/// Die Lizenz eines Pakets.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PackageLicense {
    pub ecosystem: String,
    pub name: String,
    pub version: String,
    /// Angabe des Pakets, `None` ohne Angabe.
    pub license: Option<String>,
    pub group: LicenseGroup,
    /// Liegt das Paket auf diesem Rechner? Wenn nicht, fehlt die Angabe oft nur deshalb.
    pub installed: bool,
}

/// Alle Pakete eines Projekts nach Gruppen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Licenses {
    /// Zahl der Pakete, die höchstens Name und Lizenztext verlangen.
    pub fine: usize,
    pub duties: Vec<PackageLicense>,
    pub unclear: Vec<PackageLicense>,
    /// Was die Sperrdateien nicht hergeben, fehlt auch hier.
    pub unchecked: Vec<Unchecked>,
}

fn look(sources: &Sources, package: &LockedPackage) -> PackageLicense {
    let folder = sources.folder(package);
    let license = sources.license(package, folder.as_deref());
    PackageLicense {
        ecosystem: package.ecosystem.clone(),
        name: package.name.clone(),
        version: package.version.clone(),
        group: license
            .as_deref()
            .map_or(LicenseGroup::Unclear, group::group),
        license,
        installed: folder.is_some(),
    }
}

/// Liest die Angaben aller Pakete unterhalb von `root`.
pub fn check_licenses(root: &Path, shelves: &Shelves) -> Licenses {
    let scan = scan_packages(root);
    let roots = [root];
    let sources = Sources::new(&roots, &scan.packages, shelves);
    let mut found = Licenses {
        unchecked: scan.unchecked,
        ..Licenses::default()
    };
    // Dasselbe Paket kann in mehreren Sperrdateien stehen.
    let mut all: BTreeSet<PackageLicense> = BTreeSet::new();
    all.extend(scan.packages.iter().map(|package| look(&sources, package)));
    for package in all {
        match package.group {
            LicenseGroup::Fine => found.fine += 1,
            LicenseGroup::Duties => found.duties.push(package),
            LicenseGroup::Unclear => found.unclear.push(package),
        }
    }
    found
}

/// Angaben zu `packages` in derselben Reihenfolge, für die Stückliste.
pub(super) fn licenses_of(
    roots: &[&Path],
    packages: &[&LockedPackage],
    shelves: &Shelves,
) -> Vec<Option<String>> {
    let owned: Vec<LockedPackage> = packages.iter().map(|p| (*p).clone()).collect();
    let sources = Sources::new(roots, &owned, shelves);
    owned
        .iter()
        .map(|package| look(&sources, package).license)
        .collect()
}

/// Stellt die Lizenztexte aller Pakete zusammen, die auf diesem Rechner liegen.
pub fn license_texts(root: &Path, shelves: &Shelves) -> LicenseTexts {
    let scan = scan_packages(root);
    let roots = [root];
    let sources = Sources::new(&roots, &scan.packages, shelves);
    let mut all = LicenseTexts::default();
    for package in &scan.packages {
        let folder = sources.folder(package);
        let license = sources.license(package, folder.as_deref());
        let texts = folder.as_deref().map(texts::find);
        all.add(&package.name, license.as_deref(), texts);
    }
    all
}
