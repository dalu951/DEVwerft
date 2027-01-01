//! Projektweites Suchen & Ersetzen über alle nicht ignorierten Textdateien.

use std::fs;
use std::path::Path;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use super::{FilesError, MAX_EDIT_BYTES, ProjectFiles, looks_binary, tree::searchable};
use crate::storage::{with_path_lock, write_atomic};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ReplaceOptions {
    pub query: String,
    pub replacement: String,
    pub case_sensitive: bool,
    pub regex: bool,
    /// Optionaler Pfadfilter (wie in der Suche, z. B. `src/` oder `.ts`).
    pub path_filter: String,
    /// Optional begrenzt auf genau diese relativen Dateipfade.
    pub files: Option<Vec<String>>,
    /// Nur zählen, nichts auf die Platte schreiben.
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReplaceFileResult {
    pub path: String,
    pub replacements: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct ReplaceResult {
    pub files: Vec<ReplaceFileResult>,
    pub total_replacements: usize,
    pub dry_run: bool,
}

fn build_pattern(options: &ReplaceOptions) -> Result<Regex, FilesError> {
    let source = if options.regex {
        options.query.clone()
    } else {
        regex::escape(&options.query)
    };
    RegexBuilder::new(&source)
        .case_insensitive(!options.case_sensitive)
        .size_limit(1 << 20)
        .build()
        .map_err(|err| FilesError::InvalidPattern(err.to_string()))
}

impl ProjectFiles {
    pub fn replace(&self, options: &ReplaceOptions) -> Result<ReplaceResult, FilesError> {
        let mut out = ReplaceResult {
            files: Vec::new(),
            total_replacements: 0,
            dry_run: options.dry_run,
        };
        if options.query.is_empty() {
            return Ok(out);
        }
        let pattern = build_pattern(options)?;
        let filter = options.path_filter.trim().to_lowercase();

        let candidates: Vec<(String, std::path::PathBuf)> = match &options.files {
            Some(list) => {
                let mut found = Vec::new();
                for rel in list {
                    let path = self.resolve_writable(rel)?;
                    if path.is_file() {
                        found.push((rel.clone(), path));
                    }
                }
                found
            }
            None => collect_files(self.root(), &filter),
        };

        for (rel, path) in candidates {
            let count = with_path_lock(&path, || -> Result<usize, FilesError> {
                if self.resolve_writable(&rel).is_err() {
                    return Ok(0);
                }
                if fs::metadata(&path)
                    .map(|m| m.len() > MAX_EDIT_BYTES)
                    .unwrap_or(true)
                    || looks_binary(&path)
                {
                    return Ok(0);
                }
                let Ok(text) = fs::read_to_string(&path) else {
                    return Ok(0);
                };
                let count = pattern
                    .find_iter(&text)
                    .filter(|m| !m.as_str().is_empty())
                    .count();
                if count == 0 {
                    return Ok(0);
                }
                if !options.dry_run {
                    let updated = if options.regex {
                        pattern.replace_all(&text, options.replacement.as_str())
                    } else {
                        pattern.replace_all(&text, regex::NoExpand(options.replacement.as_str()))
                    };
                    write_atomic(&path, updated.as_bytes())?;
                }
                Ok(count)
            })?;
            if count > 0 {
                out.total_replacements += count;
                out.files.push(ReplaceFileResult {
                    path: rel,
                    replacements: count,
                });
            }
        }
        Ok(out)
    }
}

fn collect_files(root: &Path, filter: &str) -> Vec<(String, std::path::PathBuf)> {
    let paths: Vec<_> = searchable(root)
        .into_iter()
        .filter(|(rel, _)| filter.is_empty() || rel.to_lowercase().contains(filter))
        .collect();
    paths
}
