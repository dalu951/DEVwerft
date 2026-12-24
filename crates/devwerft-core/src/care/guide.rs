//! Vergleicht die Anleitungen für Agenten mit dem Projekt (ADR-0084): Gibt es
//! die Befehle und Pfade noch, die `AGENTS.md` und Co. nennen? Ein Agent
//! glaubt der Anleitung und probiert sonst Befehle, die ins Leere laufen.
//!
//! Gemeldet wird nur, was sicher fehlt. Platzhalter, erzeugte Dateien und alles
//! Mehrdeutige bleiben außen vor: Falscher Alarm kostet mehr als eine Lücke.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

use crate::git::{GitError, Repo};

const GUIDES: [&str; 3] = ["AGENTS.md", "CLAUDE.md", "GEMINI.md"];
const MAX_SIZE: u64 = 256 * 1024;
/// Endungen, an denen ein Pfad als Datei zu erkennen ist.
const FILE_ENDINGS: [&str; 45] = [
    "rs", "toml", "lock", "js", "mjs", "cjs", "ts", "mts", "tsx", "jsx", "svelte", "vue", "json",
    "yml", "yaml", "md", "mdx", "py", "ipynb", "go", "mod", "php", "rb", "java", "kt", "swift",
    "c", "h", "cpp", "hpp", "cs", "sh", "ps1", "sql", "css", "scss", "html", "txt", "xml", "ini",
    "cfg", "conf", "proto", "tf", "gradle",
];

/// Ein Befehl oder Pfad, den die Anleitung nennt und den es nicht gibt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MissingInGuide {
    /// Anleitung, relativ zur Wurzel.
    pub file: String,
    /// Zeile ab 1.
    pub line: usize,
    pub text: String,
}

/// Prüft alle versionierten Anleitungen des Projekts.
pub fn check_guides(repo: &Repo) -> Result<Vec<MissingInGuide>, GitError> {
    let project = Project::read(repo)?;
    let mut missing: Vec<MissingInGuide> = Vec::new();
    for file in &project.files {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        if !GUIDES.contains(&name) {
            continue;
        }
        let path = project.root.join(file);
        // Verweise wie `CLAUDE.md` → `AGENTS.md` würden alles doppelt nennen.
        let plain = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_SIZE);
        let Some(text) = plain.then(|| fs::read_to_string(&path).ok()).flatten() else {
            continue;
        };
        for (line, text) in read_guide(&text, &project, dir) {
            if !missing.iter().any(|m| m.text == text) {
                missing.push(MissingInGuide {
                    file: file.clone(),
                    line,
                    text,
                });
            }
        }
    }
    Ok(missing)
}

/// Geht die Anleitung durch und nennt, was fehlt.
fn read_guide(text: &str, project: &Project<'_>, dir: &str) -> Vec<(usize, String)> {
    static SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`([^`\n]+)`").expect("Muster"));
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\]\(<?([^)>\s]+)>?[^)]*\)").expect("Muster"));
    let mut out = Vec::new();
    // Zeichen des offenen Blocks und ob darin Befehle stehen.
    let mut block: Option<(String, bool)> = None;
    let mut place = dir.to_string();
    for (i, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        let fence: String = trimmed
            .chars()
            .take_while(|c| trimmed.starts_with(*c) && matches!(c, '`' | '~'))
            .collect();
        if let Some((open, shell)) = &block {
            if fence.len() >= open.len() && fence.starts_with(open.as_str()) {
                block = None;
            } else if *shell {
                let found = project.commands(trimmed, &mut place);
                out.extend(found.into_iter().map(|text| (i + 1, text)));
            }
            continue;
        }
        if fence.len() >= 3 {
            let language = trimmed[fence.len()..].split_whitespace().next();
            let shell = matches!(
                language.unwrap_or("sh").to_lowercase().as_str(),
                "sh" | "bash" | "zsh" | "shell" | "console" | "powershell" | "ps1" | "cmd"
            );
            block = Some((fence, shell));
            place = dir.to_string();
            continue;
        }
        for span in SPAN.captures_iter(line) {
            let span = span[1].trim();
            let found = if span.contains(char::is_whitespace) {
                project.commands(span, &mut dir.to_string())
            } else {
                project.lost_path(span, dir).into_iter().collect()
            };
            out.extend(found.into_iter().map(|text| (i + 1, text)));
        }
        let outside = SPAN.replace_all(line, "``");
        for link in LINK.captures_iter(&outside) {
            let target = link[1].split(['#', '?']).next().unwrap_or_default();
            if target.is_empty() || target.contains(':') || is_placeholder(target) {
                continue;
            }
            if !project.has(target.trim_start_matches('/'), dir) {
                out.push((i + 1, target.to_string()));
            }
        }
    }
    out
}

