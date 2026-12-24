//! Misst, welche Zeilen die Tests ausführen, mit dem, was im Projekt oder in der
//! Sprache schon steckt. Nachinstalliert wird nichts.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::copies::parse_commands;
use crate::flow::Check;

/// Liegt in der Kopie, nie im Projekt.
const DIR: &str = ".devwerft-abdeckung";

/// Ausgeführte (`true`) und übergangene Zeilen je Datei. Pfade sind relativ zum
/// Ordner der Prüfung.
pub(super) type Lines = BTreeMap<String, BTreeMap<u32, bool>>;

/// Befehle, die messen, und die Datei, in der danach das Ergebnis steht.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Plan {
    pub commands: Vec<Vec<String>>,
    pub result: String,
}

/// `None`, wenn sich hier nichts messen lässt.
pub(super) fn plan(check: &Check) -> Option<Plan> {
    let lcov = format!("{DIR}/lcov.info");
    let words = |text: &str| -> Vec<String> { text.split(' ').map(String::from).collect() };
    let commands = match check.program.as_str() {
        "cargo" => vec![words(&format!(
            "cargo llvm-cov --workspace --lcov --output-path {lcov}"
        ))],
        "go" => {
            return Some(Plan {
                commands: vec![words(&format!("go test -coverprofile={DIR}/go.out ./..."))],
                result: format!("{DIR}/go.out"),
            });
        }
        python @ ("python" | "python3") => vec![
            words(&format!("{python} -m coverage run -m pytest -q")),
            words(&format!("{python} -m coverage lcov -o {lcov}")),
        ],
        tool => vec![node(tool, &check.dir, &lcov)?],
    };
    Some(Plan {
        commands,
        result: lcov,
    })
}

fn node(tool: &str, dir: &Path, lcov: &str) -> Option<Vec<String>> {
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("package.json")).ok()?).ok()?;
    // Verkettete Befehle bräuchten eine Shell.
    let script = parse_commands(manifest["scripts"]["test"].as_str()?)
        .ok()?
        .into_iter()
        .next()?;
    let extra: Vec<String> = match script.first()?.as_str() {
        "node" if script.iter().any(|w| w == "--test") => {
            let mut words = vec![
                "node".to_string(),
                "--experimental-test-coverage".into(),
                "--test-reporter=lcov".into(),
                format!("--test-reporter-destination={lcov}"),
            ];
            words.extend(script.into_iter().skip(1));
            return Some(words);
        }
        "vitest" => vec![
            "--coverage.enabled".into(),
            "--coverage.reporter=lcovonly".into(),
            format!("--coverage.reportsDirectory={DIR}"),
        ],
        "jest" => vec![
            "--coverage".into(),
            "--coverageReporters=lcovonly".into(),
            format!("--coverageDirectory={DIR}"),
        ],
        _ => return None,
    };
    let mut words = vec![tool.to_string(), "run".into(), "test".into()];
    // Yarn reicht alles hinter dem Skriptnamen durch, npm nur hinter `--`.
    if tool == "npm" {
        words.push("--".into());
    }
    words.extend(extra);
    Some(words)
}

/// Bereitet den Ordner für das Ergebnis vor.
pub(super) fn prepare(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir.join(DIR))
}

/// Liest das Ergebnis. `None`, wenn nichts gemessen wurde.
pub(super) fn read(plan: &Plan, dir: &Path) -> Option<Lines> {
    let text = fs::read_to_string(dir.join(&plan.result)).ok()?;
    let lines = if plan.result.ends_with(".out") {
        let module = fs::read_to_string(dir.join("go.mod")).ok()?;
        go(
            &text,
            module
                .lines()
                .find_map(|l| l.strip_prefix("module "))?
                .trim(),
        )
    } else {
        lcov(&text, dir)
    };
    (!lines.is_empty()).then_some(lines)
}

fn lcov(text: &str, dir: &Path) -> Lines {
    let root = dunce::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut all = Lines::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("SF:") {
            let path = Path::new(path.trim());
            let inside = [root.as_path(), dir]
                .iter()
                .find_map(|root| path.strip_prefix(root).ok())
                // Unter Windows gilt `/ordner` ohne Laufwerk als relativ.
                .or((path.is_relative() && !path.has_root()).then_some(path));
            current = inside.map(|p| {
                let path = p.to_string_lossy().replace('\\', "/");
                path.strip_prefix("./").unwrap_or(&path).to_string()
            });
        } else if let (Some(path), Some(data)) = (&current, line.strip_prefix("DA:")) {
            let mut parts = data.split(',');
            if let (Some(Ok(number)), Some(Ok(hits))) = (
                parts.next().map(str::parse::<u32>),
                parts.next().map(str::parse::<f64>),
            ) {
                let seen = all
                    .entry(path.clone())
                    .or_default()
                    .entry(number)
                    .or_default();
                *seen |= hits > 0.0;
            }
        }
    }
    all
}

