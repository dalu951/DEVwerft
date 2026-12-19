//! Projektsuche über alle nicht ignorierten Textdateien.

use std::fs;
use std::path::Path;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use super::{FilesError, MAX_EDIT_BYTES, looks_binary, to_rel, tree::walker};

/// Höchstens so viele Treffer, damit die Oberfläche flüssig bleibt.
pub const MAX_HITS: usize = 2_000;
/// Treffer-Zeilen werden für die Anzeige gekürzt.
const MAX_LINE_CHARS: usize = 240;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SearchOptions {
    pub query: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    /// Nur Pfade, die diesen Text enthalten (z. B. `src/` oder `.rs`).
    pub path_filter: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SearchHit {
    /// Zeile ab 1.
    pub line: usize,
    /// Spalte ab 1, in Zeichen.
    pub column: usize,
    /// Länge des Treffers in Zeichen.
    pub length: usize,
    /// Zeilentext (gekürzt) und die Trefferstelle darin, in Zeichen.
    pub text: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SearchFile {
    pub path: String,
    pub hits: Vec<SearchHit>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq, Default)]
pub struct SearchResult {
    pub files: Vec<SearchFile>,
    pub total: usize,
    /// Es gäbe mehr Treffer als angezeigt.
    pub truncated: bool,
}

fn build_pattern(options: &SearchOptions) -> Result<Regex, FilesError> {
    let mut source = if options.regex {
        options.query.clone()
    } else {
        regex::escape(&options.query)
    };
    if options.whole_word {
        source = format!(r"\b(?:{source})\b");
    }
    RegexBuilder::new(&source)
        .case_insensitive(!options.case_sensitive)
        .size_limit(1 << 20)
        .build()
        .map_err(|err| FilesError::InvalidPattern(err.to_string()))
}

pub(super) fn search(root: &Path, options: &SearchOptions) -> Result<SearchResult, FilesError> {
    let mut result = SearchResult::default();
    if options.query.is_empty() {
        return Ok(result);
    }
    let pattern = build_pattern(options)?;
    let filter = options.path_filter.trim().to_lowercase();

    let mut paths: Vec<_> = walker(root)
        .build()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|entry| Some((to_rel(root, entry.path())?, entry.into_path())))
        .filter(|(rel, _)| filter.is_empty() || rel.to_lowercase().contains(&filter))
        .collect();
    paths.sort();

    for (rel, path) in paths {
        if fs::metadata(&path)
            .map(|m| m.len() > MAX_EDIT_BYTES)
            .unwrap_or(true)
            || looks_binary(&path)
        {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let mut hits = Vec::new();
        for (index, line) in text.lines().enumerate() {
            for found in pattern.find_iter(line) {
                if found.as_str().is_empty() {
                    continue;
                }
                result.total += 1;
                if result.total > MAX_HITS {
                    result.truncated = true;
                    break;
                }
                hits.push(hit(index + 1, line, found.start(), found.end()));
            }
            if result.truncated {
                break;
            }
        }
        if !hits.is_empty() {
            result.files.push(SearchFile { path: rel, hits });
        }
        if result.truncated {
            result.total = MAX_HITS;
            break;
        }
    }
    Ok(result)
}

/// Baut einen Treffer mit Zeichen- statt Byte-Positionen und kürzt lange Zeilen um die Fundstelle.
fn hit(line: usize, text: &str, start_byte: usize, end_byte: usize) -> SearchHit {
    let column = text[..start_byte].chars().count();
    let length = text[start_byte..end_byte].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let (from, to) = if chars.len() <= MAX_LINE_CHARS {
        (0, chars.len())
    } else {
        let from = column.saturating_sub(40);
        (from, (from + MAX_LINE_CHARS).min(chars.len()))
    };
    let shown: String = chars[from..to].iter().collect();
    let start = column - from;
    let end = (start + length).min(to - from);
    SearchHit {
        line,
        column: column + 1,
        length,
        text: shown,
        start,
        end,
    }
}
