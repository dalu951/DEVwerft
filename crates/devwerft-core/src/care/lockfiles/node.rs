//! Sperrdateien der JavaScript-Welt: npm, pnpm, Yarn und Bun.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::{Parsed, split_spec};

/// `package-lock.json` in den Ständen 1 (verschachtelt) bis 3 (flach).
pub(super) fn npm(text: &str) -> Option<Parsed> {
    #[derive(Deserialize)]
    struct Lock {
        #[serde(rename = "lockfileVersion")]
        version: Option<u32>,
        packages: Option<BTreeMap<String, Entry>>,
        dependencies: Option<BTreeMap<String, Nested>>,
    }
    #[derive(Deserialize)]
    struct Entry {
        /// Nur gesetzt, wenn der Ordner anders heißt als das Paket.
        name: Option<String>,
        version: Option<String>,
        resolved: Option<String>,
        #[serde(default)]
        link: bool,
    }
    #[derive(Deserialize)]
    struct Nested {
        version: String,
        #[serde(default)]
        dependencies: BTreeMap<String, Nested>,
    }
    fn walk(list: BTreeMap<String, Nested>, out: &mut Parsed) {
        for (name, entry) in list {
            match entry.version.strip_prefix("npm:").and_then(split_spec) {
                Some((real, version)) => out.add(real, version),
                None => out.add(&name, &entry.version),
            }
            walk(entry.dependencies, out);
        }
    }

    let lock: Lock = serde_json::from_str(text).ok()?;
    let mut out = Parsed::default();
    if let Some(packages) = lock.packages {
        for (path, entry) in packages {
            let Some((_, folder)) = path.rsplit_once("node_modules/") else {
                // Die Wurzel und Mitglieder des Arbeitsbereichs.
                out.own.extend(entry.name);
                continue;
            };
            let name = entry.name.as_deref().unwrap_or(folder);
            if entry.link {
                out.own.insert(name.into());
            } else if let Some(source) = entry.resolved.filter(|r| r.starts_with("git")) {
                out.add(name, &source);
            } else {
                out.add(name, entry.version.as_deref().unwrap_or_default());
            }
        }
    } else if let Some(list) = lock.dependencies {
        walk(list, &mut out);
    } else {
        // Ohne Abhängigkeiten bleibt nur der Kopf.
        lock.version?;
    }
    Some(out)
}

/// `pnpm-lock.yaml`. pnpm schreibt die Datei immer gleich eingerückt, deshalb
/// reichen die Schlüssel des Abschnitts `packages`. Das deckt auch neuere
/// Dateien mit mehreren YAML-Dokumenten ab.
pub(super) fn pnpm(text: &str) -> Option<Parsed> {
    if !text.lines().any(|l| l.starts_with("lockfileVersion:")) {
        return None;
    }
    let mut out = Parsed::default();
    let mut inside = false;
    for line in text.lines() {
        if !line.starts_with(' ') && !line.trim().is_empty() {
            inside = line.trim_end() == "packages:";
            continue;
        }
        let Some(entry) = line.strip_prefix("  ").filter(|_| inside) else {
            continue;
        };
        if entry.starts_with([' ', '#']) || entry.trim().is_empty() {
            continue;
        }
        // Sehr lange Schlüssel schreibt YAML als `? schlüssel`; die zugehörige
        // Zeile `: {…}` gehört noch zum selben Eintrag.
        if entry.starts_with(':') {
            continue;
        }
        let key = entry.strip_prefix("? ").unwrap_or(entry).trim_end();
        let key = key.strip_suffix(": {}").unwrap_or(key);
        let key = key
            .strip_suffix(':')
            .unwrap_or(key)
            .trim_matches(['\'', '"']);
        let (name, version) = pnpm_key(key);
        out.add(name, version);
    }
    Some(out)
}

/// `/name/1.0.0_peer` (bis Stand 5), `/name@1.0.0(peer@2)` (6) und
/// `name@1.0.0` (9). Alles andere kommt nicht aus der npm-Registry.
pub(super) fn pnpm_key(key: &str) -> (&str, &str) {
    let key = key.split('(').next().unwrap_or(key);
    let rooted = key.starts_with('/');
    let key = key.trim_start_matches('/');
    let start = if key.starts_with('@') {
        key.find('/').map_or(0, |i| i + 1)
    } else {
        0
    };
    match key[start..].find(['@', '/']).map(|i| i + start) {
        Some(i) if key[i..].starts_with('@') => (&key[..i], &key[i + 1..]),
        Some(i) if rooted => {
            let version = key[i + 1..].split(['/', '_']).next().unwrap_or_default();
            (&key[..i], version)
        }
        _ => (key, ""),
    }
}

