//! Erkennt Aufgaben eines Projekts: Skripte aus `package.json`, übliche
//! Cargo-Befehle und Ziele aus dem Makefile.

use std::path::Path;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ScriptSource {
    Npm,
    Cargo,
    Make,
    Just,
    Task,
}

/// Eine startbare Aufgabe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Script {
    /// Eindeutig im Projekt, z. B. `npm:dev`.
    pub id: String,
    pub source: ScriptSource,
    pub name: String,
    /// Befehlszeile, wie sie im Terminal steht.
    pub command: String,
    /// Was das Skript tut (bei npm der Inhalt des Skripts).
    pub detail: String,
    pub program: String,
    pub args: Vec<String>,
    /// Startet vermutlich einen Server mit Vorschau.
    pub dev_server: bool,
}

impl Script {
    fn new(source: ScriptSource, name: &str, program: &str, args: &[&str], detail: String) -> Self {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let prefix = match source {
            ScriptSource::Npm => "npm",
            ScriptSource::Cargo => "cargo",
            ScriptSource::Make => "make",
            ScriptSource::Just => "just",
            ScriptSource::Task => "task",
        };
        Self {
            id: format!("{prefix}:{name}"),
            source,
            name: name.to_string(),
            command: std::iter::once(program.to_string())
                .chain(args.iter().cloned())
                .collect::<Vec<_>>()
                .join(" "),
            detail,
            program: program.to_string(),
            args,
            dev_server: false,
        }
    }
}

/// Alle erkannten Aufgaben im Projektordner, in fester Reihenfolge.
pub fn detect(root: &Path) -> Vec<Script> {
    let mut scripts = npm(root);
    scripts.extend(cargo(root));
    scripts.extend(make(root));
    scripts.extend(just(root));
    scripts.extend(task(root));
    scripts
}

/// Sucht eine Aufgabe nach ihrer ID.
pub fn find(root: &Path, id: &str) -> Option<Script> {
    detect(root).into_iter().find(|s| s.id == id)
}

const SERVER_NAMES: &[&str] = &["dev", "start", "serve", "preview", "storybook", "watch"];
const SERVER_TOOLS: &[&str] = &[
    "vite",
    "next dev",
    "nuxt dev",
    "astro dev",
    "webpack serve",
    "webpack-dev-server",
    "react-scripts start",
    "ng serve",
    "http-server",
    "live-server",
    "parcel",
    "remix dev",
    "svelte-kit dev",
    "storybook dev",
];

fn package_manager(root: &Path) -> &'static str {
    if root.join("bun.lockb").exists() || root.join("bun.lock").exists() {
        "bun"
    } else if root.join("pnpm-lock.yaml").exists() {
        "pnpm"
    } else if root.join("yarn.lock").exists() {
        "yarn"
    } else {
        "npm"
    }
}

fn npm(root: &Path) -> Vec<Script> {
    let Ok(text) = std::fs::read_to_string(root.join("package.json")) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let Some(map) = json.get("scripts").and_then(|s| s.as_object()) else {
        return Vec::new();
    };
    let pm = package_manager(root);
    map.iter()
        .filter_map(|(name, body)| Some((name, body.as_str()?)))
        // Lebenszyklus-Haken laufen von selbst mit, nicht als eigene Aufgabe.
        .filter(|(name, _)| !is_lifecycle(name))
        .map(|(name, body)| {
            let args: Vec<&str> = if pm == "yarn" {
                vec![name]
            } else {
                vec!["run", name]
            };
            let mut script = Script::new(ScriptSource::Npm, name, pm, &args, body.to_string());
            script.dev_server = looks_like_server(name, body);
            script
        })
        .collect()
}

fn is_lifecycle(name: &str) -> bool {
    matches!(
        name,
        "prepare" | "prepublishOnly" | "postinstall" | "preinstall" | "install"
    )
}

fn looks_like_server(name: &str, body: &str) -> bool {
    let body = body.to_lowercase();
    if body.contains(" build") || body.starts_with("build") || body.contains("tauri build") {
        return false;
    }
    let base = name.split(':').next().unwrap_or(name);
    SERVER_NAMES.contains(&base) && !body.contains("tauri")
        || SERVER_TOOLS.iter().any(|tool| contains_word(&body, tool))
}

/// `vite` soll passen, `vitest` nicht.
fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        let edge =
            |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'));
        edge(before) && edge(after)
    })
}

