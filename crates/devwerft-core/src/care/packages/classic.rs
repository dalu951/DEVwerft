//! Yarn 1 auf eine genaue Version festlegen, ohne dass sie im Manifest stehen
//! bleibt. Das Werkzeug selbst kann das nicht: `yarn upgrade a@1.2.3` schreibt
//! die Version in Manifest und Sperrdatei.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::care::deps::DepsError;
use crate::care::ecosystem::SKIP;
use crate::git::overlooked;

const KEYS: [&str; 3] = ["dependencies", "devDependencies", "optionalDependencies"];

/// Trägt `version` in alle Manifeste ein, lässt Yarn auflösen, stellt die
/// Manifeste wieder her und benennt den Eintrag in der Sperrdatei zurück.
pub(super) fn pin(
    dir: &Path,
    name: &str,
    version: &str,
    yarn: impl Fn(&[&str]) -> Result<(), DepsError>,
) -> Result<(), DepsError> {
    let lock = dir.join("yarn.lock");
    let failed = |err: std::io::Error| DepsError::Tool {
        tool: "yarn".into(),
        message: err.to_string(),
    };
    let mut manifests: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    let mut ranges: Vec<String> = Vec::new();
    for file in package_files(dir) {
        let Ok(raw) = fs::read(&file) else { continue };
        let Ok(mut json) = serde_json::from_slice::<Value>(&raw) else {
            continue;
        };
        let mut found = false;
        for key in KEYS {
            let Some(range) = json.get_mut(key).and_then(|list| list.get_mut(name)) else {
                continue;
            };
            let Some(text) = range.as_str().filter(|r| !r.contains([':', '/'])) else {
                continue;
            };
            if !ranges.iter().any(|r| r == text) {
                ranges.push(text.to_string());
            }
            *range = Value::String(version.to_string());
            found = true;
        }
        if found {
            fs::write(&file, json.to_string()).map_err(failed)?;
            manifests.push((file, raw));
        }
    }
    let install = ["install", "--ignore-scripts", "--non-interactive"];
    let mut done = yarn(&install);
    for (file, raw) in &manifests {
        fs::write(file, raw).map_err(failed)?;
    }
    if done.is_ok() {
        let text = fs::read_to_string(&lock).map_err(failed)?;
        let Some(text) = rename(&text, name, version, &ranges) else {
            return Err(DepsError::Tool {
                tool: "yarn".into(),
                message: format!("{name} {version} steht nicht in der Sperrdatei"),
            });
        };
        fs::write(&lock, text).map_err(failed)?;
        // Passt die Version doch nicht zum Bereich, fällt es hier auf.
        done = yarn(&[&install[..], &["--frozen-lockfile"]].concat());
    }
    done
}

fn package_files(dir: &Path) -> Vec<PathBuf> {
    let mut found: BTreeSet<PathBuf> = ignore::WalkBuilder::new(dir)
        .parents(false)
        .filter_entry(|e| !SKIP.contains(&e.file_name().to_string_lossy().as_ref()))
        .build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .map(|e| e.into_path())
        .collect();
    found.extend(overlooked(dir, &found, SKIP));
    found.retain(|path| path.file_name().is_some_and(|name| name == "package.json"));
    found.into_iter().collect()
}

/// Macht aus dem Schlüssel `name@version` wieder `name@bereich`. Andere Einträge
/// geben diese Bereiche dafür ab.
fn rename(text: &str, name: &str, version: &str, ranges: &[String]) -> Option<String> {
    let exact = format!("{name}@{version}");
    let wanted: Vec<String> = ranges.iter().map(|r| format!("{name}@{r}")).collect();
    let mut found = false;
    let mut out: Vec<String> = Vec::new();
    for block in text.split("\n\n") {
        let (lead, block) = match block.find(|c: char| c != '\n') {
            Some(start) => block.split_at(start),
            None => (block, ""),
        };
        // Vor dem ersten Eintrag steht der Kopf der Datei.
        let key = block
            .lines()
            .position(|l| !l.starts_with(['#', ' ']) && l.ends_with(':'));
        let Some(key) = key else {
            out.push(format!("{lead}{block}"));
            continue;
        };
        let mut lines: Vec<String> = block.lines().map(String::from).collect();
        let mut patterns: Vec<String> = lines[key]
            .trim_end_matches(':')
            .split(", ")
            .map(|p| p.trim_matches('"').to_string())
            .collect();
        if patterns.contains(&exact) {
            found = true;
            if !wanted.contains(&exact) {
                patterns.retain(|p| *p != exact);
            }
            patterns.extend(wanted.iter().cloned());
        } else {
            patterns.retain(|p| !wanted.contains(p));
        }
        if patterns.is_empty() {
            continue;
        }
        patterns.sort();
        patterns.dedup();
        lines[key] = patterns
            .iter()
            .map(|p| {
                if p.starts_with('@') || p.contains([' ', ':', ',', '|', '<', '>', '*']) {
                    format!("\"{p}\"")
                } else {
                    p.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
            + ":";
        let end = if block.ends_with('\n') { "\n" } else { "" };
        out.push(format!("{lead}{}{end}", lines.join("\n")));
    }
    found.then(|| out.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = "# yarn lockfile v1\n\n\n\"@a/b@1.0.0\", \"@a/b@^1.0.0\":\n  version \"1.0.0\"\n\n\
                        kern@1.4.0:\n  version \"1.4.0\"\n\nkern@^1.0.0, kern@^1.2.0:\n  version \"1.5.0\"\n";

    #[test]
    fn schluessel_tragen_wieder_den_bereich() {
        let text = rename(LOCK, "kern", "1.4.0", &["^1.0.0".into()]).unwrap();
        assert_eq!(
            text,
            "# yarn lockfile v1\n\n\n\"@a/b@1.0.0\", \"@a/b@^1.0.0\":\n  version \"1.0.0\"\n\n\
             kern@^1.0.0:\n  version \"1.4.0\"\n\nkern@^1.2.0:\n  version \"1.5.0\"\n"
        );
        assert!(rename(LOCK, "kern", "9.9.9", &["^1.0.0".into()]).is_none());
    }

    #[test]
    fn manifeste_bleiben_wie_sie_waren() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("package.json");
        let manifest = "{ \"dependencies\": {\"kern\": \"^1.0.0\"} }\n";
        fs::write(&file, manifest).unwrap();
        pin(dir.path(), "kern", "1.4.0", |args| {
            if !args.contains(&"--frozen-lockfile") {
                assert!(fs::read_to_string(&file).unwrap().contains("\"1.4.0\""));
                fs::write(dir.path().join("yarn.lock"), LOCK).unwrap();
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), manifest);
    }

    #[test]
    fn versionierte_manifeste_in_ignorierten_ordnern_gehoeren_dazu() {
        let dir = tempfile::tempdir().unwrap();
        let write = |file: &str, text: &str| {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write(".gitignore", "gen/\n");
        write("package.json", "{}");
        write("gen/a/package.json", "{}");
        crate::git::track_all(dir.path());
        write("gen/lokal/package.json", "{}");
        let found = package_files(dir.path());
        let wanted = ["gen/a/package.json", "package.json"].map(|f| dir.path().join(f));
        assert_eq!(found, wanted);
    }
}