fn is_placeholder(text: &str) -> bool {
    const SIGNS: [char; 21] = [
        '<', '>', '*', '{', '}', '$', '%', '…', '[', ']', '(', ')', '|', '\\', '"', '\'', '=', '~',
        ',', '^', '&',
    ];
    const PARTS: [&str; 6] = ["...", "NNN", "XXX", "YYYY", "JJJJ", "path/to"];
    const NAMES: [&str; 4] = ["foo", "bar", "example", "beispiel"];
    text.contains(SIGNS)
        || PARTS.iter().any(|p| text.contains(p))
        || text
            .split('/')
            .any(|part| NAMES.contains(&part.split('.').next().unwrap_or(part)))
}

/// Setzt `path` an `dir` an und löst `.` und `..` auf. `None` außerhalb des
/// Projekts.
fn join(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

struct Project<'r> {
    repo: &'r Repo,
    root: std::path::PathBuf,
    /// Versionierte Dateien.
    files: BTreeSet<String>,
    /// Alle Ordner darin.
    dirs: BTreeSet<String>,
    /// Inhalt der Dateien, die Befehle beschreiben, je Dateiname.
    recipes: BTreeMap<&'static str, Vec<String>>,
}

const RECIPES: [(&str, &[&str]); 6] = [
    ("npm", &["package.json"]),
    ("cargo", &["Cargo.toml"]),
    ("composer", &["composer.json"]),
    ("make", &["Makefile", "makefile", "GNUmakefile"]),
    ("just", &["justfile", "Justfile", ".justfile"]),
    (
        "task",
        &[
            "Taskfile.yml",
            "Taskfile.yaml",
            "taskfile.yml",
            "taskfile.yaml",
        ],
    ),
];

impl<'r> Project<'r> {
    fn read(repo: &'r Repo) -> Result<Self, GitError> {
        let root = repo.info()?.root;
        let files: BTreeSet<String> = repo.tracked_files()?.into_iter().collect();
        let mut dirs = BTreeSet::new();
        let mut recipes: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
        for file in &files {
            for (at, _) in file.match_indices('/') {
                dirs.insert(file[..at].to_string());
            }
            let name = file.rsplit('/').next().unwrap_or(file);
            let kind = RECIPES.iter().find(|(_, names)| names.contains(&name));
            if let Some((kind, _)) = kind
                && let Ok(text) = fs::read_to_string(root.join(file))
            {
                recipes.entry(kind).or_default().push(text);
            }
        }
        Ok(Self {
            repo,
            root,
            files,
            dirs,
            recipes,
        })
    }

    /// Gibt es `path`, von `dir` oder von der Wurzel aus gesehen?
    fn has(&self, path: &str, dir: &str) -> bool {
        [dir, ""].iter().any(|start| {
            // Was außerhalb liegt, lässt sich nicht beurteilen.
            let Some(path) = join(start, path) else {
                return true;
            };
            path.is_empty()
                || self.files.contains(&path)
                || self.dirs.contains(&path)
                || self.root.join(&path).exists()
                || self.repo.ignores(&path)
                // Ausgeschlossene Ordner erkennt Git nur mit Schrägstrich.
                || self.repo.ignores(&format!("{path}/"))
                // In einem Submodul sieht dieses Repository nur den Ordner.
                || path
                    .match_indices('/')
                    .any(|(at, _)| self.files.contains(&path[..at]))
        })
    }

