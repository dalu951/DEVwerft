//! Wer wen braucht, aus den Sperrdateien der JavaScript-Welt (ADR-0162). Daraus
//! ergibt sich, was von den wirklich benutzten Paketen aus erreichbar ist und was
//! nur als Werkzeug dabeiliegt.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::node::{pnpm_key, without_trailing_commas};
use super::split_spec;

#[derive(Debug, Default)]
struct Node {
    name: String,
    version: String,
    /// Unter welchen Namen es andere nennen, bei npm sein Ordner.
    known_as: Vec<String>,
    needs: Vec<String>,
}

/// Die Pakete einer Sperrdatei und ihre Verweise aufeinander.
#[derive(Debug)]
pub(crate) struct Graph {
    nodes: Vec<Node>,
    /// npm schreibt Ordner auf. Alle anderen Formate vergleicht DEVwerft nur nach
    /// Namen, dort zählen im Zweifel alle Fassungen eines Pakets.
    folders: bool,
}

/// Ein Paket, das ein Manifest im Ordner `dir` beim Namen nennt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Start {
    /// Relativ zur Sperrdatei.
    pub dir: String,
    pub name: String,
}

/// `None` heißt: Das Format nennt keine Verweise oder ist nicht lesbar.
pub(crate) fn graph(file: &str, text: &str) -> Option<Graph> {
    let (nodes, folders) = match file.rsplit('/').next()? {
        "package-lock.json" | "npm-shrinkwrap.json" => (npm(text)?, true),
        "pnpm-lock.yaml" => (pnpm(text)?, false),
        "yarn.lock" => (yarn(text)?, false),
        "bun.lock" => (bun(text)?, false),
        _ => return None,
    };
    Some(Graph { nodes, folders })
}

impl Graph {
    /// Alles, was von `starts` aus erreichbar ist: Name und Version. Bei `stop`
    /// geht es nicht weiter, außer das Paket steht selbst am Anfang.
    pub(crate) fn reach(
        &self,
        starts: &[Start],
        stop: impl Fn(&str) -> bool,
    ) -> BTreeSet<(String, String)> {
        let mut index: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (nr, node) in self.nodes.iter().enumerate() {
            for name in &node.known_as {
                index.entry(name).or_default().push(nr);
            }
        }
        let mut open: Vec<usize> = Vec::new();
        for start in starts {
            open.extend(self.find(&index, &start.dir, &start.name));
        }
        let mut seen = BTreeSet::new();
        while let Some(nr) = open.pop() {
            if !seen.insert(nr) {
                continue;
            }
            let node = &self.nodes[nr];
            let from = node.known_as.first().map_or("", String::as_str);
            for need in &node.needs {
                let found = self.find(&index, from, need);
                open.extend(found.into_iter().filter(|n| !stop(&self.nodes[*n].name)));
            }
        }
        seen.into_iter()
            .map(|nr| (self.nodes[nr].name.clone(), self.nodes[nr].version.clone()))
            .collect()
    }

