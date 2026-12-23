//! Wie viel Platz Arbeitskopien brauchen und was davon entbehrlich ist.

use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::git::Repo;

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
        total,
        rebuildable,
    }
}

pub(super) fn slim(root: &Path, kept: &[String]) -> io::Result<()> {
    rebuildable(root, kept)
        .iter()
        .try_for_each(fs::remove_dir_all)
}

/// Verweisen folgt die Suche nie: Dahinter liegen fremde Ordner.
fn is_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

fn children(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

fn rebuildable(root: &Path, kept: &[String]) -> Vec<PathBuf> {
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

fn size(path: &Path, without: &[PathBuf], seen: &mut HashSet<(u64, u64)>) -> u64 {
    let mut sum = 0;
    let mut open = vec![path.to_path_buf()];
    while let Some(path) = open.pop() {
        if without.contains(&path) {
            continue;
        }
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if !first_time(&meta, seen) {
            continue;
        }
        sum += occupied(&meta);
        if meta.is_dir() {
            open.extend(children(&path));
        }
    }
    sum
}

/// Dateien mit mehreren Namen (pnpm) belegen den Platz nur einmal.
#[cfg(unix)]
fn first_time(meta: &Metadata, seen: &mut HashSet<(u64, u64)>) -> bool {
    use std::os::unix::fs::MetadataExt;
    seen.insert((meta.dev(), meta.ino()))
}

#[cfg(unix)]
fn occupied(meta: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn first_time(_meta: &Metadata, _seen: &mut HashSet<(u64, u64)>) -> bool {
    true
}

#[cfg(not(unix))]
fn occupied(meta: &Metadata) -> u64 {
    if meta.is_dir() { 0 } else { meta.len() }
}
