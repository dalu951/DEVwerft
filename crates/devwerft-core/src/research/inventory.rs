//! Bestandsaufnahme vor der Erkundung (Search-First): Was bringt das Projekt
//! schon mit? Sprachen, Abhängigkeiten, Doku und Skills sammelt Devwerft
//! selbst, damit der Agent nicht rät und seine Vorschläge geprüft werden können.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::care::{Ecosystem, detect_projects};

/// So viele Doku-Dateien gehen höchstens in den Auftrag.
const MAX_DOCS: usize = 40;
const DOC_DIRS: &[&str] = &["docs", "doc", "adr"];
const SKIP_DIRS: &[&str] = &["node_modules", "target", "vendor", "dist", "build", ".git"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocEntry {
    /// Pfad relativ zur Projektwurzel.
    pub path: String,
    /// Erste Überschrift, sonst der Dateiname.
    pub title: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Inventory {
    /// Erkannte Ökosysteme mit Ordner, z. B. `cargo (crates/core)`.
    pub stacks: Vec<String>,
    /// Namen aller direkten Abhängigkeiten aus den Manifesten.
    pub dependencies: BTreeSet<String>,
    pub docs: Vec<DocEntry>,
    /// Installierte Skills im gewählten Agenten.
    pub skills_installed: Vec<String>,
    /// Skills, die sich nachinstallieren lassen.
    pub skills_available: Vec<String>,
}

impl Inventory {
    /// Liest Manifeste und Doku im Projekt. Skills kommen getrennt dazu
    /// (siehe [`super::SkillSource`]).
    pub fn collect(root: &Path) -> Self {
        let mut inv = Inventory::default();
        for project in detect_projects(root) {
            let dir = if project.dir.is_empty() {
                root.to_path_buf()
            } else {
                root.join(&project.dir)
            };
            let label = format!("{:?}", project.ecosystem).to_lowercase();
            inv.stacks.push(if project.dir.is_empty() {
                label
            } else {
                format!("{label} ({})", project.dir)
            });
            let deps = match project.ecosystem {
                Ecosystem::Cargo => read(&dir.join("Cargo.toml")).map(|t| cargo_deps(&t)),
                Ecosystem::Npm | Ecosystem::Pnpm | Ecosystem::Yarn => {
                    read(&dir.join("package.json")).map(|t| npm_deps(&t))
                }
                Ecosystem::Go => read(&dir.join("go.mod")).map(|t| go_deps(&t)),
                Ecosystem::Python => {
                    let mut deps = read(&dir.join("requirements.txt"))
                        .map(|t| python_requirements(&t))
                        .unwrap_or_default();
                    if let Some(t) = read(&dir.join("pyproject.toml")) {
                        deps.extend(pyproject_deps(&t));
                    }
                    Some(deps)
                }
                _ => None,
            };
            inv.dependencies.extend(deps.unwrap_or_default());
        }
        inv.stacks.dedup();
        inv.docs = collect_docs(root);
        inv
    }

    /// Ist `name` schon eine Abhängigkeit? Groß-/Kleinschreibung sowie `-`
    /// und `_` zählen nicht (Cargo behandelt beides gleich).
    pub fn has_dependency(&self, name: &str) -> bool {
        let wanted = normalize(name);
        self.dependencies.iter().any(|d| normalize(d) == wanted)
    }
}

fn normalize(name: &str) -> String {
    name.trim().to_lowercase().replace('_', "-")
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// Abhängigkeiten aus einer `Cargo.toml`, ohne TOML-Bibliothek: Abschnitte
/// `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`,
/// `[workspace.dependencies]`, `[target.….dependencies]` sowie
/// `[dependencies.name]`.
pub(crate) fn cargo_deps(text: &str) -> BTreeSet<String> {
    let mut deps = BTreeSet::new();
    let mut in_deps = false;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.starts_with('[') {
            let section = line.trim_matches(|c| c == '[' || c == ']').trim();
            let parts: Vec<&str> = section.split('.').collect();
            in_deps = false;
            if let Some(pos) = parts.iter().position(|p| p.ends_with("dependencies")) {
                if pos + 1 < parts.len() {
                    // [dependencies.serde]
                    deps.insert(parts[pos + 1].trim_matches('"').to_string());
                } else {
                    in_deps = true;
                }
            }
            continue;
        }
        if in_deps && let Some((key, _)) = line.split_once('=') {
            let name = key.trim().split('.').next().unwrap_or("").trim_matches('"');
            if !name.is_empty() {
                deps.insert(name.to_string());
            }
        }
    }
    deps
}

pub(crate) fn npm_deps(text: &str) -> BTreeSet<String> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else {
        return BTreeSet::new();
    };
    [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ]
    .iter()
    .filter_map(|k| json.get(k)?.as_object())
    .flat_map(|m| m.keys().cloned())
    .collect()
}

pub(crate) fn go_deps(text: &str) -> BTreeSet<String> {
    let mut deps = BTreeSet::new();
    let mut block = false;
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or("").trim();
        if line.starts_with("require (") {
            block = true;
        } else if block && line == ")" {
            block = false;
        } else if block {
            if let Some(m) = line.split_whitespace().next() {
                deps.insert(m.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("require ")
            && let Some(m) = rest.split_whitespace().next()
        {
            deps.insert(m.to_string());
        }
    }
    deps
}

fn python_name(spec: &str) -> Option<String> {
    let name: String = spec
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    (!name.is_empty()).then_some(name)
}

pub(crate) fn python_requirements(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty() && !l.starts_with('-'))
        .filter_map(python_name)
        .collect()
}

/// `dependencies = ["httpx>=0.27", …]` aus `[project]` in `pyproject.toml`.
pub(crate) fn pyproject_deps(text: &str) -> BTreeSet<String> {
    let mut deps = BTreeSet::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if !inside {
            if let Some(rest) = t.strip_prefix("dependencies")
                && let Some(rest) = rest.trim_start().strip_prefix('=')
            {
                inside = true;
                collect_quoted(rest, &mut deps);
                if rest.contains(']') {
                    inside = false;
                }
            }
        } else {
            collect_quoted(t, &mut deps);
            if t.contains(']') {
                inside = false;
            }
        }
    }
    deps
}

fn collect_quoted(text: &str, out: &mut BTreeSet<String>) {
    for (i, part) in text.split('"').enumerate() {
        if i % 2 == 1
            && let Some(name) = python_name(part)
        {
            out.insert(name);
        }
    }
}

fn collect_docs(root: &Path) -> Vec<DocEntry> {
    let mut docs = Vec::new();
    for name in [
        "README.md",
        "AGENTS.md",
        "CLAUDE.md",
        "CONTRIBUTING.md",
        "ARCHITECTURE.md",
    ] {
        let path = root.join(name);
        if path.is_file() {
            docs.push(doc_entry(root, &path));
        }
    }
    for dir in DOC_DIRS {
        walk_docs(root, &root.join(dir), 0, &mut docs);
    }
    docs.truncate(MAX_DOCS);
    docs
}

fn walk_docs(root: &Path, dir: &Path, depth: usize, out: &mut Vec<DocEntry>) {
    if depth > 3 || out.len() >= MAX_DOCS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name) && !name.starts_with('.') {
                walk_docs(root, &path, depth + 1, out);
            }
        } else if name.ends_with(".md") && out.len() < MAX_DOCS {
            out.push(doc_entry(root, &path));
        }
    }
}

