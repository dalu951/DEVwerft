//! Wie viel Platz Arbeitskopien brauchen und was davon entbehrlich ist.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Serialize;

use crate::git::Repo;
use crate::space::{children, discard, is_dir, size};

/// Ordner, die Werkzeuge jederzeit neu anlegen. Gelöscht werden sie nur, wenn
/// Git sie ausschließt.
const REBUILDABLE: [&str; 17] = [
    "node_modules",
    "target",
    "dist",
    "build",
    ".venv",
    "venv",
    "vendor",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".parcel-cache",
    ".gradle",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Space {
    pub name: String,
    pub path: PathBuf,
    /// Belegte Bytes insgesamt.
    pub total: u64,
    /// Davon Pakete und Bauergebnisse.
    pub rebuildable: u64,
}

pub(super) fn measure(name: &str, root: &Path, kept: &[String]) -> Space {
    let mut seen = HashSet::new();
    let dirs = rebuildable(root, kept);
    let rebuildable = dirs.iter().map(|dir| size(dir, &[], &mut seen)).sum();
    let total = size(root, &dirs, &mut seen) + rebuildable;
    Space {
        name: name.to_string(),
        path: root.to_path_buf(),
        total,
        rebuildable,
    }
}

pub(super) fn slim(root: &Path, spare: &[PathBuf]) -> io::Result<()> {
    discard(spare, beside(root))
}

/// Hierhin kommt Entbehrliches, bevor es gelöscht wird. In der Kopie selbst sähe
/// Git es als neue Dateien.
fn beside(root: &Path) -> &Path {
    root.parent().unwrap_or(root)
}

/// Löscht Pakete und Zwischenspeicher, wenn an der Kopie seit `before` niemand
/// mehr gearbeitet hat. Gibt zurück, wie viel Platz das war.
pub(super) fn tidy(root: &Path, kept: &[String], before: SystemTime) -> io::Result<u64> {
    let all = rebuildable(root, kept);
    if !rests(root, &all, before) {
        return Ok(0);
    }
    let certain: Vec<PathBuf> = all.into_iter().filter(|dir| is_certain(dir)).collect();
    if certain.is_empty() {
        return Ok(0);
    }
    let mut seen = HashSet::new();
    let bytes = certain.iter().map(|dir| size(dir, &[], &mut seen)).sum();
    discard(&certain, beside(root))?;
    Ok(bytes)
}

/// Ohne Klick geht nur, was sich nachweislich neu herstellen lässt. In `dist`,
/// `build` und `vendor` legen Menschen auch Eigenes ab.
fn is_certain(dir: &Path) -> bool {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let beside = |names: &[&str]| {
        dir.parent()
            .is_some_and(|parent| names.iter().any(|name| parent.join(name).is_file()))
    };
    match name.as_ref() {
        "node_modules" => beside(&["package.json"]),
        // Unter `src` liegen Pakete, die jemand zum Bearbeiten eingebunden hat.
        ".venv" | "venv" => {
            dir.join("pyvenv.cfg").is_file()
                && !dir.join("src").exists()
                && beside(&["pyproject.toml", "requirements.txt", "Pipfile", "setup.py"])
        }
        "target" => dir.join("CACHEDIR.TAG").is_file(),
        "dist" | "build" | "vendor" => false,
        _ => true,
    }
}

/// Hat hier seit `before` niemand eine Datei geändert, Pakete eingespielt oder
/// den Branch bewegt? Zeiten in der Zukunft gelten als eben erst.
fn rests(root: &Path, packages: &[PathBuf], before: SystemTime) -> bool {
    let old = |path: &Path| {
        path.symlink_metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|time| time < before)
    };
    let moved = Repo::open(root).ok().and_then(|repo| repo.last_moved());
    if !moved.is_some_and(|time| time < before) || !packages.iter().all(|dir| old(dir)) {
        return false;
    }
    let mut open = vec![root.to_path_buf()];
    while let Some(dir) = open.pop() {
        for path in children(&dir) {
            if packages.contains(&path) {
                continue;
            }
            if is_dir(&path) {
                open.push(path);
            } else if !old(&path) {
                return false;
            }
        }
    }
    true
}

/// Was sich in der Kopie löschen lässt, ohne Arbeit zu verlieren.
pub(super) fn rebuildable(root: &Path, kept: &[String]) -> Vec<PathBuf> {
    let Ok(repo) = Repo::open(root) else {
        return Vec::new();
    };
    let kept: Vec<PathBuf> = kept.iter().map(|path| root.join(path)).collect();
    let mut found = Vec::new();
    let mut open = vec![root.to_path_buf()];
    while let Some(dir) = open.pop() {
        for path in children(&dir).into_iter().filter(|p| is_dir(p)) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name == ".git" {
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if REBUILDABLE.contains(&name.as_ref())
                && repo.ignores(&format!("{relative}/"))
                && !kept.iter().any(|file| file.starts_with(&path))
            {
                found.push(path);
            } else {
                open.push(path);
            }
        }
    }
    found
}
