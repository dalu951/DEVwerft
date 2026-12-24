//! Liest aus der Ausgabe der Testläufer, wie viele Tests liefen. Ein Lauf ohne
//! Tests endet bei den meisten grün.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Count {
    pub ran: usize,
    pub skipped: usize,
}

static COLORS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("Muster ist gültig"));
static PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\d+) (passed|failed|failing|passing|pending|skipped|ignored|todo|xfailed|xpassed|errors?)\b")
        .expect("Muster ist gültig")
});
static NODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:#|ℹ) (tests|skipped|todo) (\d+)$").expect("Muster ist gültig")
});

/// `None`, wenn die Ausgabe nichts darüber sagt.
pub(crate) fn count(output: &str) -> Option<Count> {
    let output = COLORS.replace_all(output, "");
    let mut total: Option<Count> = None;
    // Go nennt keine Zahlen, aber Pakete ohne Tests.
    let (mut go_empty, mut go_ran) = (false, false);
    let mut node_off = 0;
    for line in output.lines().map(str::trim) {
        if let Some(found) = NODE.captures(line) {
            let number = found[2].parse().unwrap_or(0);
            let total = total.get_or_insert_default();
            if &found[1] == "tests" {
                total.ran += number;
            } else {
                total.skipped += number;
                node_off += number;
            }
        } else if is_summary(line) {
            let total = total.get_or_insert_default();
            for part in PART.captures_iter(line) {
                let number: usize = part[1].parse().unwrap_or(0);
                match &part[2] {
                    "skipped" | "ignored" | "todo" | "pending" => total.skipped += number,
                    _ => total.ran += number,
                }
            }
        } else if line.starts_with("? ")
            || line.starts_with("?\t")
            || line.starts_with("ok ")
            || line.starts_with("ok\t")
        {
            let empty = line.contains("[no test files]") || line.contains("[no tests to run]");
            // „ok 1 - Name“ ist das Format TAP und nicht Go.
            if empty {
                go_empty = true;
            } else if line.starts_with("ok") {
                go_ran = true;
            }
        } else if ["No test files found", "No tests found", "no tests ran"]
            .iter()
            .any(|text| line.contains(text))
        {
            total.get_or_insert_default();
        }
    }
    if let Some(total) = &mut total {
        total.ran = total.ran.saturating_sub(node_off);
    }
    match total {
        None if go_empty && !go_ran => Some(Count::default()),
        other => other,
    }
}

/// Zusammenfassungen von cargo, pytest, Vitest, Jest und Mocha.
fn is_summary(line: &str) -> bool {
    static MOCHA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\d+ (?:passing|failing|pending)\b").expect("Muster ist gültig")
    });
    static PYTEST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^=*\s*\d+ (?:passed|failed|skipped|xfailed|xpassed|errors?)\b.* in [\d.]+s")
            .expect("Muster ist gültig")
    });
    line.starts_with("test result:")
        || line.strip_prefix("Tests").is_some_and(|rest| {
            (rest.starts_with(':') || rest.starts_with("  "))
                && (PART.is_match(rest) || rest.contains("no tests"))
        })
        || MOCHA.is_match(line)
        || PYTEST.is_match(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ran(output: &str) -> Option<(usize, usize)> {
        count(output).map(|c| (c.ran, c.skipped))
    }

    #[test]
    fn zaehlt_je_testlaeufer() {
        for (output, expected) in [
            (
                "running 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s",
                Some((0, 0)),
            ),
            (
                "test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured\ntest result: FAILED. 1 passed; 1 failed; 0 ignored",
                Some((5, 1)),
            ),
            (
                "TAP version 13\n1..0\n# tests 0\n# pass 0\n# skipped 0\n# todo 0",
                Some((0, 0)),
            ),
            (
                "ok 1 - a\nℹ tests 5\nℹ pass 3\nℹ skipped 2\nℹ todo 0",
                Some((3, 2)),
            ),
            (
                "\u{1b}[2m Test Files \u{1b}[22m 1 passed (1)\n\u{1b}[2m      Tests \u{1b}[22m \u{1b}[32m2 passed\u{1b}[39m | 1 skipped (3)",
                Some((2, 1)),
            ),
            (
                " Test Files  1 skipped (1)\n      Tests  2 skipped (2)",
                Some((0, 2)),
            ),
            ("No test files found, exiting with code 0", Some((0, 0))),
            ("Tests:       1 skipped, 2 passed, 3 total", Some((2, 1))),
            ("  3 passing (12ms)\n  1 pending", Some((3, 1))),
            ("no tests ran in 0.01s", Some((0, 0))),
            ("==== 4 passed, 2 skipped in 0.12s ====", Some((4, 2))),
            ("2 failed, 1 passed in 1.02s", Some((3, 0))),
            (
                "?   \tx\t[no test files]\nok  \ty\t0.01s [no tests to run]",
                Some((0, 0)),
            ),
            ("?   \tx\t[no test files]\nok  \ty\t0.01s", None),
            ("alles gut", None),
            ("Tests laufen", None),
        ] {
            assert_eq!(ran(output), expected, "{output}");
        }
    }
}
