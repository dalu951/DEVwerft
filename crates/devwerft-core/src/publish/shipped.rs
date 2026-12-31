//! Welche fremden Pakete bei den Menschen ankommen (ADR-0162). Ein Bündler, ein
//! Prüfprogramm oder ein Übersetzer hilft beim Bauen, steckt aber nicht in der
//! fertigen Seite. Eine Lücke darin betrifft niemanden, der sie besucht.
//!
//! Die Sperrdatei allein verrät das nicht: Bei gebauten Seiten steht vieles unter
//! `devDependencies`, was trotzdem mit hinausgeht. Deshalb zählt auch, was der
//! eigene Quelltext einbindet. Im Zweifel zählt ein Paket mit.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::prepare::{has_build, only_for_work, readable};
use crate::care::{LOCKS, LockScan, Start, graph, scan_packages};
use crate::git::tracked_below;
use crate::project::Block;

const NPM: &str = "npm";

/// Grundgerüste, die in der fertigen Seite stecken, auch wenn sie der Quelltext
/// nicht beim Namen nennt.
const FRAMEWORKS: [&str; 16] = [
    "@angular/core",
    "@remix-run/react",
    "@sveltejs/kit",
    "alpinejs",
    "astro",
    "gatsby",
    "lit",
    "next",
    "nuxt",
    "preact",
    "react",
    "react-dom",
    "solid-js",
    "svelte",
    "vitepress",
    "vue",
];

/// Reine Werkzeuge. Ein `*` am Ende steht für alles, was so beginnt.
const TOOLS: [&str; 62] = [
    "@angular-devkit/*",
    "@angular/build",
    "@angular/cli",
    "@angular/compiler-cli",
    "@babel/cli",
    "@babel/core",
    "@babel/plugin-*",
    "@babel/preset-*",
    "@biomejs/*",
    "@esbuild/*",
    "@eslint/*",
    "@parcel/*",
    "@playwright/*",
    "@rollup/*",
    "@sveltejs/adapter-*",
    "@sveltejs/vite-plugin-svelte*",
    "@swc/core",
    "@tailwindcss/*",
    "@testing-library/*",
    "@types/*",
    "@typescript-eslint/*",
    "@vitejs/*",
    "@vitest/*",
    "autoprefixer",
    "babel-*",
    "browserslist",
    "concurrently",
    "cross-env",
    "cypress",
    "esbuild",
    "eslint",
    "eslint-*",
    "gulp",
    "http-server",
    "husky",
    "jest",
    "jsdom",
    "less",
    "lightningcss",
    "lint-staged",
    "nodemon",
    "npm-run-all*",
    "parcel",
    "playwright",
    "postcss",
    "postcss-*",
    "prettier",
    "prettier-*",
    "react-scripts",
    "rimraf",
    "rollup",
    "rollup-*",
    "sass",
    "serve",
    "svelte-check",
    "tailwindcss",
    "terser",
    "typescript",
    "vite",
    "vite-*",
    "vitest",
    "webpack*",
];

/// Darin steht Quelltext, der andere Pakete einbindet.
const SOURCES: [&str; 17] = [
    "astro", "cjs", "css", "cts", "htm", "html", "js", "jsx", "less", "mdx", "mjs", "mts", "sass",
    "scss", "svelte", "ts", "tsx",
];

fn is_tool(name: &str) -> bool {
    TOOLS.iter().any(|tool| match tool.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => *tool == name,
    })
}

/// Alle Pakete des Stands in `copy`, die ausgeliefert werden, und was sich davon
/// nicht vergleichen ließ.
pub(super) fn shipped_packages(copy: &Path) -> LockScan {
    let server = Block::of(copy).is_some();
    if !server && !has_build(copy) {
        // Ohne Bauschritt geht nur Eigenes hinaus.
        return LockScan::default();
    }
    let mut scan = scan_packages(copy);
    let Ok(tracked) = tracked_below(copy) else {
        return scan;
    };
    let project = Project::read(copy, &tracked);
    let files: BTreeSet<String> = scan
        .packages
        .iter()
        .filter(|p| p.ecosystem == NPM)
        .map(|p| p.file.clone())
        .collect();
    let shipped: BTreeMap<String, BTreeSet<(String, String)>> = files
        .into_iter()
        .filter_map(|file| {
            let reached = project.reached(copy, &file)?;
            Some((file, reached))
        })
        .collect();
    scan.packages.retain(|p| {
        if only_for_work(&p.file) {
            return false;
        }
        if p.ecosystem != NPM {
            // Fertige Seiten entstehen mit npm, alles andere läuft nur beim Bauen.
            return server;
        }
        match shipped.get(&p.file) {
            Some(reached) => reached.contains(&(p.name.clone(), p.version.clone())),
            None => true,
        }
    });
    scan.unchecked.retain(|u| {
        let name = u.file.rsplit('/').next().unwrap_or_default();
        let node = name == "package.json" || name == "bun.lockb" || LOCKS.contains(&name);
        !only_for_work(&u.file) && (server || node || u.file.starts_with(".git/"))
    });
    scan
}