    /// `span`, wenn es sicher ein Pfad im Projekt sein soll und fehlt.
    fn lost_path(&self, span: &str, dir: &str) -> Option<String> {
        static SHAPE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^[\w.+-][\w.@+-]*(/[\w.@+-]+)+/?$").expect("Muster"));
        // `src/a.rs:12` nennt eine Zeile.
        let path = span.split(':').next().unwrap_or(span);
        let line_only = span[path.len()..]
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ':' | '-'));
        if !line_only || !SHAPE.is_match(path) || is_placeholder(path) {
            return None;
        }
        let clean = path.trim_start_matches("./").trim_end_matches('/');
        let first = clean.split('/').next().unwrap_or_default();
        let known_start = [dir, ""]
            .iter()
            .filter_map(|start| join(start, first))
            .any(|start| self.dirs.contains(&start));
        let ending = clean.rsplit('/').next().and_then(|n| n.rsplit_once('.'));
        let is_file = ending.is_some_and(|(_, end)| FILE_ENDINGS.contains(&end));
        // `feature/x` und `text/plain` sind keine Pfade, `.ssh/config.json` liegt
        // eher beim Nutzer.
        if !known_start && (!is_file || clean.starts_with('.')) {
            return None;
        }
        // Oft steht nur das Ende eines Pfades da.
        let tail = format!("/{clean}");
        let elsewhere = self
            .files
            .iter()
            .chain(&self.dirs)
            .any(|f| f.ends_with(&tail));
        (!elsewhere && !self.has(clean, dir)).then(|| span.to_string())
    }

    /// Prüft eine Befehlszeile. `place` ist der Ordner, `cd` ändert ihn.
    fn commands(&self, line: &str, place: &mut String) -> Vec<String> {
        static SPLIT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"&&|\|\||[;|]").expect("Muster"));
        let line = line.trim_start_matches(['$', '>']).trim();
        let line = match line.find(" #") {
            Some(at) => &line[..at],
            None => line,
        };
        if line.starts_with('#') {
            return Vec::new();
        }
        let mut out = Vec::new();
        for part in SPLIT.split(line) {
            let words: Vec<&str> = part
                .split_whitespace()
                .skip_while(|w| is_variable(w))
                .collect();
            let Some((program, args)) = words.split_first() else {
                continue;
            };
            if *program == "cd" {
                let Some(target) = args.first().filter(|a| !is_placeholder(a)) else {
                    return out;
                };
                if !self.has(target, place) {
                    out.push(format!("cd {target}"));
                    return out;
                }
                let Some(next) = join(place, target) else {
                    return out;
                };
                *place = next;
                continue;
            }
            if let Some(lost) = self.lost_command(program, args) {
                out.push(lost);
            }
            out.extend(self.lost_script(program, args, place));
            out.extend(
                args.iter()
                    .filter(|a| !a.starts_with('-'))
                    .filter_map(|a| self.lost_path(a, place)),
            );
        }
        let mut seen = BTreeSet::new();
        out.retain(|text| seen.insert(text.clone()));
        out
    }

    /// `python werkzeug.py`, `node bau.mjs`, `bash x.sh`, `./x.sh`
    fn lost_script(&self, program: &str, args: &[&str], place: &str) -> Option<String> {
        let file = match program {
            "python" | "python3" | "node" | "bash" | "sh" | "php" | "ruby" => *args.first()?,
            _ => program.strip_prefix("./")?,
        };
        let named = program.starts_with("./")
            || file
                .rsplit_once('.')
                .is_some_and(|(_, end)| FILE_ENDINGS.contains(&end));
        // Mit Schrägstrich prüft es schon `lost_path`.
        let own = named && !file.starts_with('-') && !is_placeholder(file);
        (own && (!file.contains('/') || program.starts_with("./")) && !self.has(file, place)).then(
            || match program.starts_with("./") {
                true => program.to_string(),
                false => format!("{program} {file}"),
            },
        )
    }

    /// Ein Skript, Ziel oder Paket, das kein Teil des Projekts mehr kennt.
    fn lost_command(&self, program: &str, args: &[&str]) -> Option<String> {
        let texts = |kind: &str| self.recipes.get(kind).map_or(&[][..], Vec::as_slice);
        let usable = |name: &str| !name.starts_with('-') && !is_placeholder(name);
        match program {
            "npm" | "pnpm" | "yarn" | "bun" => {
                let at = args
                    .iter()
                    .position(|a| matches!(*a, "run" | "run-script"))?;
                let name = args[at + 1..].iter().find(|a| !a.starts_with('-'))?;
                // `bun run datei.ts` startet eine Datei.
                let file = program == "bun" && name.contains('.');
                if !usable(name) || file || args.contains(&"--if-present") {
                    return None;
                }
                (!has_script(texts("npm"), name)).then(|| format!("{program} run {name}"))
            }
            "composer" => {
                let name = match args {
                    ["run" | "run-script", name, ..] => name,
                    _ => return None,
                };
                (usable(name) && !has_script(texts("composer"), name))
                    .then(|| format!("composer run {name}"))
            }
            "make" | "just" | "task" => {
                // Mit weiteren Angaben kann es um eine andere Datei gehen.
                if args.iter().any(|a| a.starts_with('-')) {
                    return None;
                }
                let name = args
                    .first()
                    .filter(|a| usable(a) && !a.contains([':', '/']))?;
                (!has_target(program, texts(program), name)).then(|| format!("{program} {name}"))
            }
            "cargo" => self.lost_cargo(args, texts("cargo")),
            _ => None,
        }
    }

    fn lost_cargo(&self, args: &[&str], manifests: &[String]) -> Option<String> {
        const ABOUT_PROJECT: [&str; 11] = [
            "test", "t", "run", "r", "build", "b", "check", "c", "clippy", "bench", "nextest",
        ];
        let command = args.iter().find(|a| !a.starts_with(['+', '-']))?;
        if !ABOUT_PROJECT.contains(command) {
            return None;
        }
        // Nach `--` gehört alles dem gestarteten Programm.
        let own: Vec<&str> = args.iter().copied().take_while(|a| *a != "--").collect();
        let named = |name: &str| {
            let line = Regex::new(&format!(
                r#"(?m)^\s*name\s*=\s*["']{}["']"#,
                regex::escape(name)
            ));
            line.is_ok_and(|line| manifests.iter().any(|text| line.is_match(text)))
        };
        let source = |folder: &str, name: &str| {
            [
                format!("{folder}/{name}.rs"),
                format!("{folder}/{name}/main.rs"),
            ]
            .iter()
            .any(|end| {
                self.files
                    .iter()
                    .any(|f| f == end || f.ends_with(&format!("/{end}")))
            })
        };
        own.windows(2).find_map(|pair| {
            let (flag, name) = (pair[0], pair[1]);
            if name.starts_with('-') || is_placeholder(name) {
                return None;
            }
            let known = match flag {
                "-p" | "--package" => named(name),
                "--test" => named(name) || source("tests", name),
                "--example" => named(name) || source("examples", name),
                "--bench" => named(name) || source("benches", name),
                "--bin" => named(name) || source("src/bin", name),
                _ => return None,
            };
            (!known).then(|| format!("cargo {command} {flag} {name}"))
        })
    }
}