/// `yarn.lock` von Yarn 1 und das YAML-Format ab Yarn 2.
pub(super) fn yarn(text: &str) -> Option<Parsed> {
    if text.lines().any(|l| l.trim_end() == "__metadata:") {
        Some(yarn_berry(text))
    } else if text.contains("# yarn lockfile v1") {
        Some(yarn_classic(text))
    } else {
        None
    }
}

fn yarn_classic(text: &str) -> Parsed {
    let mut out = Parsed::default();
    let mut current: Option<(String, String)> = None;
    for line in text.lines() {
        if !line.starts_with([' ', '#']) && line.trim_end().ends_with(':') {
            let first = line.trim_end().trim_end_matches(':');
            let first = first.split(", ").next().unwrap_or(first).trim_matches('"');
            current = split_spec(first).map(|(n, r)| (n.to_string(), r.to_string()));
        } else if let Some(version) = line.strip_prefix("  version ") {
            let version = version.trim().trim_matches('"');
            let Some((name, range)) = current.take() else {
                continue;
            };
            let alias = range.strip_prefix("npm:");
            if let Some(alias) = alias {
                let name = split_spec(alias).map_or(alias, |(real, _)| real);
                out.add(name, version);
            } else if range.contains(['/', ':']) {
                out.add(&name, &range);
            } else {
                out.add(&name, version);
            }
        }
    }
    out
}

fn yarn_berry(text: &str) -> Parsed {
    let mut out = Parsed::default();
    let mut version = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("  version: ") {
            version = v.trim().trim_matches('"').to_string();
        } else if let Some(resolution) = line.strip_prefix("  resolution: ") {
            let Some((name, source)) = split_spec(resolution.trim().trim_matches('"')) else {
                continue;
            };
            if source.starts_with("npm:") || source.starts_with("patch:") {
                out.add(name, &version);
            } else {
                // Der Bezug `::locator=…` hängt nur an lokalen Quellen.
                out.add(name, source.split("::").next().unwrap_or(source));
            }
        }
    }
    out
}

/// `bun.lock`: JSON mit Kommas am Ende.
pub(super) fn bun(text: &str) -> Option<Parsed> {
    #[derive(Deserialize)]
    struct Lock {
        workspaces: BTreeMap<String, Workspace>,
        #[serde(default)]
        packages: BTreeMap<String, Vec<serde_json::Value>>,
    }
    #[derive(Deserialize)]
    struct Workspace {
        name: Option<String>,
    }
    let lock: Lock = serde_json::from_str(&without_trailing_commas(text)).ok()?;
    let mut out = Parsed::default();
    out.own
        .extend(lock.workspaces.into_values().filter_map(|w| w.name));
    for entry in lock.packages.into_values() {
        let (name, version) = split_spec(entry.first()?.as_str()?)?;
        out.add(name, version);
    }
    Some(out)
}

