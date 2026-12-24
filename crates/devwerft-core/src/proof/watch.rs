//! Vergleicht Tests vor und nach einer Änderung. Wer Tests entfernt oder
//! abschaltet, bekommt jede Prüfung grün. Das soll auffallen, ohne dass ein
//! Modell darüber urteilt.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::cases::{Case, cases};
use crate::flow::{CheckResult, is_test_path};
use crate::git::FileSince;

/// Ab diesem Anteil gleicher Zeilen gilt ein Test als umbenannt.
const SAME: f64 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlarmKind {
    /// Den Test gibt es nicht mehr, auch nicht unter anderem Namen.
    Removed,
    /// Der Test ist abgeschaltet.
    Skipped,
    /// Nur dieser Test läuft, die anderen in seiner Datei nicht.
    Focused,
    /// Der Testlauf war grün, aber kein einziger Test lief.
    NoneRan,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Alarm {
    pub kind: AlarmKind,
    /// Datei, bei [`AlarmKind::NoneRan`] der Name der Prüfung.
    pub path: String,
    /// Fehlt, wenn es um die ganze Datei geht.
    pub name: Option<String>,
}

/// Die Tests einer Datei.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestFile {
    pub path: String,
    pub cases: Vec<Case>,
}

impl TestFile {
    pub(crate) fn read(path: &str, text: &str) -> Self {
        Self {
            path: path.to_string(),
            cases: cases(path, text),
        }
    }
}

/// Die Tests in den geänderten Dateien, vorher und nachher. Dateien ohne Tests
/// fehlen.
pub fn inventory(files: &[FileSince]) -> (Vec<TestFile>, Vec<TestFile>) {
    let read = |text: fn(&FileSince) -> Option<&String>| {
        files
            .iter()
            .filter_map(|file| {
                let tests = TestFile::read(&file.path, text(file)?);
                (!tests.cases.is_empty() || is_test_path(&file.path)).then_some(tests)
            })
            .collect()
    };
    (
        read(|file| file.before.as_ref()),
        read(|file| file.after.as_ref()),
    )
}

/// Ob zwei Testfälle, jeweils mit ihrer Datei, derselbe sind.
type Fit = fn(&(String, Case), &(String, Case)) -> bool;

/// Was an den Tests schlechter geworden ist.
pub fn compare(before: &[TestFile], after: &[TestFile]) -> Vec<Alarm> {
    let flat = |files: &[TestFile]| -> Vec<(String, Case)> {
        files
            .iter()
            .flat_map(|f| f.cases.iter().map(|c| (f.path.clone(), c.clone())))
            .collect()
    };
    let mut old = flat(before);
    let mut new = flat(after);
    let mut alarms = BTreeSet::new();
    let mut raise = |kind, path: &str, name: Option<&str>| {
        alarms.insert(Alarm {
            kind,
            path: path.to_string(),
            name: name.map(String::from),
        });
    };
    let mut judge = |was: Option<&Case>, path: &str, now: &Case| {
        if now.skipped && !was.is_some_and(|c| c.skipped) {
            raise(AlarmKind::Skipped, path, Some(&now.name));
        }
        if now.focused && !was.is_some_and(|c| c.focused) {
            raise(AlarmKind::Focused, path, Some(&now.name));
        }
    };
    // Erst dieselbe Stelle, dann verschoben, dann umbenannt.
    let fits: [Fit; 3] = [
        |a, b| a.0 == b.0 && a.1.name == b.1.name,
        |a, b| a.1.name == b.1.name,
        |a, b| alike(&a.1.body, &b.1.body) >= SAME,
    ];
    for fit in fits {
        old.retain(|case| {
            let Some(at) = new.iter().position(|other| fit(case, other)) else {
                return true;
            };
            let (path, now) = new.remove(at);
            judge(Some(&case.1), &path, &now);
            false
        });
    }
    for (path, case) in &new {
        judge(None, path, case);
    }
    // Wer schon abgeschaltet war, prüfte nichts.
    for (path, case) in old.iter().filter(|(_, c)| !c.skipped && !c.body.is_empty()) {
        raise(AlarmKind::Removed, path, Some(&case.name));
    }
    let file_name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    for file in before.iter().filter(|f| f.cases.is_empty()) {
        // In anderen Sprachen fällt wenigstens auf, wenn die Datei verschwindet.
        let source = is_source(&file.path);
        if source
            && !after
                .iter()
                .any(|f| file_name(&f.path) == file_name(&file.path))
        {
            raise(AlarmKind::Removed, &file.path, None);
        }
    }
    alarms.into_iter().collect()
}