/// `modul/pfad/datei.go:12.3,14.5 2 1`
fn go(text: &str, module: &str) -> Lines {
    let mut all = Lines::new();
    for line in text.lines().filter(|l| !l.starts_with("mode:")) {
        let read = || {
            let (path, rest) = line.rsplit_once(':')?;
            let path = path.strip_prefix(module)?.trim_start_matches('/');
            let mut parts = rest.split(' ');
            let (from, to) = parts.next()?.split_once(',')?;
            let hits: u64 = parts.nth(1)?.parse().ok()?;
            let number = |place: &str| place.split('.').next()?.parse::<u32>().ok();
            Some((path.to_string(), number(from)?, number(to)?, hits > 0))
        };
        if let Some((path, from, to, hit)) = read() {
            let lines = all.entry(path).or_default();
            for number in from..=to {
                *lines.entry(number).or_default() |= hit;
            }
        }
    }
    all
}

/// Aufeinanderfolgende Zeilen als Bereiche.
pub(super) fn ranges(lines: &BTreeSet<u32>) -> Vec<(u32, u32)> {
    let mut found: Vec<(u32, u32)> = Vec::new();
    for &line in lines {
        match found.last_mut() {
            Some((_, to)) if *to + 1 == line => *to = line,
            _ => found.push((line, line)),
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::CheckKind;

    fn check(program: &str, dir: &Path) -> Check {
        Check {
            name: "Tests".into(),
            kind: CheckKind::Test,
            dir: dir.to_path_buf(),
            program: program.into(),
            args: Vec::new(),
        }
    }

    fn command(tool: &str, script: &str) -> Option<String> {
        let dir = tempfile::tempdir().unwrap();
        let manifest = serde_json::json!({ "scripts": { "test": script } });
        fs::write(dir.path().join("package.json"), manifest.to_string()).unwrap();
        plan(&check(tool, dir.path())).map(|p| p.commands[0].join(" "))
    }

    #[test]
    fn befehle_je_testlaeufer() {
        assert_eq!(
            command("npm", "node --test tests/").unwrap(),
            "node --experimental-test-coverage --test-reporter=lcov --test-reporter-destination=.devwerft-abdeckung/lcov.info --test tests/"
        );
        assert_eq!(
            command("npm", "vitest run").unwrap(),
            "npm run test -- --coverage.enabled --coverage.reporter=lcovonly --coverage.reportsDirectory=.devwerft-abdeckung"
        );
        assert!(
            command("pnpm", "jest")
                .unwrap()
                .starts_with("pnpm run test --coverage ")
        );
        assert_eq!(command("npm", "tsc && node --test"), None);
        assert_eq!(command("npm", "mocha"), None);
        let here = Path::new(".");
        assert!(plan(&check("go", here)).unwrap().result.ends_with("go.out"));
        assert_eq!(plan(&check("python3", here)).unwrap().commands.len(), 2);
        assert_eq!(
            plan(&check("cargo", here)).unwrap().commands[0][1],
            "llvm-cov"
        );
    }

    #[test]
    fn liest_lcov_und_go() {
        let dir = tempfile::tempdir().unwrap();
        let absolute = dunce::canonicalize(dir.path()).unwrap().join("b.js");
        let text = format!(
            "TN:\nSF:src/a.js\nDA:1,3\nDA:2,0\nend_of_record\nSF:{}\nDA:4,1\nend_of_record\nSF:/woanders/c.js\nDA:1,1\n",
            absolute.display()
        );
        let lines = lcov(&text, dir.path());
        assert_eq!(lines.keys().collect::<Vec<_>>(), ["b.js", "src/a.js"]);
        assert_eq!(lines["src/a.js"], BTreeMap::from([(1, true), (2, false)]));

        let lines = go(
            "mode: set\nbeispiel.de/x/a/b.go:3.2,4.5 1 1\nbeispiel.de/x/a/b.go:4.6,5.1 1 0\n",
            "beispiel.de/x",
        );
        assert_eq!(
            lines["a/b.go"],
            BTreeMap::from([(3, true), (4, true), (5, false)])
        );
    }

    #[test]
    fn fasst_zeilen_zusammen() {
        assert_eq!(
            ranges(&BTreeSet::from([1, 2, 3, 7, 9, 10])),
            [(1, 3), (7, 7), (9, 10)]
        );
    }
}