fn doc_entry(root: &Path, path: &Path) -> DocEntry {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let title = fs::read_to_string(path)
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.strip_prefix('#')
                    .map(|h| h.trim_start_matches('#').trim().to_string())
            })
        })
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        });
    DocEntry { path: rel, title }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_abschnitte_werden_erkannt() {
        let toml = r#"
[package]
name = "x"
version = "1"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json.workspace = true
"ureq" = "3" # Kommentar

[dev-dependencies]
tempfile = "3"

[dependencies.git2]
version = "0.21"

[target.'cfg(unix)'.dependencies]
libc = "0.2"

[features]
default = []
"#;
        let deps = cargo_deps(toml);
        let names: Vec<_> = deps.iter().map(String::as_str).collect();
        assert_eq!(
            names,
            ["git2", "libc", "serde", "serde_json", "tempfile", "ureq"]
        );
    }

    #[test]
    fn npm_go_python() {
        let deps = npm_deps(r#"{"dependencies":{"svelte":"5"},"devDependencies":{"vite":"6"}}"#);
        assert!(deps.contains("svelte") && deps.contains("vite"));
        assert!(npm_deps("kein json").is_empty());

        let go = go_deps(
            "module x\n\nrequire github.com/a/b v1\nrequire (\n  github.com/c/d v2 // indirect\n)\n",
        );
        assert!(go.contains("github.com/a/b") && go.contains("github.com/c/d"));

        let req = python_requirements("# x\nhttpx>=0.27\n-r other.txt\nPyYAML==6\n");
        assert_eq!(req.into_iter().collect::<Vec<_>>(), ["PyYAML", "httpx"]);

        let py = pyproject_deps(
            "[project]\ndependencies = [\n  \"fastapi>=0.1\",\n  \"uvicorn[standard]\",\n]\n",
        );
        assert_eq!(py.into_iter().collect::<Vec<_>>(), ["fastapi", "uvicorn"]);
    }

    #[test]
    fn bestand_aus_einem_projektordner() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(
            root.join("Cargo.toml"),
            "[package]\nname=\"a\"\n[dependencies]\nserde_json = \"1\"\n",
        )
        .unwrap();
        fs::write(root.join("README.md"), "# Mein Projekt\n").unwrap();
        fs::create_dir_all(root.join("docs/adr")).unwrap();
        fs::write(
            root.join("docs/adr/0001-x.md"),
            "intro\n## ADR-0001: Rust\n",
        )
        .unwrap();
        fs::write(root.join("docs/notiz.md"), "ohne Überschrift").unwrap();

        let inv = Inventory::collect(root);
        assert_eq!(inv.stacks, ["cargo"]);
        assert!(inv.has_dependency("serde-json"));
        assert!(inv.has_dependency("Serde_Json"));
        assert!(!inv.has_dependency("tokio"));
        let docs: Vec<_> = inv
            .docs
            .iter()
            .map(|d| (d.path.as_str(), d.title.as_str()))
            .collect();
        assert_eq!(
            docs,
            [
                ("README.md", "Mein Projekt"),
                ("docs/adr/0001-x.md", "ADR-0001: Rust"),
                ("docs/notiz.md", "notiz"),
            ]
        );
    }
}
