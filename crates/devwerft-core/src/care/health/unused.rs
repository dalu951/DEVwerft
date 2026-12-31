//! Unbenutzter Code. Als unbenutzt gilt nur, was im ganzen Projekt genau
//! einmal vorkommt: dort, wo es entsteht. Auch ein Kommentar oder ein Test, der
//! den Namen nennt, zählt als Benutzung. So fehlt eher ein Fund, als dass
//! einer falsch ist.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::source::{Source, weight};
use super::{Find, Kind, Place};

/// Ordner, deren Dateien ein Rahmenwerk oder ein Mensch direkt aufruft.
const CALLED: [&str; 13] = [
    "bin",
    "scripts",
    "tools",
    "pages",
    "routes",
    "app",
    "api",
    "functions",
    "plugins",
    "middleware",
    "layouts",
    "migrations",
    "hooks",
];
/// Dateien, bei denen das ebenso ist.
const ENTRIES: [&str; 16] = [
    "main",
    "index",
    "app",
    "server",
    "client",
    "cli",
    "worker",
    "sw",
    "service-worker",
    "setup",
    "middleware",
    "instrumentation",
    "proxy",
    "hooks",
    "layout",
    "page",
];

pub fn find(sources: &[Source<'_>], files: &[(String, String)]) -> Vec<Find> {
    let mut words: HashMap<&str, usize> = HashMap::new();
    for (_, text) in files {
        for word in names(text) {
            *words.entry(word).or_default() += 1;
        }
    }
    let libraries = libraries(files);
    let mut finds = Vec::new();
    let lonely = lonely(sources, files, &libraries);
    for (at, source) in sources.iter().enumerate() {
        if lonely.contains(&at) {
            finds.push(Find {
                kind: Kind::Unused,
                places: vec![source.whole()],
                name: None,
                lines: source.size(),
            });
            continue;
        }
        // Eigenschaften einer Komponente setzt, wer sie einbindet.
        let open = called(source.path)
            || source.path.ends_with(".svelte")
            || is_library(source.path, &libraries);
        for found in declarations(source) {
            if words.get(found.name) == Some(&1) && !(found.exported && open) {
                finds.push(Find {
                    kind: Kind::Unused,
                    places: vec![Place {
                        path: source.path.to_string(),
                        from: found.from,
                        to: found.to,
                    }],
                    name: Some(found.name.to_string()),
                    lines: weight(
                        source
                            .code
                            .lines()
                            .skip(found.from - 1)
                            .take(found.to + 1 - found.from),
                    ),
                });
            }
        }
    }
    finds
}

/// Alle Namen im Text. `$name` zählt auch als `name`, so heißt der Wert eines
/// Speichers in Svelte.
fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .flat_map(|word| {
            let bare = word.trim_start_matches('$');
            [Some(bare), (bare.len() < word.len()).then_some(word)]
        })
        .flatten()
        .filter(|word| !word.is_empty())
}

struct Declared<'a> {
    name: &'a str,
    exported: bool,
    from: usize,
    to: usize,
}

/// Was auf oberster Ebene einer Datei entsteht und sich gefahrlos entfernen
/// ließe. Werte, die beim Laden etwas aufrufen, fehlen: Das könnte eine Wirkung
/// haben.
fn declarations<'a>(source: &'a Source<'_>) -> Vec<Declared<'a>> {
    static START: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^\s*(export\s+)?(?:declare\s+)?(?:async\s+|abstract\s+)?(function\s*\*?|class|const\s+enum|const|let|var|interface|type|enum)\s+([A-Za-z_$][\w$]*)",
        )
        .unwrap()
    });
    static FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^[^=]*=\s*(?:async\b\s*)?(?:function\b|\([^()]*\)\s*(?::[^=]+)?=>|[\w$]+\s*=>)",
        )
        .unwrap()
    });
    let lines: Vec<&str> = source.code.lines().collect();
    let mut found = Vec::new();
    let mut at = 0;
    let mut depth = 0i64;
    while at < lines.len() {
        let start = (depth == 0).then(|| START.captures(lines[at])).flatten();
        let from = at;
        depth += turn(lines[at]);
        at += 1;
        let Some(start) = start else { continue };
        while at < lines.len() && (depth > 0 || goes_on(&lines[from..at], lines[at])) {
            depth += turn(lines[at]);
            at += 1;
        }
        let name = start.get(3).map_or("", |m| m.as_str());
        let value = matches!(&start[2], "const" | "let" | "var");
        let body = lines[from..at].join("\n");
        let calls = value && !FUNCTION.is_match(&body) && body.contains(['(', '`']);
        // Mehrere Namen auf einmal (`let a, b`) lassen sich nicht einzeln streichen.
        let several = value && {
            let head = body.split('=').next().unwrap_or_default();
            head.contains(',') && !head.contains(['<', '{', '(', ':'])
        };
        if !name.starts_with('_') && !calls && !several {
            found.push(Declared {
                name,
                exported: start.get(1).is_some(),
                from: from + 1,
                to: at,
            });
        }
    }
    found
}

