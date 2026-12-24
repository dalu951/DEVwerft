//! Fundstellen im ganzen Projekt, ohne Modell: Wo wird das Paket genutzt, wo
//! steht noch eine alte Schreibweise, und wo wurde eine Prüfung stummgeschaltet?

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::care::Ecosystem;
use crate::git::{FileSince, overlooked};
use crate::harness::shorten;

/// Mehr Stellen werden nicht aufgehoben, nur gezählt.
pub(super) const KEPT: usize = 200;
const MAX_FILE: u64 = 1024 * 1024;
const MAX_TEXT: usize = 200;
const SKIP: [&str; 12] = [
    ".git",
    "node_modules",
    "target",
    "vendor",
    "dist",
    "build",
    ".svelte-kit",
    ".next",
    ".venv",
    "venv",
    "__pycache__",
    ".yarn",
];
const LOCKS: [&str; 8] = [
    "Cargo.lock",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "uv.lock",
    "poetry.lock",
    "bun.lock",
];
/// Schalten eine Prüfung für eine Stelle ab.
const MUTES: [&str; 8] = [
    "@ts-ignore",
    "@ts-expect-error",
    "@ts-nocheck",
    "eslint-disable",
    "#[allow(",
    "#![allow(",
    "# type: ignore",
    "# noqa",
];
/// Skripte, die DEVwerft als Prüfung startet.
const SCRIPTS: [&str; 5] = ["check", "typecheck", "lint", "test", "build"];

/// Eine Zeile im Projekt.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finds {
    pub hits: Vec<Hit>,
    /// Alle Stellen, auch die nicht aufgehobenen.
    pub total: usize,
    pub files: usize,
}

/// Geht jede Textdatei durch, die Git nicht ausschließt oder trotzdem kennt und die
/// nicht in `aside` steht.
fn scan(root: &Path, aside: &[String], wanted: impl Fn(&str, &str) -> bool) -> Finds {
    let mut finds = Finds::default();
    let mut files: BTreeSet<PathBuf> = ignore::WalkBuilder::new(root)
        .hidden(false)
        .parents(false)
        .git_global(false)
        .filter_entry(|e| {
            e.depth() == 0
                || !e.file_type().is_some_and(|t| t.is_dir())
                || !SKIP.contains(&e.file_name().to_string_lossy().as_ref())
        })
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(|e| e.into_path())
        .collect();
    files.extend(overlooked(root, &files, &SKIP));
    files.retain(|file| {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        !LOCKS.contains(&name.as_ref()) && file.metadata().is_ok_and(|m| m.len() <= MAX_FILE)
    });
    for file in files {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let path = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        if aside.contains(&path) {
            continue;
        }
        let mut here = false;
        for (at, line) in text.lines().enumerate() {
            if !wanted(&path, line) {
                continue;
            }
            here = true;
            finds.total += 1;
            if finds.hits.len() < KEPT {
                finds.hits.push(Hit {
                    path: path.clone(),
                    line: at + 1,
                    text: shorten(line.trim(), MAX_TEXT),
                });
            }
        }
        finds.files += usize::from(here);
    }
    finds
}