pub(super) fn without_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut quoted, mut escaped) = (false, false);
    for (i, c) in text.char_indices() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = c == '\\' && !escaped;
        } else if c == '"' {
            quoted = true;
        } else if c == ',' && text[i + 1..].trim_start().starts_with(['}', ']']) {
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(parsed: &Parsed) -> Vec<String> {
        parsed
            .packages
            .iter()
            .map(|(name, version)| format!("{name}@{version}"))
            .collect()
    }

    #[test]
    fn npm_verschachtelt_verlinkt_umbenannt_und_aus_git() {
        let parsed = npm(r#"{"lockfileVersion": 3, "packages": {
            "": {"name": "shop"},
            "node_modules/lodash": {"version": "4.17.15"},
            "node_modules/a/node_modules/@scope/b": {"version": "1.0.0"},
            "node_modules/alt": {"name": "minimist", "version": "1.2.0"},
            "node_modules/gabel": {"version": "1.0.0", "resolved": "git+ssh://git@github.com/x/gabel.git#abc"},
            "packages/ui": {"name": "@shop/ui", "version": "1.0.0"},
            "node_modules/@shop/ui": {"resolved": "packages/ui", "link": true}
        }}"#)
        .unwrap();
        assert_eq!(
            list(&parsed),
            ["@scope/b@1.0.0", "lodash@4.17.15", "minimist@1.2.0"]
        );
        assert_eq!(parsed.foreign, ["gabel".to_string()].into());
        assert!(parsed.own.contains("@shop/ui"));
    }

    #[test]
    fn npm_stand_1_mit_verschachtelung() {
        let parsed = npm(r#"{"lockfileVersion": 1, "dependencies": {
            "a": {"version": "1.0.0", "dependencies": {"b": {"version": "2.0.0"}}},
            "c": {"version": "git+https://example.org/c.git#abc"}}}"#)
        .unwrap();
        assert_eq!(list(&parsed), ["a@1.0.0", "b@2.0.0"]);
        assert_eq!(parsed.foreign.len(), 1);
        assert!(npm("{}").is_none());
        assert!(npm(r#"{"lockfileVersion": 1}"#).is_some());
    }

    #[test]
    fn pnpm_schluessel_aller_staende() {
        for (key, name, version) in [
            ("/lodash/4.17.15", "lodash", "4.17.15"),
            ("/@a/b/1.0.0_react@18.0.0", "@a/b", "1.0.0"),
            ("/a/1.0.0/react@18.0.0", "a", "1.0.0"),
            ("/@a/b@1.0.0(react@18.0.0)(@c/d@2.0.0)", "@a/b", "1.0.0"),
            ("a@1.0.0-rc.1", "a", "1.0.0-rc.1"),
            ("a@file:../a", "a", "file:../a"),
            ("a@https://x.org/a.tgz", "a", "https://x.org/a.tgz"),
            ("github.com/a/b/0123abc", "github.com/a/b/0123abc", ""),
        ] {
            let found = pnpm_key(key);
            if version.is_empty() {
                let mut parsed = Parsed::default();
                parsed.add(found.0, found.1);
                assert_eq!(parsed.foreign.len(), 1, "{key}");
            } else {
                assert_eq!(found, (name, version), "{key}");
            }
        }
    }

    #[test]
    fn pnpm_mehrere_dokumente_und_lange_schluessel() {
        let parsed = pnpm(
            "---\nlockfileVersion: '9.0'\n\npackages:\n\n  cfg@1.0.0:\n    resolution: {}\n\n---\n\
             lockfileVersion: '9.0'\n\npackages:\n\n  ? '@a/lang@2.0.0'\n  : resolution: {}\n\n  \
             b@link:../b: {}\n\nsnapshots:\n\n  nicht@9.9.9: {}\n",
        )
        .unwrap();
        assert_eq!(list(&parsed), ["@a/lang@2.0.0", "cfg@1.0.0"]);
        assert_eq!(parsed.own.len(), 1);
        assert!(pnpm("packages:\n").is_none());
    }

    #[test]
    fn yarn_mehrere_bereiche_git_patch_und_arbeitsbereich() {
        let classic = yarn(
            "# yarn lockfile v1\n\n\"@a/b@^1.0.0\", \"@a/b@^1.1.0\":\n  version \"1.1.0\"\n\n\
             gabel@x/gabel:\n  version \"1.0.0\"\n  dependencies:\n    version \"9\"\n",
        )
        .unwrap();
        assert_eq!(list(&classic), ["@a/b@1.1.0"]);
        assert_eq!(classic.foreign.len(), 1);

        let berry = yarn(
            "__metadata:\n  version: 8\n\n\"a@patch:a@npm%3A1.0.0#x\":\n  version: 1.0.0\n  \
             resolution: \"a@patch:a@npm%3A1.0.0#x::version=1.0.0\"\n\n\"g@x/g\":\n  \
             version: 1.0.0\n  resolution: \"g@https://github.com/x/g.git#commit=abc\"\n\n\
             \"ui@workspace:ui\":\n  version: 0.0.0-use.local\n  resolution: \"ui@workspace:ui\"\n",
        )
        .unwrap();
        assert_eq!(list(&berry), ["a@1.0.0"]);
        assert_eq!((berry.foreign.len(), berry.own.len()), (1, 1));
        // Ein künftiges Format (JSON) wird nicht falsch gelesen.
        assert!(yarn(r#"{"__metadata": {"version": 9}}"#).is_none());
    }

    #[test]
    fn bun_kommas_nur_ausserhalb_von_texten_entfernen() {
        assert_eq!(
            without_trailing_commas(r#"{"a": ["x,]", "\",}",],}"#),
            r#"{"a": ["x,]", "\",}"]}"#
        );
        let parsed = bun(
            r#"{"workspaces": {"": {"name": "shop"}}, "packages": {
            "ui": ["ui@workspace:ui"], "g": ["g@github:x/g#abc", {}, "x"], "a/b": ["b@1.0.0", ""],}}"#,
        )
        .unwrap();
        assert_eq!(list(&parsed), ["b@1.0.0"]);
        assert_eq!(parsed.foreign.len(), 1);
        assert!(bun("kaputt").is_none());
    }
}