fn cargo(root: &Path) -> Vec<Script> {
    let Ok(manifest) = std::fs::read_to_string(root.join("Cargo.toml")) else {
        return Vec::new();
    };
    let runnable = root.join("src/main.rs").exists() || manifest.contains("[[bin]]");
    let mut list = vec![
        Script::new(
            ScriptSource::Cargo,
            "build",
            "cargo",
            &["build"],
            "Projekt bauen".into(),
        ),
        Script::new(
            ScriptSource::Cargo,
            "test",
            "cargo",
            &["test"],
            "Tests ausführen".into(),
        ),
    ];
    if runnable {
        list.push(Script::new(
            ScriptSource::Cargo,
            "run",
            "cargo",
            &["run"],
            "Programm starten".into(),
        ));
    }
    list.push(Script::new(
        ScriptSource::Cargo,
        "clippy",
        "cargo",
        &["clippy", "--all-targets"],
        "Hinweise von Clippy".into(),
    ));
    list.push(Script::new(
        ScriptSource::Cargo,
        "fmt",
        "cargo",
        &["fmt"],
        "Code formatieren".into(),
    ));
    list
}

fn make(root: &Path) -> Vec<Script> {
    let Some(text) = ["GNUmakefile", "makefile", "Makefile"]
        .iter()
        .find_map(|name| std::fs::read_to_string(root.join(name)).ok())
    else {
        return Vec::new();
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut list = Vec::new();
    for line in text.lines() {
        if line.starts_with(['\t', ' ', '#', '.']) {
            continue;
        }
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        // `x := 1` und `x ::= 1` sind Variablen, keine Ziele.
        if rest.starts_with('=') || rest.starts_with(":=") || head.contains('=') {
            continue;
        }
        for target in head.split_whitespace() {
            let valid = target
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
            if !valid || target.contains('%') || !seen.insert(target.to_string()) {
                continue;
            }
            let detail = rest
                .split_once('#')
                .map(|(_, c)| c.trim_start_matches('#').trim().to_string())
                .unwrap_or_default();
            let mut script = Script::new(ScriptSource::Make, target, "make", &[target], detail);
            script.dev_server = matches!(target, "dev" | "serve" | "start" | "run" | "preview");
            list.push(script);
        }
    }
    list
}

fn just(root: &Path) -> Vec<Script> {
    let text = ["Justfile", "justfile", ".justfile"]
        .into_iter()
        .find_map(|name| std::fs::read_to_string(root.join(name)).ok());
    let Some(text) = text else {
        return Vec::new();
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut list = Vec::new();
    let mut comment = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            comment.clear();
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            comment = rest.trim().to_string();
            continue;
        }
        if line.starts_with([' ', '\t'])
            || trimmed.starts_with(['@', '[', '.'])
            || trimmed.starts_with("set ")
            || trimmed.starts_with("import ")
            || trimmed.starts_with("mod ")
            || trimmed.starts_with("alias ")
        {
            comment.clear();
            continue;
        }
        let Some((head, _)) = trimmed.split_once(':') else {
            comment.clear();
            continue;
        };
        if head.contains(":=") || head.contains('=') {
            comment.clear();
            continue;
        }
        let Some(name) = head.split_whitespace().next() else {
            comment.clear();
            continue;
        };
        let valid = name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        if valid && !name.starts_with('_') && seen.insert(name.to_string()) {
            let mut script = Script::new(
                ScriptSource::Just,
                name,
                "just",
                &[name],
                std::mem::take(&mut comment),
            );
            script.dev_server = matches!(name, "dev" | "serve" | "start" | "run" | "preview");
            list.push(script);
        } else {
            comment.clear();
        }
    }
    list
}