/// Alle Stellen, die das Paket `name` nennen oder einbinden.
pub fn uses(root: &Path, aside: &[String], dir: &str, ecosystem: Ecosystem, name: &str) -> Finds {
    let quoted = regex::escape(name);
    // `zod` in Anführungszeichen, auch mit Unterpfad.
    let node = Regex::new(&format!(r#"["'`]{quoted}(/[^"'`]*)?["'`@]"#)).expect("Muster");
    let plain = Regex::new(&format!(r"(?i)(^|[^\w@/.-]){quoted}($|[^\w/.-])")).expect("Muster");
    let modules = match ecosystem {
        Ecosystem::Cargo => vec![name.replace('-', "_")],
        Ecosystem::Python => python_modules(&root.join(dir), name),
        _ => Vec::new(),
    };
    let any = modules
        .iter()
        .map(|m| regex::escape(m))
        .collect::<Vec<_>>()
        .join("|");
    let code = match ecosystem {
        Ecosystem::Cargo => Regex::new(&format!(r"\b({any})(::|!)|\b(use|crate)\s+({any})\b")),
        _ => Regex::new(&format!(
            r"^\s*(import|from)\s+(.*,\s*)?({any})\b|(^|[^\w.])({any})\."
        )),
    }
    .expect("Muster");
    scan(root, aside, |path, line| {
        let ending = path.rsplit('.').next().unwrap_or_default();
        match (ecosystem, ending) {
            // Fließtext nennt Namen, ohne etwas zu benutzen.
            (_, "md" | "mdx" | "rst" | "txt")
                if !path
                    .rsplit('/')
                    .next()
                    .is_some_and(|f| f.starts_with("requirements")) =>
            {
                false
            }
            (Ecosystem::Cargo, "rs") | (Ecosystem::Python, "py" | "pyi" | "ipynb") => {
                code.is_match(line)
            }
            (Ecosystem::Cargo | Ecosystem::Python, "js" | "ts" | "svelte" | "css" | "html") => {
                false
            }
            (Ecosystem::Cargo | Ecosystem::Python, _) => plain.is_match(line),
            (_, "yml" | "yaml") => plain.is_match(line),
            _ => node.is_match(line),
        }
    })
}

/// Unter welchen Namen ein Python-Paket eingebunden wird, laut seiner
/// Installation: `beautifulsoup4` heißt im Code `bs4`.
fn python_modules(dir: &Path, name: &str) -> Vec<String> {
    let plain = |text: &str| text.to_ascii_lowercase().replace(['-', '.'], "_");
    let mut places = vec![dir.join(".venv/Lib/site-packages")];
    for version in fs::read_dir(dir.join(".venv/lib"))
        .into_iter()
        .flatten()
        .flatten()
    {
        places.push(version.path().join("site-packages"));
    }
    let info = places
        .iter()
        .filter_map(|p| fs::read_dir(p).ok())
        .flatten()
        .flatten()
        .find(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            file.strip_suffix(".dist-info")
                .and_then(|f| f.rsplit_once('-'))
                .is_some_and(|(package, _)| plain(package) == plain(name))
        });
    let mut found = BTreeSet::new();
    if let Some(info) = info {
        for line in fs::read_to_string(info.path().join("RECORD"))
            .unwrap_or_default()
            .lines()
        {
            let file = line.split(',').next().unwrap_or_default();
            let module = match file.split_once('/') {
                Some((folder, _)) => folder,
                None => file.strip_suffix(".py").unwrap_or_default(),
            };
            let named = !module.is_empty()
                && module
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                && module != "__pycache__";
            if named {
                found.insert(module.to_string());
            }
        }
    }
    if found.is_empty() {
        found.insert(plain(name));
    }
    found.into_iter().collect()
}

/// Eine alte Schreibweise, wörtlich gesucht. Am Rand darf kein Wort weitergehen:
/// `validator` steckt sonst auch in `field_validator`.
fn matcher(pattern: &str) -> Option<Regex> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let (first, last) = (pattern.chars().next()?, pattern.chars().last()?);
    let start = if word(first) { r"(?:^|[^\w])" } else { "" };
    let end = if word(last) { r"(?:$|[^\w])" } else { "" };
    Regex::new(&format!("{start}{}{end}", regex::escape(pattern))).ok()
}

/// Stellen, an denen eine der Schreibweisen noch steht.
pub fn leftovers(root: &Path, aside: &[String], patterns: &[String]) -> Finds {
    let known: Vec<Regex> = patterns.iter().filter_map(|p| matcher(p)).collect();
    if known.is_empty() {
        return Finds::default();
    }
    scan(root, aside, |path, line| {
        // Dort steht zu Recht, was früher galt.
        let log = path
            .rsplit('/')
            .next()
            .is_some_and(|f| f.to_ascii_lowercase().starts_with("changelog"));
        !log && known.iter().any(|p| p.is_match(line))
    })
}

