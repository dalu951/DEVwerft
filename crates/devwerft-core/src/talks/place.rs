//! Ordnet Befunde in den Diff ein: Git-Dienste nehmen Kommentare nur an Zeilen
//! an, die dort zu sehen sind, und manche wollen auch die Zeile im alten Stand
//! wissen.

use std::collections::HashMap;
use std::path::Path;

use crate::care::git_command;
use crate::forge::{InlineComment, LineComment};
use crate::process::HeldOutput;

/// Zeilen einer Datei, die im Diff vorkommen: neue Nummer zu alter Nummer,
/// `None` bei hinzugefügten.
#[derive(Default)]
struct File {
    old_path: String,
    lines: HashMap<u32, Option<u32>>,
}

/// Kommentare, deren Zeile im Diff steht. Die übrigen fallen weg, sie stehen in
/// der Übersicht.
pub fn place(diff: &str, comments: &[InlineComment]) -> Vec<LineComment> {
    let files = read(diff);
    comments
        .iter()
        .filter_map(|c| {
            let path = c.path.trim_start_matches("./");
            let file = files.get(path)?;
            Some(LineComment {
                path: path.to_string(),
                old_path: file.old_path.clone(),
                line: c.line,
                old_line: *file.lines.get(&c.line)?,
                body: c.body.clone(),
            })
        })
        .collect()
}

/// Wie [`place`], mit dem Diff von `head_sha` gegenüber dem Ziel des Pull
/// Requests, wie ihn [`crate::review::GitPrSource`] zuletzt geholt hat.
pub fn place_in(
    root: &Path,
    number: u64,
    head_sha: &str,
    comments: &[InlineComment],
) -> Result<Vec<LineComment>, String> {
    if comments.is_empty() {
        return Ok(Vec::new());
    }
    if !head_sha.chars().all(|c| c.is_ascii_hexdigit()) || head_sha.is_empty() {
        return Err(format!("Ungültige Commit-Kennung: {head_sha}"));
    }
    let range = format!("refs/devwerft/review/{number}-base...{head_sha}");
    let output = git_command(root, None)
        .args(["-c", "core.quotePath=false", "diff", "--no-color"])
        .args(["--no-ext-diff", "--no-textconv", "-M", "-U3"])
        .args(["--src-prefix=a/", "--dst-prefix=b/", &range, "--"])
        .held_output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(place(&String::from_utf8_lossy(&output.stdout), comments))
}

fn read(diff: &str) -> HashMap<String, File> {
    let mut files: HashMap<String, File> = HashMap::new();
    let mut old_path = String::new();
    let mut path = String::new();
    // Nächste Zeile alt und neu, und wie viele der Abschnitt noch hat.
    let (mut old, mut new) = (0u32, 0u32);
    let (mut old_left, mut new_left) = (0u32, 0u32);
    for line in diff.lines() {
        if old_left == 0 && new_left == 0 {
            if let Some(name) = line.strip_prefix("--- ") {
                old_path = name_of(name, "a/");
            } else if let Some(name) = line.strip_prefix("+++ ") {
                path = name_of(name, "b/");
            } else if let Some(hunk) = line.strip_prefix("@@ ").and_then(ranges) {
                ((old, old_left), (new, new_left)) = hunk;
            }
            continue;
        }
        let known = match line.as_bytes().first() {
            Some(b'+') => {
                new_left = new_left.saturating_sub(1);
                new += 1;
                Some((new - 1, None))
            }
            Some(b'-') => {
                old_left = old_left.saturating_sub(1);
                old += 1;
                None
            }
            // „\ No newline at end of file“
            Some(b'\\') => None,
            _ => {
                old_left = old_left.saturating_sub(1);
                new_left = new_left.saturating_sub(1);
                old += 1;
                new += 1;
                Some((new - 1, Some(old - 1)))
            }
        };
        if let Some((at, before)) = known.filter(|_| !path.is_empty()) {
            let file = files.entry(path.clone()).or_default();
            // Neue Dateien haben keinen alten Pfad.
            let source = if old_path.is_empty() {
                &path
            } else {
                &old_path
            };
            file.old_path.clone_from(source);
            file.lines.insert(at, before);
        }
    }
    files
}

/// Pfad aus `--- a/pfad`. Leer bei `/dev/null` und bei Namen, die Git nur
/// maskiert ausgibt.
fn name_of(name: &str, prefix: &str) -> String {
    // Hinter Namen mit Leerzeichen setzt Git einen Tabulator.
    name.trim_end_matches('\t')
        .strip_prefix(prefix)
        .unwrap_or_default()
        .to_string()
}

type Range = (u32, u32);

/// `-1,4 +1,6 @@ …` → Start und Länge, alt und neu.
fn ranges(text: &str) -> Option<(Range, Range)> {
    let mut parts = text.split(' ');
    let mut range = |sign: char| {
        let part = parts.next()?.strip_prefix(sign)?;
        let (start, count) = part.split_once(',').unwrap_or((part, "1"));
        Some((start.parse().ok()?, count.parse().ok()?))
    };
    Some((range('-')?, range('+')?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/alt name.rs b/neu name.rs
similarity index 80%
rename from alt name.rs
rename to neu name.rs
--- a/alt name.rs\t
+++ b/neu name.rs\t
@@ -10,4 +10,5 @@ fn x() {
 a
--- b
+++ c
+d
 e
 f
@@ -30 +31 @@
-g
+h
\\ No newline at end of file
diff --git a/weg.rs b/weg.rs
--- a/weg.rs
+++ /dev/null
@@ -1 +0,0 @@
-x
diff --git a/frisch.rs b/frisch.rs
new file mode 100644
--- /dev/null
+++ b/frisch.rs
@@ -0,0 +1,2 @@
+eins
+zwei
";

    fn at(path: &str, line: u32) -> Option<(String, Option<u32>)> {
        let comment = InlineComment {
            path: path.into(),
            line,
            body: "Text".into(),
        };
        place(DIFF, &[comment])
            .pop()
            .map(|c| (c.old_path, c.old_line))
    }

    #[test]
    fn neue_und_unveraenderte_zeilen() {
        let old = || "alt name.rs".to_string();
        assert_eq!(at("neu name.rs", 10), Some((old(), Some(10))));
        assert_eq!(at("neu name.rs", 11), Some((old(), None)));
        assert_eq!(at("neu name.rs", 12), Some((old(), None)));
        assert_eq!(at("neu name.rs", 13), Some((old(), Some(12))));
        assert_eq!(at("./neu name.rs", 14), Some((old(), Some(13))));
        assert_eq!(at("neu name.rs", 31), Some((old(), None)));
        assert_eq!(at("frisch.rs", 2), Some(("frisch.rs".into(), None)));
    }

    #[test]
    fn was_nicht_im_diff_steht_faellt_weg() {
        assert_eq!(at("neu name.rs", 15), None);
        assert_eq!(at("neu name.rs", 9), None);
        assert_eq!(at("alt name.rs", 10), None);
        assert_eq!(at("weg.rs", 1), None);
        assert_eq!(at("frisch.rs", 3), None);
    }
}
