//! Erkennt, welche Paketverwaltungen ein Repository nutzt.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ecosystem {
    Cargo,
    Npm,
    Pnpm,
    Yarn,
    Go,
    Python,
    Composer,
    Bundler,
}

impl Ecosystem {
    /// Führen die Werkzeuge beim Auflösen womöglich Code des Projekts oder
    /// fremder Pakete aus? Dann arbeiten sie abgeschottet an einer Kopie.
    pub(super) fn needs_probe(self) -> bool {
        matches!(
            self,
            Self::Yarn | Self::Python | Self::Composer | Self::Bundler
        )
    }
}

/// Ein Projekt im Repository: Ökosystem und Ordner relativ zur Wurzel ("" = Wurzel).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub ecosystem: Ecosystem,
    pub dir: String,
}

const MAX_DEPTH: usize = 3;
pub(crate) const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "vendor",
    "dist",
    "build",
    ".git",
    ".svelte-kit",
    ".venv",
    "venv",
];

/// Sucht Manifeste bis drei Ebenen tief. Ein Mitglied eines Workspace
/// (Cargo, npm, uv) ohne eigene Sperrdatei zählt nicht doppelt.
pub fn detect_projects(root: &Path) -> Vec<Project> {
    let mut projects = Vec::new();
    walk(root, root, 0, &mut projects);
    projects.sort_by(|a, b| (&a.dir, a.ecosystem as u8).cmp(&(&b.dir, b.ecosystem as u8)));
    projects
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<Project>) {
    let has = |name: &str| dir.join(name).is_file();
    let rel = relative(root, dir);
    let mut push = |ecosystem| {
        out.push(Project {
            ecosystem,
            dir: rel.clone(),
        })
    };

    // Unterordner ohne eigene Sperrdatei gehören zu einem Workspace weiter oben.
    let top = depth == 0;
    if has("Cargo.toml") && (top || has("Cargo.lock")) {
        push(Ecosystem::Cargo);
    }
    if has("package.json") {
        if has("pnpm-lock.yaml") {
            push(Ecosystem::Pnpm);
        } else if has("yarn.lock") {
            push(Ecosystem::Yarn);
        } else if top || has("package-lock.json") {
            push(Ecosystem::Npm);
        }
    }
    if has("go.mod") {
        push(Ecosystem::Go);
    }
    // Mitglieder eines uv-Workspace stehen in der `uv.lock` weiter oben.
    let member = || {
        let own = ["requirements.txt", "uv.lock", "poetry.lock"];
        let above = dir.ancestors().skip(1).take(depth);
        !own.iter().any(|f| has(f)) && above.into_iter().any(|d| d.join("uv.lock").is_file())
    };
    if (has("pyproject.toml") || has("requirements.txt")) && !member() {
        push(Ecosystem::Python);
    }
    if has("composer.json") {
        push(Ecosystem::Composer);
    }
    if has("Gemfile") || has("gems.rb") {
        push(Ecosystem::Bundler);
    }

    if depth >= MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIP.contains(&name.as_ref())
        })
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for sub in dirs {
        walk(root, &sub, depth + 1, out);
    }
}

pub(super) fn relative(root: &Path, dir: &Path) -> String {
    dir.strip_prefix(root)
        .unwrap_or(dir)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}