/// Ein Paket, das ein eigenes Manifest nennt.
struct Direct {
    /// Ordner des Manifests.
    dir: String,
    name: String,
    /// Der echte Name bei `"alt": "npm:echt@1"`.
    real: Option<String>,
    dev: bool,
}

struct Project {
    direct: Vec<Direct>,
    /// Aller eigene Quelltext, der ausgeliefert werden kann.
    text: String,
}

impl Project {
    fn read(copy: &Path, tracked: &[String]) -> Self {
        let mut direct = Vec::new();
        let mut scripts = String::new();
        for file in tracked {
            let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
            if name != "package.json" || only_for_work(file) || in_modules(file) {
                continue;
            }
            let manifest: serde_json::Value = readable(copy, file)
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default();
            for (kind, dev) in [
                ("dependencies", false),
                ("optionalDependencies", false),
                ("peerDependencies", false),
                ("devDependencies", true),
            ] {
                for (name, version) in manifest[kind].as_object().into_iter().flatten() {
                    let real = version.as_str().and_then(|v| v.strip_prefix("npm:"));
                    direct.push(Direct {
                        dir: dir.into(),
                        name: name.clone(),
                        real: real.map(|r| match r.rfind('@') {
                            Some(at) if at > 0 => r[..at].into(),
                            _ => r.into(),
                        }),
                        dev,
                    });
                }
            }
            for (name, script) in manifest["scripts"].as_object().into_iter().flatten() {
                if name != "start" {
                    scripts.push_str(script.as_str().unwrap_or_default());
                    scripts.push(' ');
                }
            }
        }
        let called: BTreeSet<&str> = scripts
            .split_whitespace()
            .map(|word| word.trim_matches(['"', '\'']).trim_start_matches("./"))
            .collect();
        let mut text = String::new();
        for file in tracked {
            if is_source(file) && !called.contains(file.as_str()) {
                for line in readable(copy, file).unwrap_or_default().lines() {
                    // Angaben für den Übersetzer kommen nie in die Seite.
                    let line = line.trim_start();
                    if !line.starts_with("///") && !line.starts_with("import type ") {
                        text.push_str(line);
                        text.push('\n');
                    }
                }
            }
        }
        Self { direct, text }
    }

    /// Bindet der eigene Quelltext das Paket ein? Etwa `"p"`, `'p/teil'`, `~p` in
    /// Stilvorlagen oder `node_modules/p/` in einer Seite.
    fn uses(&self, name: &str) -> bool {
        self.text.match_indices(name).any(|(at, _)| {
            let before = &self.text[..at];
            let after = self.text[at + name.len()..].chars().next();
            (before.ends_with(['"', '\'', '`', '~']) || before.ends_with("node_modules/"))
                && after.is_some_and(|c| "\"'`/?".contains(c))
        })
    }

    /// Was von der Sperrdatei `file` ausgeliefert wird. `None`, wenn sich das nicht
    /// sagen lässt.
    fn reached(&self, copy: &Path, file: &str) -> Option<BTreeSet<(String, String)>> {
        let graph = graph(file, &readable(copy, file)?)?;
        let home = file.rsplit_once('/').map_or("", |(dir, _)| dir);
        let mut starts = Vec::new();
        let mut known = false;
        for direct in &self.direct {
            let dir = match home {
                "" => direct.dir.as_str(),
                _ if direct.dir == home => "",
                _ => match direct.dir.strip_prefix(&format!("{home}/")) {
                    Some(dir) => dir,
                    None => continue,
                },
            };
            known = true;
            let plain = !direct.dev && !is_tool(&direct.name);
            if plain || FRAMEWORKS.contains(&direct.name.as_str()) || self.uses(&direct.name) {
                let names = [Some(&direct.name), direct.real.as_ref()];
                starts.extend(names.into_iter().flatten().map(|name| Start {
                    dir: dir.into(),
                    name: name.clone(),
                }));
            }
        }
        // Eine Sperrdatei ohne lesbares Manifest daneben: lieber alles.
        known.then(|| graph.reach(&starts, is_tool))
    }
}

fn in_modules(file: &str) -> bool {
    file.split('/').any(|part| part == "node_modules")
}