fn task(root: &Path) -> Vec<Script> {
    let text = [
        "Taskfile.yml",
        "Taskfile.yaml",
        "taskfile.yml",
        "taskfile.yaml",
    ]
    .into_iter()
    .find_map(|name| std::fs::read_to_string(root.join(name)).ok());
    let Some(text) = text else {
        return Vec::new();
    };
    let mut in_tasks = false;
    let mut task_indent: Option<usize> = None;
    let mut current: Option<(String, String)> = None;
    let mut seen = std::collections::BTreeSet::new();
    let mut list = Vec::new();
    let flush = |cur: &mut Option<(String, String)>,
                 seen: &mut std::collections::BTreeSet<String>,
                 list: &mut Vec<Script>| {
        if let Some((name, desc)) = cur.take()
            && !name.starts_with('_')
            && seen.insert(name.clone())
        {
            let mut script = Script::new(ScriptSource::Task, &name, "task", &[&name], desc);
            script.dev_server =
                matches!(name.as_str(), "dev" | "serve" | "start" | "run" | "preview");
            list.push(script);
        }
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            flush(&mut current, &mut seen, &mut list);
            in_tasks = trimmed == "tasks:";
            task_indent = None;
            continue;
        }
        if !in_tasks {
            continue;
        }
        let level = *task_indent.get_or_insert(indent);
        if indent == level {
            flush(&mut current, &mut seen, &mut list);
            if let Some(name) = trimmed.strip_suffix(':') {
                let name = name.trim();
                let valid = !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'));
                if valid {
                    current = Some((name.to_string(), String::new()));
                }
            }
        } else if indent > level
            && let Some(desc) = trimmed.strip_prefix("desc:")
            && let Some((_, slot)) = current.as_mut()
        {
            *slot = desc.trim().trim_matches(['"', '\'']).to_string();
        }
    }
    flush(&mut current, &mut seen, &mut list);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, text: &str) {
        std::fs::write(dir.join(name), text).unwrap();
    }

    #[test]
    fn finds_npm_scripts_and_marks_dev_servers() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"scripts":{"dev":"vite dev","build":"vite build","test":"vitest","prepare":"husky","docs":"astro dev --port 4000"}}"#,
        );
        let list = detect(dir.path());
        let names: Vec<_> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["build", "dev", "docs", "test"]);
        let dev = list.iter().find(|s| s.name == "dev").unwrap();
        assert!(dev.dev_server);
        assert_eq!(dev.command, "npm run dev");
        assert_eq!(dev.id, "npm:dev");
        assert!(list.iter().find(|s| s.name == "docs").unwrap().dev_server);
        assert!(!list.iter().find(|s| s.name == "build").unwrap().dev_server);
        assert!(!list.iter().find(|s| s.name == "test").unwrap().dev_server);
    }

    #[test]
    fn uses_the_package_manager_of_the_lockfile() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"scripts":{"dev":"next dev"}}"#,
        );
        write(dir.path(), "pnpm-lock.yaml", "");
        assert_eq!(detect(dir.path())[0].command, "pnpm run dev");
        std::fs::remove_file(dir.path().join("pnpm-lock.yaml")).unwrap();
        write(dir.path(), "yarn.lock", "");
        assert_eq!(detect(dir.path())[0].command, "yarn dev");
        write(dir.path(), "bun.lock", "");
        assert_eq!(detect(dir.path())[0].program, "bun");
    }

    #[test]
    fn tauri_dev_is_not_a_browser_preview() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "package.json",
            r#"{"scripts":{"dev":"tauri dev"}}"#,
        );
        assert!(!detect(dir.path())[0].dev_server);
    }

    #[test]
    fn broken_package_json_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "package.json", "{ kaputt");
        assert!(detect(dir.path()).is_empty());
    }

    #[test]
    fn offers_cargo_commands_and_run_only_for_binaries() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "Cargo.toml", "[package]\nname = \"x\"\n");
        let ids: Vec<_> = detect(dir.path()).into_iter().map(|s| s.id).collect();
        assert_eq!(
            ids,
            ["cargo:build", "cargo:test", "cargo:clippy", "cargo:fmt"]
        );
        std::fs::create_dir(dir.path().join("src")).unwrap();
        write(dir.path(), "src/main.rs", "fn main() {}");
        assert!(find(dir.path(), "cargo:run").is_some());
    }

    #[test]
    fn reads_make_targets_without_variables_and_patterns() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "Makefile",
            "CC := gcc\nX ::= 1\n.PHONY: all test\nall: build ## alles bauen\n\techo all\nbuild test: deps\n%.o: %.c\nserve:\n\tpython -m http.server\nall: again\n",
        );
        let list = detect(dir.path());
        let names: Vec<_> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["all", "build", "test", "serve"]);
        assert_eq!(list[0].detail, "alles bauen");
        assert_eq!(list[0].command, "make all");
        assert!(list[3].dev_server);
    }

    #[test]
    fn empty_folder_has_no_tasks() {
        let dir = tempfile::tempdir().unwrap();
        assert!(detect(dir.path()).is_empty());
        assert!(find(dir.path(), "npm:dev").is_none());
    }

    #[test]
    fn reads_justfile_and_taskfile_recipes() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "Justfile",
            "set shell := [\"bash\", \"-cu\"]\n# Startet lokal\ndev:\n  echo hi\n_helper:\n  echo no\nbuild target:\n  echo b\n",
        );
        write(
            dir.path(),
            "Taskfile.yml",
            "version: '3'\ntasks:\n  test:\n    desc: \"Alle Tests\"\n    cmds:\n      - cargo test\n  _priv:\n    cmds:\n      - echo no\n",
        );
        let list = detect(dir.path());
        let ids: Vec<_> = list.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["just:dev", "just:build", "task:test"]);
        assert_eq!(list[0].detail, "Startet lokal");
        assert!(list[0].dev_server);
        assert_eq!(list[2].detail, "Alle Tests");
        assert_eq!(list[2].command, "task test");
    }
}