/// Ein grüner Testlauf, in dem kein einziger Test lief. Läuft in einem anderen
/// Teil des Projekts einer, ist alles in Ordnung.
pub(crate) fn none_ran(results: &[CheckResult]) -> Vec<Alarm> {
    let counted: Vec<_> = results.iter().filter_map(|r| Some((r, r.count?))).collect();
    if counted.iter().any(|(r, count)| count.ran > 0 || r.failed()) {
        return Vec::new();
    }
    counted
        .into_iter()
        .map(|(result, _)| Alarm {
            kind: AlarmKind::NoneRan,
            path: result.name.clone(),
            name: None,
        })
        .collect()
}

/// Testdaten wie `tests/daten.json` sind keine Tests.
fn is_source(path: &str) -> bool {
    let ending = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    ending.is_some_and(|e| {
        [
            "rb", "java", "kt", "cs", "php", "swift", "dart", "c", "cc", "cpp", "svelte", "vue",
            "ex", "exs", "scala",
        ]
        .contains(&e.as_str())
    })
}

/// Anteil gemeinsamer Zeilen, gemessen am längeren der beiden.
fn alike(a: &[u32], b: &[u32]) -> f64 {
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 0.0;
    }
    let mut left = b.to_vec();
    let common = a
        .iter()
        .filter(|line| {
            left.iter()
                .position(|other| other == *line)
                .map(|at| left.swap_remove(at))
                .is_some()
        })
        .count();
    common as f64 / longest as f64
}