/// `CI=1` vor einem Befehl.
fn is_variable(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn has_script(manifests: &[String], name: &str) -> bool {
    manifests.iter().any(|text| {
        match serde_json::from_str::<serde_json::Value>(text) {
            Ok(json) => json.get("scripts").is_some_and(|s| s.get(name).is_some()),
            // Nicht lesbar heißt nicht, dass es fehlt.
            Err(_) => true,
        }
    })
}

fn has_target(tool: &str, files: &[String], name: &str) -> bool {
    let name = regex::escape(name);
    let (target, open) = match tool {
        "make" => (
            format!(r"(?m)^[^\t#\n]*(^|[\s:]){name}([\s:]|$)"),
            r"(?m)^\s*-?include\s|^[^\t#\n]*%[^\n]*:",
        ),
        "just" => (
            format!(r"(?m)^(alias\s+)?@?{name}\b"),
            r"(?m)^(import|mod)\??\s",
        ),
        _ => (
            format!(r#"(?m)^\s+["']?{name}["']?\s*:|aliases:.*\b{name}\b"#),
            r"(?m)^includes\s*:",
        ),
    };
    let hit = |pattern: &str| {
        Regex::new(pattern).is_ok_and(|p| files.iter().any(|text| p.is_match(text)))
    };
    hit(&target) || hit(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prüft `guide` als `AGENTS.md` in einem Projekt mit `files`.
    fn missing(guide: &str, files: &[(&str, &str)]) -> Vec<(usize, String)> {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repo::init(dir.path()).unwrap();
        let all: Vec<(&str, &str)> = files
            .iter()
            .copied()
            .chain([("AGENTS.md", guide)])
            .collect();
        for (name, text) in &all {
            let file = dir.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        repo.stage(&all.iter().map(|(n, _)| *n).collect::<Vec<_>>())
            .unwrap();
        check_guides(&repo)
            .unwrap()
            .into_iter()
            .map(|m| (m.line, m.text))
            .collect()
    }

    #[test]
    fn nennt_veraltete_befehle_und_pfade_mit_zeile() {
        let guide = "# Anleitung\n\n```bash\nnpm run test   # Tests\nnpm run lint:alt\n\
                     cd web && npm run gibtsnicht\ncargo test -p kern --test alt\n```\n\n\
                     Der Einstieg liegt in `src/alt.ts:12`, siehe [Doku](docs/weg.md#teil).\n\
                     Mit `make sauber` räumst du auf, `python bau.py` baut.\n";
        let found = missing(
            guide,
            &[
                ("package.json", r#"{"scripts": {"test": "vitest"}}"#),
                ("web/package.json", "{}"),
                ("Cargo.toml", "[package]\nname = \"kern\"\n"),
                ("src/neu.ts", ""),
                ("Makefile", "alles: teil\n\techo sauber\n"),
            ],
        );
        let found: Vec<(usize, &str)> = found.iter().map(|(l, t)| (*l, t.as_str())).collect();
        assert_eq!(
            found,
            [
                (5, "npm run lint:alt"),
                (6, "npm run gibtsnicht"),
                (7, "cargo test --test alt"),
                (10, "src/alt.ts:12"),
                (10, "docs/weg.md"),
                (11, "make sauber"),
                (11, "python bau.py"),
            ]
        );
    }

    #[test]
    fn vorhandenes_und_mehrdeutiges_bleibt_still() {
        let guide = "Pfade: `src/neu.ts`, `commands/care.rs`, `src/`, `dist/app.js`, `src/<name>.ts`,\n\
                     `src/*.ts`, `feature/x`, `text/plain`, `@scope/paket`, `owner/repo`, `docs/adr/NNNN-x.md`.\n\
                     Links: [a](https://example.org/x.md), [b](#teil), [c](src/neu.ts), [d](./src).\n\
                     `cargo run -p kern --bin helfer -- --test nichts` und `cargo add -p kern serde`\n\
                     `npm run <skript>`, `npm run lint --if-present`, `npm install`, `CI=1 npm run test`\n\
                     `npx vitest run src/neu.ts`, `just bauen ziel`, `task pruefen`, `make -C web x`, `make alles`\n\
                     `composer run test`, `python -m pytest`, `git push origin main`\n\n\
                     ```json\n{\"a\": \"npm run weg\"}\n```\n\n\
                     ```\n$ cd web\n$ npm run dev\n$ cd ../.. && npm run egal\n```\n\n\
                     ~~~sh\n# npm run kommentar\n./los.sh | tee x\n~~~\n";
        let found = missing(
            guide,
            &[
                (".gitignore", "dist/\n"),
                ("package.json", r#"{"scripts": {"test": "x"}}"#),
                (
                    "web/package.json",
                    r#"{"scripts": {"dev": "x", "egal": "y"}}"#,
                ),
                ("src/neu.ts", ""),
                ("src-tauri/src/commands/care.rs", ""),
                ("src-tauri/src/bin/helfer.rs", ""),
                ("src-tauri/Cargo.toml", "[package]\nname = \"kern\"\n"),
                ("justfile", "bauen ziel=\"x\":\n  echo\n"),
                ("Taskfile.yml", "tasks:\n  pruefen:\n    cmds: []\n"),
                ("Makefile", "alles: teil\n"),
                ("composer.json", r#"{"scripts": {"test": "x"}}"#),
                ("los.sh", ""),
            ],
        );
        assert_eq!(found, []);
    }

    #[test]
    fn anleitung_im_unterordner_gilt_von_dort_aus() {
        let found = missing(
            "",
            &[
                ("app/AGENTS.md", "`src/a.ts`, `src/b.ts`, `docs/c.md`\n"),
                ("app/CLAUDE.md", "`src/b.ts`\n"),
                ("app/src/a.ts", ""),
                ("docs/c.md", ""),
            ],
        );
        assert_eq!(found, [(1, "src/b.ts".to_string())]);
    }
}