/// Prüfungen, die seit Beginn stummgeschaltet oder umgeschrieben wurden.
pub fn muted(files: &[FileSince]) -> Vec<Hit> {
    let mut found = Vec::new();
    for file in files {
        let Some(after) = &file.after else { continue };
        let before = file.before.as_deref().unwrap_or_default();
        for (at, line) in after.lines().enumerate() {
            let new = file.added.contains(&(at as u32 + 1));
            if new && MUTES.iter().any(|m| line.contains(m)) && !before.contains(line.trim()) {
                found.push(Hit {
                    path: file.path.clone(),
                    line: at + 1,
                    text: shorten(line.trim(), MAX_TEXT),
                });
            }
        }
        if file.path.rsplit('/').next() == Some("package.json") {
            let script = |text: &str, name: &str| -> Option<String> {
                let json: Value = serde_json::from_str(text).ok()?;
                Some(json["scripts"][name].as_str()?.to_string())
            };
            for name in SCRIPTS {
                let Some(old) = script(before, name) else {
                    continue;
                };
                let new = script(after, name);
                if new.as_ref() == Some(&old) {
                    continue;
                }
                let start = format!("\"{name}\"");
                let line = after.lines().position(|l| l.trim().starts_with(&start));
                found.push(Hit {
                    path: file.path.clone(),
                    line: line.map_or(1, |at| at + 1),
                    text: format!("{name}: {old} → {}", new.unwrap_or_default()),
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (file, text) in files {
            let file = dir.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        dir
    }

    fn places(finds: &Finds) -> Vec<String> {
        finds
            .hits
            .iter()
            .map(|h| format!("{}:{}", h.path, h.line))
            .collect()
    }

    #[test]
    fn findet_nutzung_in_javascript() {
        let dir = project(&[
            (
                "package.json",
                "{\n\"dependencies\": {\n\"zod\": \"^3.0.0\"\n}}",
            ),
            ("package-lock.json", "\"zod\""),
            (
                "src/a.ts",
                "import { z } from 'zod';\nimport x from 'zod-to-x';\n",
            ),
            ("src/b.svelte", "const z = await import(\"zod/v3\");\n"),
            ("node_modules/zod/index.js", "\"zod\""),
            ("README.md", "nutzt \"zod\""),
            (".github/workflows/ci.yml", "run: npx zod\n"),
        ]);
        let finds = uses(dir.path(), &[], "", Ecosystem::Npm, "zod");
        assert_eq!(
            places(&finds),
            [
                ".github/workflows/ci.yml:1",
                "package.json:3",
                "src/a.ts:1",
                "src/b.svelte:1"
            ]
        );
        assert_eq!((finds.total, finds.files), (4, 4));
    }

    #[test]
    fn versioniertes_in_ignorierten_ordnern_zaehlt_mit() {
        let line = "import 'zod';\n";
        let dir = project(&[
            (".gitignore", "gen/\n"),
            ("gen/a.ts", line),
            ("gen/package-lock.json", "\"zod\""),
            ("node_modules/x/a.ts", line),
        ]);
        crate::git::track_all(dir.path());
        fs::write(dir.path().join("gen/lokal.ts"), line).unwrap();
        let finds = uses(dir.path(), &[], "", Ecosystem::Npm, "zod");
        assert_eq!(places(&finds), ["gen/a.ts:1"]);
    }

    #[test]
    fn findet_nutzung_in_rust() {
        let dir = project(&[
            (
                "Cargo.toml",
                "[dependencies]\nserde-yaml = \"0.8\"\nserde = \"1\"\n",
            ),
            (
                "src/lib.rs",
                "use serde_yaml::Value;\n// serde_yaml ist alt\nlet a = serde_yaml::from_str(x);\nmy_serde_yaml::x();\n",
            ),
        ]);
        let finds = uses(dir.path(), &[], "", Ecosystem::Cargo, "serde-yaml");
        assert_eq!(
            places(&finds),
            ["Cargo.toml:2", "src/lib.rs:1", "src/lib.rs:3"]
        );
    }

    #[test]
    fn python_module_heissen_anders_als_ihr_paket() {
        let record = "bs4/__init__.py,x,1\nbeautifulsoup4-4.1.dist-info/RECORD,,\n";
        let dir = project(&[
            ("requirements.txt", "beautifulsoup4==4.1\n"),
            (
                "a.py",
                "from bs4 import X\nimport os, bs4\nbs4.X()\nself.bs4.y\n",
            ),
            (
                ".venv/lib/python3.12/site-packages/beautifulsoup4-4.1.dist-info/RECORD",
                record,
            ),
        ]);
        let finds = uses(dir.path(), &[], "", Ecosystem::Python, "beautifulsoup4");
        assert_eq!(
            places(&finds),
            ["a.py:1", "a.py:2", "a.py:3", "requirements.txt:1"]
        );
        assert_eq!(
            python_modules(Path::new("/gibt/es/nicht"), "Typing-Ext"),
            ["typing_ext"]
        );
    }

    #[test]
    fn reste_nur_als_ganzes_wort() {
        let dir = project(&[
            (
                "a.py",
                "@validator(\"x\")\n@field_validator(\"x\")\nm.dict()\nm.dict\n",
            ),
            ("CHANGELOG.md", "validator ist weg\n"),
        ]);
        let old = |p: &[&str]| {
            let patterns: Vec<String> = p.iter().map(|p| p.to_string()).collect();
            places(&leftovers(dir.path(), &[], &patterns))
        };
        assert_eq!(old(&["validator"]), ["a.py:1"]);
        assert_eq!(old(&["@validator(", ".dict()"]), ["a.py:1", "a.py:3"]);
        assert!(old(&[]).is_empty() && old(&[""]).is_empty());
    }

    #[test]
    fn neue_ausnahmen_fallen_auf_alte_nicht() {
        let file = |path: &str, before: &str, after: &str, added: &[u32]| FileSince {
            path: path.into(),
            before: Some(before.into()),
            after: Some(after.into()),
            added: added.to_vec(),
        };
        let found = muted(&[
            file(
                "a.ts",
                "// eslint-disable-next-line x\na\n",
                "// @ts-ignore\nb\n  // eslint-disable-next-line x\n",
                &[1, 2, 3],
            ),
            file(
                "package.json",
                r#"{"scripts":{"test":"vitest","dev":"vite"}}"#,
                "{\"scripts\":{\n\"test\":\"true\",\"dev\":\"x\"}}",
                &[1, 2],
            ),
        ]);
        let shown: Vec<_> = found.iter().map(|h| (h.line, h.text.as_str())).collect();
        assert_eq!(shown, [(1, "// @ts-ignore"), (2, "test: vitest → true")]);
    }
}