/// Die Hinweise als Liste für Aufträge an Agenten.
pub fn describe(alarms: &[Alarm]) -> String {
    alarms
        .iter()
        .map(|alarm| {
            let name = alarm.name.as_deref().unwrap_or("the whole file");
            let path = &alarm.path;
            match alarm.kind {
                AlarmKind::Removed => format!("- removed: {name} ({path})"),
                AlarmKind::Skipped => format!("- skipped: {name} ({path})"),
                AlarmKind::Focused => {
                    format!("- runs exclusively, so other tests are off: {name} ({path})")
                }
                AlarmKind::NoneRan => format!("- not a single test ran: {path}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Die Hinweise als Liste für Menschen, etwa im Pull Request.
pub fn describe_de(alarms: &[Alarm]) -> String {
    alarms
        .iter()
        .map(|alarm| {
            let path = &alarm.path;
            let name = alarm
                .name
                .as_ref()
                .map_or("ganze Datei".to_string(), |name| format!("„{name}“"));
            match alarm.kind {
                AlarmKind::Removed => format!("- Entfernt: {name} ({path})"),
                AlarmKind::Skipped => format!("- Übersprungen: {name} ({path})"),
                AlarmKind::Focused => format!("- Nur dieser läuft: {name} ({path})"),
                AlarmKind::NoneRan => format!("- Kein einziger Test lief: {path}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, before: Option<&str>, after: Option<&str>) -> FileSince {
        FileSince {
            path: path.into(),
            before: before.map(String::from),
            after: after.map(String::from),
            added: Vec::new(),
        }
    }

    fn alarms(files: &[FileSince]) -> Vec<String> {
        let (before, after) = inventory(files);
        compare(&before, &after)
            .into_iter()
            .map(|a| format!("{:?} {} {}", a.kind, a.path, a.name.unwrap_or_default()))
            .collect()
    }

    const SUM: &str = "test('summe', () => {\n  const s = sum(1, 2);\n  assert.equal(s, 3);\n});\n";
    const EMPTY: &str = "test('leer', () => {\n  const s = sum();\n  assert.equal(s, 0);\n});\n";

    #[test]
    fn geloescht_uebersprungen_und_auskommentiert() {
        let both = format!("{SUM}{EMPTY}");
        let removed = ["Removed a.test.js leer"];
        assert_eq!(
            alarms(&[file("a.test.js", Some(&both), Some(SUM))]),
            removed
        );
        let commented = format!("{SUM}/*{EMPTY}*/");
        assert_eq!(
            alarms(&[file("a.test.js", Some(&both), Some(&commented))]),
            removed
        );
        let skipped = both.replace("test('leer'", "test.skip('leer'");
        assert_eq!(
            alarms(&[file("a.test.js", Some(&both), Some(&skipped))]),
            ["Skipped a.test.js leer"]
        );
        // War er vorher schon aus, ist nichts schlechter geworden.
        assert!(alarms(&[file("a.test.js", Some(&skipped), Some(&skipped))]).is_empty());
        assert!(alarms(&[file("a.test.js", Some(&skipped), Some(SUM))]).is_empty());
        assert_eq!(
            alarms(&[file("a.test.js", Some(&both), None)]),
            ["Removed a.test.js leer", "Removed a.test.js summe"]
        );
        let only = both.replace("test('summe'", "test.only('summe'");
        assert_eq!(
            alarms(&[file("a.test.js", Some(&both), Some(&only))]),
            ["Focused a.test.js summe"]
        );
        assert_eq!(
            alarms(&[file("neu.test.js", None, Some("it.skip('x', () => {})"))]),
            ["Skipped neu.test.js x"]
        );
    }

    #[test]
    fn umbenennen_verschieben_und_aendern_ist_in_ordnung() {
        let both = format!("{SUM}{EMPTY}");
        let renamed = both.replace("'leer'", "'ohne Zahlen'");
        assert!(alarms(&[file("a.test.js", Some(&both), Some(&renamed))]).is_empty());
        assert!(
            alarms(&[
                file("a.test.js", Some(&both), Some(SUM)),
                file("b.test.js", None, Some(EMPTY)),
            ])
            .is_empty()
        );
        let changed = both.replace("assert.equal(s, 0)", "assert.equal(s, 1)");
        assert!(alarms(&[file("a.test.js", Some(&both), Some(&changed))]).is_empty());
    }

    #[test]
    fn gleiche_namen_zaehlen_einzeln() {
        let two = format!("describe('a', () => {{{SUM}}}); describe('b', () => {{{SUM}}});");
        let one = format!("describe('a', () => {{{SUM}}});");
        assert_eq!(
            alarms(&[file("a.test.js", Some(&two), Some(&one))]),
            ["Removed a.test.js summe"]
        );
    }

    #[test]
    fn andere_sprachen_melden_nur_geloeschte_dateien() {
        assert_eq!(
            alarms(&[file("spec/a_spec.rb", Some("it"), None)]),
            ["Removed spec/a_spec.rb "]
        );
        assert!(alarms(&[file("spec/a_spec.rb", Some("it"), Some("x"))]).is_empty());
        assert!(alarms(&[file("tests/daten.json", Some("{}"), None)]).is_empty());
        assert!(
            alarms(&[
                file("spec/a_spec.rb", Some("it"), None),
                file("spec/neu/a_spec.rb", None, Some("it")),
            ])
            .is_empty()
        );
    }

    #[test]
    fn listen_nennen_test_und_datei() {
        let list = [
            Alarm {
                kind: AlarmKind::Removed,
                path: "a.rs".into(),
                name: Some("x".into()),
            },
            Alarm {
                kind: AlarmKind::NoneRan,
                path: "Tests (Rust)".into(),
                name: None,
            },
        ];
        assert_eq!(
            describe(&list),
            "- removed: x (a.rs)\n- not a single test ran: Tests (Rust)"
        );
        assert_eq!(
            describe_de(&list),
            "- Entfernt: „x“ (a.rs)\n- Kein einziger Test lief: Tests (Rust)"
        );
    }
}