/// Quelltext der Seite oder des Servers, keine Einstellungen, Prüfungen und Hilfen.
fn is_source(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or_default();
    let extension = name.rsplit('.').next().unwrap_or_default();
    let aside =
        file.split('/').rev().skip(1).any(|dir| {
            ["__tests__", "e2e", "node_modules", "test", "tests", "tools"].contains(&dir)
        });
    SOURCES.contains(&extension)
        && !aside
        && !only_for_work(file)
        && !file.starts_with("scripts/")
        && !name.starts_with('.')
        && ![".config.", ".test.", ".spec.", ".d.ts", ".d.mts", ".d.cts"]
            .iter()
            .any(|part| name.contains(part))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::{Value, json};

    use super::*;
    use crate::git::track_all;

    fn shipped(files: &[(&str, String)]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        track_all(dir.path());
        let mut names: Vec<String> = shipped_packages(dir.path())
            .packages
            .into_iter()
            .map(|p| p.name)
            .collect();
        names.sort();
        names
    }

    fn lock(packages: Value) -> String {
        let mut all = json!({ "": {} });
        for (name, needs) in packages.as_object().unwrap() {
            all[format!("node_modules/{name}")] =
                json!({ "version": "1.0.0", "dev": true, "dependencies": needs });
        }
        json!({ "lockfileVersion": 3, "packages": all }).to_string()
    }

    #[test]
    fn grundgeruest_und_eingebundenes_zaehlen_werkzeuge_nicht() {
        let manifest = json!({
            "scripts": { "build": "node bauen.js && vite build" },
            "devDependencies": {
                "svelte": "1", "vite": "1", "chart": "1", "schrift": "1", "hilfe": "1",
                "typen": "1", "pruefen": "1", "esbuild": "1",
            },
        });
        let lock = lock(json!({
            "svelte": { "innen": "1", "esbuild": "1" }, "innen": {}, "vite": { "tief": "1" },
            "tief": {}, "chart": {}, "schrift": {}, "hilfe": {}, "typen": {}, "pruefen": {},
            "esbuild": { "tiefer": "1" }, "tiefer": {},
        }));
        let names = shipped(&[
            ("package.json", manifest.to_string()),
            ("package-lock.json", lock),
            (
                "src/a.ts",
                "import type { T } from \"typen\";\nconst c = await import('chart/teil');".into(),
            ),
            ("src/a.css", "@import \"~schrift/schrift.css\";".into()),
            ("bauen.js", "import hilfe from \"hilfe\";".into()),
            ("vite.config.js", "import hilfe from \"hilfe\";".into()),
            ("src/a.test.ts", "import p from \"pruefen\";".into()),
            ("tests/b.js", "import p from \"pruefen\";".into()),
        ]);
        assert_eq!(names, ["chart", "innen", "schrift", "svelte"]);
    }

    #[test]
    fn im_zweifel_zaehlt_alles() {
        let manifest = json!({ "scripts": { "build": "b" }, "devDependencies": { "vite": "1" } });
        // Ohne lesbares Manifest neben der Sperrdatei.
        let names = shipped(&[
            ("package.json", manifest.to_string()),
            ("teil/package-lock.json", lock(json!({ "vite": {} }))),
        ]);
        assert_eq!(names, ["vite"]);
        // Was für die Seite angegeben ist, aber nirgends vorkommt.
        let manifest =
            json!({ "scripts": { "build": "b" }, "dependencies": { "fern": "1", "vite": "1" } });
        let names = shipped(&[
            ("package.json", manifest.to_string()),
            ("package-lock.json", lock(json!({ "vite": {}, "fern": {} }))),
        ]);
        assert_eq!(names, ["fern"]);
    }

    #[test]
    fn umbenannte_pakete_und_teilprojekte() {
        let root = json!({ "scripts": { "build": "b" }, "workspaces": ["app"] });
        let app = json!({ "devDependencies": { "alt": "npm:echt@^1", "neu": "npm:@a/b" } });
        let lock = json!({ "lockfileVersion": 3, "packages": {
            "": {},
            "app": { "devDependencies": app["devDependencies"] },
            "node_modules/alt": { "name": "echt", "version": "1.0.0" },
            "app/node_modules/neu": { "name": "@a/b", "version": "1.0.0" },
            "node_modules/rest": { "version": "1.0.0" },
        }});
        let names = shipped(&[
            ("package.json", root.to_string()),
            ("app/package.json", app.to_string()),
            ("package-lock.json", lock.to_string()),
            (
                "app/src/x.js",
                "import a from \"alt\"; import n from 'neu';".into(),
            ),
        ]);
        assert_eq!(names, ["@a/b", "echt"]);
    }
}