fn turn(line: &str) -> i64 {
    line.bytes()
        .map(|b| match b {
            b'(' | b'[' | b'{' => 1,
            b')' | b']' | b'}' => -1,
            _ => 0,
        })
        .sum()
}

/// Geht die Anweisung in der nächsten Zeile weiter?
fn goes_on(sofar: &[&str], next: &str) -> bool {
    let open = |line: &str| {
        let line = line.trim_end();
        [
            "=",
            "=>",
            "|",
            "&",
            "?",
            ":",
            "+",
            ",",
            "extends",
            "implements",
        ]
        .iter()
        .any(|end| line.ends_with(end))
    };
    let last = sofar.iter().rev().find(|l| !l.trim().is_empty());
    last.is_some_and(|l| open(l))
        || next
            .trim_start()
            .starts_with(['|', '&', '?', ':', '.', '+', '{', '='])
}

/// Ordner von Paketen, die andere Projekte einbinden. Was sie anbieten, kann
/// überall benutzt werden.
fn libraries(files: &[(String, String)]) -> Vec<(String, bool)> {
    let mut found: Vec<(String, bool)> = files
        .iter()
        .filter_map(|(path, text)| {
            let dir = path.strip_suffix("package.json")?;
            let json: Value = serde_json::from_str(text).ok()?;
            let offers = ["exports", "main", "module", "types", "browser", "svelte"]
                .iter()
                .any(|key| json.get(key).is_some());
            Some((dir.to_string(), offers && json["private"] != true))
        })
        .collect();
    found.sort_by_key(|(dir, _)| std::cmp::Reverse(dir.len()));
    found
}

fn is_library(path: &str, libraries: &[(String, bool)]) -> bool {
    libraries
        .iter()
        .find(|(dir, _)| path.starts_with(dir))
        .is_some_and(|(_, library)| *library)
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.split_once('.').map_or(name, |(stem, _)| stem)
}

/// Ruft jemand die Datei auf, ohne sie einzubinden?
fn called(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut dirs = path.split('/').rev().skip(1).peekable();
    dirs.peek().is_none()
        || dirs.any(|dir| CALLED.contains(&dir))
        || name.starts_with(['+', '_', '['])
        || ENTRIES.contains(&stem(path))
}

/// Dateien, die nirgends genannt werden, als Stelle in `sources`.
fn lonely(
    sources: &[Source<'_>],
    files: &[(String, String)],
    libraries: &[(String, bool)],
) -> HashSet<usize> {
    // Dann entscheidet erst das laufende Programm, was es lädt.
    let dynamic = files.iter().any(|(_, text)| {
        ["import.meta.glob", "require.context", "readdir", "import(`"]
            .iter()
            .any(|how| text.contains(how))
    });
    if dynamic {
        return HashSet::new();
    }
    let mut mentions: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (path, text) in files {
        for word in text.split(|c: char| !(c.is_alphanumeric() || "_$-.".contains(c))) {
            let word = word.trim_start_matches('.');
            let word = word.split_once('.').map_or(word, |(first, _)| first);
            if !word.is_empty() {
                mentions.entry(word).or_default().insert(path);
            }
        }
    }
    let known = |name: &str, own: &str| {
        mentions
            .get(name)
            .is_some_and(|by| by.iter().any(|path| *path != own))
    };
    sources
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            let stem = stem(s.path);
            !called(s.path)
                && !is_library(s.path, libraries)
                && !known(stem, s.path)
                && !known(&dashed(stem), s.path)
        })
        .map(|(at, _)| at)
        .collect()
}

/// `MeinKnopf` heißt in einer Vorlage auch `mein-knopf`.
fn dashed(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !out.is_empty() {
            out.push('-');
        }
        out.extend(c.to_lowercase());
    }
    out
}
