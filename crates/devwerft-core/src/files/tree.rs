//! Ordnerinhalte für den Dateibaum und die Dateiliste fürs schnelle Öffnen.

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde::Serialize;

use super::{FilesError, to_rel};
use crate::git::{overlooked, tracked_entries};

/// Ein Eintrag im Dateibaum.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Pfad relativ zum Projekt, mit `/` getrennt.
    pub path: String,
    pub dir: bool,
    /// Von `.gitignore` & Co. ausgeschlossen und nicht versioniert (wird blasser
    /// angezeigt).
    pub ignored: bool,
}

/// Walker mit den Regeln aus `.gitignore`, `.ignore` und globalen Git-Ausnahmen,
/// versteckte Dateien bleiben sichtbar, `.git` selbst nie.
pub(crate) fn walker(start: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(start);
    builder
        .hidden(false)
        .parents(true)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git");
    builder
}

/// Alle Dateien, die der Walker zeigt, dazu versionierte, die `.gitignore`
/// ausschließt (ADR-0096). Relativer und voller Pfad, sortiert.
pub(super) fn searchable(root: &Path) -> Vec<(String, PathBuf)> {
    let mut found: BTreeSet<PathBuf> = walker(root)
        .build()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .map(|entry| entry.into_path())
        .collect();
    found.extend(overlooked(root, &found, &[]));
    let mut files: Vec<_> = found
        .into_iter()
        .filter_map(|path| Some((to_rel(root, &path)?, path)))
        .collect();
    files.sort();
    files
}

pub(super) fn list(root: &Path, dir: &Path) -> Result<Vec<Entry>, FilesError> {
    let visible: HashSet<PathBuf> = walker(dir)
        .max_depth(Some(1))
        .build()
        .filter_map(Result::ok)
        .map(|entry| entry.into_path())
        .collect();

    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        if name == ".git" {
            continue;
        }
        let path = item.path();
        // Links zeigen wie ihr Ziel; Links nach außen lehnt `resolve` beim Öffnen ab.
        let is_dir = fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
        let Some(rel) = to_rel(root, &path) else {
            continue;
        };
        entries.push(Entry {
            ignored: !visible.contains(&path),
            name,
            path: rel,
            dir: is_dir,
        });
    }
    let hidden: Vec<String> = entries
        .iter()
        .filter(|entry| entry.ignored)
        .map(|entry| entry.name.clone())
        .collect();
    if !hidden.is_empty() {
        let tracked = tracked_entries(dir, &hidden);
        for entry in &mut entries {
            entry.ignored &= !tracked.contains(&entry.name);
        }
    }
    entries.sort_by(|a, b| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

pub(super) fn all_files(root: &Path, limit: usize) -> Vec<String> {
    searchable(root)
        .into_iter()
        .map(|(rel, _)| rel)
        .take(limit)
        .collect()
}
