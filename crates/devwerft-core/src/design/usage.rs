//! Prüft, ob ein Projekt sein Design wirklich nutzt: eingebundene Variablen
//! und fest eingetragene Farben, die bei einem Wechsel stehen blieben.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use ignore::WalkBuilder;
use regex::Regex;
use serde::Serialize;

use super::store::DESIGN_DIR;
use crate::git::overlooked;

const MAX_FILES: usize = 5_000;
const MAX_BYTES: u64 = 512 * 1024;
const MAX_LISTED: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileUsage {
    pub path: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// Dateien, die das Aussehen bestimmen (CSS, HTML, Komponenten).
    pub ui_files: usize,
    /// Irgendeine Datei bindet die `tokens.css` oder `tokens.json` ein.
    pub linked: bool,
    /// Fest eingetragene Farben außerhalb des Designs.
    pub hardcoded: usize,
    /// Dateien mit den meisten festen Farben.
    pub files: Vec<FileUsage>,
}

const SKIP: [&str; 5] = ["node_modules", "target", "dist", "build", "vendor"];

static COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?ix) (?: [:,(\s] | [:=]\s*["'] )
            (?: \#(?:[0-9a-f]{8}|[0-9a-f]{6}|[0-9a-f]{3,4})\b
              | (?:rgba?|hsla?|oklch|oklab|hwb)\(\s*[0-9.] )"#,
    )
    .expect("fester Ausdruck")
});

pub fn usage(root: &Path) -> Usage {
    let mut out = Usage::default();
    let mut files: BTreeSet<PathBuf> = WalkBuilder::new(root)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|e| {
            let name = e.file_name().to_string_lossy();
            !(SKIP.contains(&name.as_ref()) || (e.depth() == 1 && name == DESIGN_DIR))
        })
        .build()
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(|e| e.into_path())
        .take(MAX_FILES)
        .collect();
    let design = root.join(DESIGN_DIR);
    let more = overlooked(root, &files, &SKIP).into_iter();
    files.extend(more.filter(|path| !path.starts_with(&design)));
    for path in files.iter().take(MAX_FILES) {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let ui = matches!(
            ext.as_str(),
            "css"
                | "scss"
                | "sass"
                | "less"
                | "html"
                | "htm"
                | "svelte"
                | "vue"
                | "astro"
                | "jsx"
                | "tsx"
        );
        let code = matches!(
            ext.as_str(),
            "js" | "mjs"
                | "ts"
                | "mts"
                | "py"
                | "rs"
                | "go"
                | "dart"
                | "swift"
                | "kt"
                | "java"
                | "php"
                | "rb"
        );
        if !(ui || code) || path.metadata().map_or(true, |m| m.len() > MAX_BYTES) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        out.linked |= text.contains("tokens.css") || text.contains("design/tokens.json");
        if !ui {
            continue;
        }
        out.ui_files += 1;
        let count = text.lines().map(hardcoded).sum();
        if count > 0 {
            out.hardcoded += count;
            let relative = path.strip_prefix(root).unwrap_or(path);
            out.files.push(FileUsage {
                path: relative.to_string_lossy().replace('\\', "/"),
                count,
            });
        }
    }
    out.files
        .sort_by(|a, b| b.count.cmp(&a.count).then(a.path.cmp(&b.path)));
    out.files.truncate(MAX_LISTED);
    out
}

/// Feste Farben einer Zeile. Gezählt wird erst nach dem ersten `:` oder `=`,
/// damit Selektoren wie `#add` und Verweise im Text nicht mitzählen.
fn hardcoded(line: &str) -> usize {
    line.find([':', '='])
        .map_or(0, |at| COLOR.find_iter(&line[at..]).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_feste_farben_und_nur_die() {
        for (line, count) in [
            ("  color: #fff;", 1),
            ("  border: 1px solid #e4e4e7;", 1),
            ("  background: linear-gradient(#abc, rgba(0, 0, 0, .5));", 2),
            ("<div style={{ color: \"#ff0000\" }}>", 1),
            ("<path fill=\"#123456\"/>", 1),
            ("  color: var(--color-text);", 0),
            ("  color: rgb(var(--x));", 0),
            ("#add {", 0),
            ("Siehe Issue #123 im Text", 0),
        ] {
            assert_eq!(hardcoded(line), count, "{line}");
        }
    }

    #[test]
    fn versionierte_dateien_in_ignorierten_ordnern_zaehlen() {
        let dir = tempfile::tempdir().unwrap();
        let write = |file: &str, text: &str| {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(".gitignore", "gen/\ndesign/\n");
        write("gen/a.css", "a { color: #fff }");
        write("design/tokens.css", "a { color: #fff }");
        crate::git::track_all(dir.path());
        write("gen/lokal.css", "a { color: #fff }");
        let found: Vec<String> = usage(dir.path())
            .files
            .into_iter()
            .map(|f| f.path)
            .collect();
        assert_eq!(found, ["gen/a.css"]);
    }
}
