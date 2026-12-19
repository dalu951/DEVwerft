//! Ordnerinhalte für den Dateibaum und die Dateiliste fürs schnelle Öffnen.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde::Serialize;

use super::{FilesError, to_rel};

/// Ein Eintrag im Dateibaum.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Pfad relativ zum Projekt, mit `/` getrennt.
    pub path: String,
    pub dir: bool,
    /// Von `.gitignore` & Co. ausgeschlossen (wird blasser angezeigt).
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
    entries.sort_by(|a, b| {
        b.dir
            .cmp(&a.dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(entries)
}

pub(super) fn all_files(root: &Path, limit: usize) -> Vec<String> {
    let mut files: Vec<String> = walker(root)
        .build()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|entry| to_rel(root, entry.path()))
        .take(limit)
        .collect();
    files.sort();
    files
}