    fn find(&self, index: &BTreeMap<&str, Vec<usize>>, from: &str, name: &str) -> Vec<usize> {
        if !self.folders {
            return index.get(name).cloned().unwrap_or_default();
        }
        // Wie Node.js sucht: im eigenen Ordner, dann immer eine Ebene höher.
        let mut dir = from;
        loop {
            let place = if dir.is_empty() {
                format!("node_modules/{name}")
            } else {
                format!("{dir}/node_modules/{name}")
            };
            if let Some(found) = index.get(place.as_str()) {
                return found.clone();
            }
            if dir.is_empty() {
                return Vec::new();
            }
            dir = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
    }
}

type Names = BTreeMap<String, serde_json::Value>;

fn npm(text: &str) -> Option<Vec<Node>> {
    #[derive(Deserialize)]
    struct Lock {
        packages: Option<BTreeMap<String, Entry>>,
        #[serde(default)]
        dependencies: BTreeMap<String, Nested>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    #[derive(Default)]
    struct Entry {
        name: Option<String>,
        version: Option<String>,
        link: bool,
        dependencies: Names,
        optional_dependencies: Names,
        peer_dependencies: Names,
    }
    #[derive(Deserialize)]
    struct Nested {
        version: String,
        #[serde(default)]
        requires: serde_json::Value,
        #[serde(default)]
        dependencies: BTreeMap<String, Nested>,
    }
    fn walk(list: BTreeMap<String, Nested>, within: &str, out: &mut Vec<Node>) {
        for (name, entry) in list {
            let place = format!("{within}node_modules/{name}");
            let (real, version) = entry
                .version
                .strip_prefix("npm:")
                .and_then(split_spec)
                .unwrap_or((&name, &entry.version));
            let needs = entry.requires.as_object();
            out.push(Node {
                name: real.into(),
                version: version.into(),
                needs: needs.map_or_else(Vec::new, |n| n.keys().cloned().collect()),
                known_as: vec![place.clone()],
            });
            walk(entry.dependencies, &format!("{place}/"), out);
        }
    }

    let lock: Lock = serde_json::from_str(text).ok()?;
    let mut out = Vec::new();
    let Some(packages) = lock.packages else {
        walk(lock.dependencies, "", &mut out);
        return Some(out);
    };
    for (path, entry) in packages {
        let Some((_, folder)) = path.rsplit_once("node_modules/") else {
            continue;
        };
        // Verlinkt ist nur Eigenes. Dessen Manifest zählt selbst als Anfang.
        if entry.link {
            continue;
        }
        let needs = [
            entry.dependencies,
            entry.optional_dependencies,
            entry.peer_dependencies,
        ];
        out.push(Node {
            name: entry.name.unwrap_or_else(|| folder.into()),
            version: entry.version.unwrap_or_default(),
            needs: needs.into_iter().flat_map(Names::into_keys).collect(),
            known_as: vec![path],
        });
    }
    Some(out)
}

fn unquoted(text: &str) -> &str {
    text.trim().trim_matches(['\'', '"'])
}

/// Bis Stand 8 stehen die Verweise unter `packages`, ab 9 unter `snapshots`.
fn pnpm(text: &str) -> Option<Vec<Node>> {
    if !text.lines().any(|l| l.starts_with("lockfileVersion:")) {
        return None;
    }
    let mut out: Vec<Node> = Vec::new();
    let (mut inside, mut listing) = (false, false);
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let depth = line.len() - line.trim_start().len();
        let entry = line.trim();
        match depth {
            0 => inside = ["packages:", "snapshots:"].contains(&entry),
            2 if inside && !entry.starts_with([':', '#']) => {
                let key = entry.strip_prefix("? ").unwrap_or(entry);
                let key = key.strip_suffix(" {}").unwrap_or(key);
                let (name, version) = pnpm_key(unquoted(key.trim_end_matches(':')));
                out.push(Node {
                    name: name.into(),
                    version: version.into(),
                    known_as: vec![name.into()],
                    needs: Vec::new(),
                });
                listing = false;
            }
            // Nach `? schlüssel` rückt pnpm den Inhalt nicht anders ein.
            4 => {
                let entry = entry.trim_end_matches(':');
                listing = ["dependencies", "optionalDependencies"].contains(&entry);
            }
            6 if inside && listing => {
                let (name, version) = entry.split_once(": ")?;
                let (name, version) = (unquoted(name), unquoted(version));
                // Unter anderem Namen eingebunden: Dann steht hier der echte.
                let bare = version.split('(').next().unwrap_or(version);
                let renamed = bare.starts_with('/') || split_spec(bare).is_some();
                let real = if renamed { pnpm_key(bare).0 } else { name };
                if let Some(node) = out.last_mut() {
                    node.needs.push(real.into());
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// Yarn 1 und das YAML-Format ab Yarn 2 unterscheiden sich hier nur in Doppelpunkten.
fn yarn(text: &str) -> Option<Vec<Node>> {
    let berry = text.lines().any(|l| l.trim_end() == "__metadata:");
    if !berry && !text.contains("# yarn lockfile v1") {
        return None;
    }
    let mut out: Vec<Node> = Vec::new();
    let mut listing = false;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let depth = line.len() - line.trim_start().len();
        let entry = line.trim();
        let value = |key: &str| {
            let rest = entry.strip_prefix(key)?;
            Some(unquoted(rest.strip_prefix(':').unwrap_or(rest)))
        };
        if depth == 0 && !entry.starts_with('#') {
            let first = entry.trim_end_matches(':').split(", ").next()?;
            let (name, range) = split_spec(unquoted(first)).unwrap_or((unquoted(first), ""));
            // Yarn 1 nennt den echten Namen nur hier.
            let real = range.strip_prefix("npm:").and_then(split_spec);
            out.push(Node {
                name: real.map_or(name, |(real, _)| real).into(),
                known_as: vec![name.into()],
                ..Node::default()
            });
            continue;
        }
        let Some(node) = out.last_mut() else { continue };
        if depth == 2 {
            listing = ["dependencies:", "optionalDependencies:"].contains(&entry);
            if let Some(version) = value("version") {
                node.version = version.into();
            } else if let Some((real, _)) = value("resolution").and_then(split_spec) {
                node.name = real.into();
            }
        } else if depth == 4 && listing {
            // `"@a/b" "^1"` oder `"@a/b": "npm:^1"`.
            let name = match entry.strip_prefix('"') {
                Some(rest) => rest.split('"').next()?,
                None => entry.split([':', ' ']).next()?,
            };
            node.needs.push(name.into());
        }
    }
    Some(out)
}

fn bun(text: &str) -> Option<Vec<Node>> {
    #[derive(Deserialize)]
    struct Lock {
        #[serde(default)]
        packages: BTreeMap<String, Vec<serde_json::Value>>,
    }
    let lock: Lock = serde_json::from_str(&without_trailing_commas(text)).ok()?;
    let mut out = Vec::new();
    for (key, entry) in lock.packages {
        let (name, version) = split_spec(entry.first()?.as_str()?)?;
        let lists = entry.iter().filter_map(serde_json::Value::as_object);
        let kinds = ["dependencies", "optionalDependencies", "peerDependencies"];
        let needs = lists
            .flat_map(|list| kinds.iter().filter_map(|kind| list.get(*kind)?.as_object()))
            .flat_map(|names| names.keys().cloned())
            .collect();
        // Der Schlüssel ist der Weg dorthin, etwa `a/@b/c`.
        let parts: Vec<&str> = key.split('/').collect();
        let scoped = parts.len() > 1 && parts[parts.len() - 2].starts_with('@');
        let alias = parts[parts.len() - if scoped { 2 } else { 1 }..].join("/");
        out.push(Node {
            name: name.into(),
            version: version.into(),
            known_as: vec![alias],
            needs,
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reached(file: &str, text: &str, name: &str) -> Vec<String> {
        let start = Start {
            dir: String::new(),
            name: name.into(),
        };
        graph(file, text)
            .unwrap()
            .reach(&[start], |name| name == "werkzeug")
            .into_iter()
            .map(|(name, version)| format!("{name}@{version}"))
            .collect()
    }

    /// `a` braucht `@s/b` (und das `c`) und `werkzeug`, `z` steht allein.
    const WANTED: [&str; 3] = ["@s/b@2.0.0", "a@1.0.0", "c@3.0.0"];

    #[test]
    fn npm_nimmt_die_fassung_die_node_auch_naehme() {
        let text = r#"{"lockfileVersion": 3, "packages": {
            "": {"dependencies": {"a": "1"}, "devDependencies": {"z": "1"}},
            "node_modules/a": {"version": "1.0.0", "dependencies": {"@s/b": "2"}, "peerDependencies": {"werkzeug": "1"}},
            "node_modules/a/node_modules/@s/b": {"version": "2.0.0", "optionalDependencies": {"c": "3"}},
            "node_modules/@s/b": {"version": "1.0.0"},
            "node_modules/c": {"version": "3.0.0"},
            "node_modules/werkzeug": {"version": "1.0.0", "dependencies": {"z": "1"}},
            "node_modules/z": {"version": "1.0.0", "dependencies": {"@s/b": "1"}},
            "node_modules/eigen": {"resolved": "eigen", "link": true}}}"#;
        assert_eq!(reached("web/package-lock.json", text, "a"), WANTED);
        assert_eq!(
            reached("package-lock.json", text, "z"),
            ["@s/b@1.0.0", "z@1.0.0"]
        );
        assert_eq!(reached("package-lock.json", text, "eigen").len(), 0);
        // Ein Werkzeug zählt, wenn es selbst am Anfang steht.
        assert_eq!(reached("package-lock.json", text, "werkzeug").len(), 3);
    }

    #[test]
    fn npm_in_der_alten_form() {
        let text = r#"{"lockfileVersion": 1, "dependencies": {
            "a": {"version": "1.0.0", "requires": {"@s/b": "2", "werkzeug": "1"}, "dependencies": {
                "@s/b": {"version": "2.0.0", "requires": {"c": "3"}}}},
            "@s/b": {"version": "1.0.0", "requires": true},
            "c": {"version": "npm:echt@3.0.0"},
            "werkzeug": {"version": "1.0.0"}}}"#;
        assert_eq!(
            reached("package-lock.json", text, "a"),
            ["@s/b@2.0.0", "a@1.0.0", "echt@3.0.0"]
        );
    }

    #[test]
    fn pnpm_alt_und_neu() {
        let old = "lockfileVersion: '6.0'\n\npackages:\n\n  /a@1.0.0(z@1.0.0):\n    resolution: {integrity: x}\n    dependencies:\n      '@s/b': 2.0.0\n      werkzeug: 1.0.0\n    dev: false\n\n  /@s/b@2.0.0:\n    optionalDependencies:\n      anders: /c@3.0.0\n\n  /c@3.0.0:\n    dev: false\n\n  /z@1.0.0:\n    dev: true\n\n  /werkzeug@1.0.0:\n    dev: true\n";
        assert_eq!(reached("pnpm-lock.yaml", old, "a"), WANTED);
        let new = "lockfileVersion: '9.0'\n\npackages:\n\n  a@1.0.0:\n    peerDependencies:\n      z: '*'\n\nsnapshots:\n\n  a@1.0.0(z@1.0.0):\n    dependencies:\n      '@s/b': 2.0.0(z@1.0.0)\n      werkzeug: 1.0.0\n\n  '@s/b@2.0.0(z@1.0.0)':\n    dependencies:\n      anders: c@3.0.0\n\n  c@3.0.0: {}\n\n  z@1.0.0: {}\n\n  werkzeug@1.0.0: {}\n";
        assert_eq!(reached("pnpm-lock.yaml", new, "a"), WANTED);
    }

    #[test]
    fn yarn_alt_und_neu() {
        let old = "# yarn lockfile v1\n\n\n\"@s/b@^2\":\n  version \"2.0.0\"\n  optionalDependencies:\n    anders \"^3\"\n\na@1, a@^1:\n  version \"1.0.0\"\n  dependencies:\n    \"@s/b\" \"^2\"\n    werkzeug \"^1\"\n\n\"anders@npm:c@^3\":\n  version \"3.0.0\"\n\nwerkzeug@^1:\n  version \"1.0.0\"\n";
        assert_eq!(reached("yarn.lock", old, "a"), WANTED);
        let new = "__metadata:\n  version: 8\n\n\"@s/b@npm:^2\":\n  version: 2.0.0\n  resolution: \"@s/b@npm:2.0.0\"\n  dependencies:\n    anders: \"npm:c@^3\"\n\n\"a@npm:1, a@npm:^1\":\n  version: 1.0.0\n  resolution: \"a@npm:1.0.0\"\n  dependencies:\n    \"@s/b\": \"npm:^2\"\n    werkzeug: \"npm:^1\"\n  peerDependencies:\n    z: \"*\"\n\n\"anders@npm:c@^3\":\n  version: 3.0.0\n  resolution: \"c@npm:3.0.0\"\n";
        assert_eq!(reached("yarn.lock", new, "a"), WANTED);
    }

    #[test]
    fn bun_und_unbekanntes() {
        let text = r#"{"packages": {
            "a": ["a@1.0.0", "", {"dependencies": {"@s/b": "2", "werkzeug": "1"}}, "x"],
            "a/@s/b": ["@s/b@2.0.0", "", {"dependencies": {"anders": "npm:c@3"}}, "x"],
            "anders": ["c@3.0.0", "", {}, "x"],
            "werkzeug": ["werkzeug@1.0.0", "", {}, "x"],
        }}"#;
        assert_eq!(reached("bun.lock", text, "a"), WANTED);
        assert!(graph("Cargo.lock", "").is_none());
        assert!(graph("yarn.lock", "kaputt").is_none());
        assert!(graph("package-lock.json", "{").is_none());
    }

    /// Von den echten Werkzeugen geschriebene Dateien.
    #[test]
    fn echte_sperrdateien() {
        for (file, text) in [
            (
                "package-lock.json",
                include_str!("../../../tests/fixtures/lockfiles/npm-1.txt"),
            ),
            (
                "package-lock.json",
                include_str!("../../../tests/fixtures/lockfiles/npm-3.txt"),
            ),
            (
                "pnpm-lock.yaml",
                include_str!("../../../tests/fixtures/lockfiles/pnpm-7.txt"),
            ),
            (
                "pnpm-lock.yaml",
                include_str!("../../../tests/fixtures/lockfiles/pnpm-8.txt"),
            ),
            (
                "pnpm-lock.yaml",
                include_str!("../../../tests/fixtures/lockfiles/pnpm-9.txt"),
            ),
            (
                "yarn.lock",
                include_str!("../../../tests/fixtures/lockfiles/yarn-1.txt"),
            ),
            (
                "yarn.lock",
                include_str!("../../../tests/fixtures/lockfiles/yarn-4.txt"),
            ),
            (
                "bun.lock",
                include_str!("../../../tests/fixtures/lockfiles/bun.txt"),
            ),
        ] {
            assert_eq!(
                reached(file, text, "@hapi/hoek"),
                ["@hapi/hoek@8.5.0"],
                "{file}"
            );
        }
    }
}
