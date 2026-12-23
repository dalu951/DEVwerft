//! Aus einem CI-Protokoll (oft Tausende Zeilen) die Stellen herausschneiden,
//! die der Agent zum Reparieren braucht: Fehlerzeilen mit etwas Umfeld und das
//! Ende des Protokolls, ohne Farbcodes und Zeitstempel.

use std::sync::LazyLock;

use regex::Regex;

/// Zeilen davor und danach, die zu einer Fehlerzeile gehören.
const BEFORE: usize = 3;
const AFTER: usize = 8;
/// Das Ende des Protokolls (Zusammenfassung, Exit-Code) ist immer dabei.
const TAIL_LINES: usize = 15;

static ANSI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07").expect("regex"));
static TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z ?").expect("regex"));
static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(error|errors|failed|failure|failures|panicked|assert\w*|exception|traceback|fatal|not ok)\b|##\[error\]|✗|✖|exit code [1-9]|exited with code [1-9]",
    )
    .expect("regex")
});
/// „0 failed“, „errors: 0“ und bestandene Tests, die „error“ im Namen tragen,
/// sind keine Fehlermeldung.
static HARMLESS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b0 (failed|errors?|failures?)\b|\b(errors?|failures?|failed):? 0\b|^\s*(ok \d+|✔|✓|# Subtest:)|\.\.\. ok$")
        .expect("regex")
});

/// Bereinigt eine Zeile: Farbcodes, Zeitstempel (GitHub, Gitea, Azure) und
/// Abschnittsmarken von GitLab (`section_start:…`) entfallen; bei
/// Fortschrittsanzeigen mit `\r` zählt nur der letzte Stand.
fn clean_line(line: &str) -> String {
    let line = line
        .rsplit('\r')
        .find(|s| !s.trim().is_empty())
        .unwrap_or("");
    let line = ANSI.replace_all(line, "");
    let line = TIMESTAMP.replace(&line, "");
    let line = line.trim_end();
    if line.starts_with("section_start:") || line.starts_with("section_end:") {
        return String::new();
    }
    line.to_string()
}

/// Das ganze Protokoll ohne Farbcodes und Zeitstempel.
pub(super) fn plain(log: &str) -> String {
    log.lines().map(clean_line).collect::<Vec<_>>().join("\n")
}

fn is_error_line(line: &str) -> bool {
    MARKER.is_match(line) && !HARMLESS.is_match(line)
}

/// Der für die Reparatur wichtige Teil eines Protokolls, höchstens `max_chars`
/// Zeichen lang.
pub fn log_excerpt(log: &str, max_chars: usize) -> String {
    let lines: Vec<String> = log
        .lines()
        .map(clean_line)
        .filter(|l| !l.trim().is_empty())
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let mut keep = vec![false; lines.len()];
    for (i, line) in lines.iter().enumerate() {
        if is_error_line(line) {
            let from = i.saturating_sub(BEFORE);
            let to = (i + AFTER).min(lines.len() - 1);
            keep[from..=to].iter_mut().for_each(|k| *k = true);
        }
    }
    let tail_from = lines.len().saturating_sub(TAIL_LINES);
    keep[tail_from..].iter_mut().for_each(|k| *k = true);

    let mut text = String::new();
    let mut gap = false;
    for (line, keep) in lines.iter().zip(&keep) {
        if *keep {
            if gap && !text.is_empty() {
                text.push_str("…\n");
            }
            gap = false;
            text.push_str(line);
            text.push('\n');
        } else {
            gap = true;
        }
    }
    shorten(text.trim_end(), max_chars)
}

/// Kürzt in der Mitte: Der erste Fehler ist oft die Ursache, das Ende die
/// Zusammenfassung.
fn shorten(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let head = max_chars * 2 / 5;
    let tail = max_chars.saturating_sub(head);
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}\n… (gekürzt) …\n{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findet_fehler_mit_umfeld_und_ende() {
        let mut log = String::new();
        for i in 0..100 {
            log.push_str(&format!("2026-12-19T07:00:00.1234567Z step {i}\n"));
        }
        log.push_str(
            "2026-12-19T07:00:01.0000000Z \x1b[31merror[E0308]: mismatched types\x1b[0m\n",
        );
        log.push_str("  --> src/lib.rs:4:5\n");
        for i in 0..40 {
            log.push_str(&format!("noise {i}\n"));
        }
        log.push_str("##[error]Process completed with exit code 101.\n");
        let out = log_excerpt(&log, 10_000);
        assert!(out.contains("error[E0308]: mismatched types"));
        assert!(out.contains("--> src/lib.rs:4:5"));
        assert!(out.contains("step 97"), "Umfeld davor: {out}");
        assert!(!out.contains("step 50"));
        assert!(!out.contains("\x1b["));
        assert!(!out.contains("2026-12-19T"));
        assert!(out.contains("exit code 101"));
        assert!(out.contains("…\n"));
    }

    #[test]
    fn harmlose_zusammenfassung_zaehlt_nicht() {
        assert!(!is_error_line("test result: ok. 12 passed; 0 failed"));
        assert!(is_error_line("test result: FAILED. 11 passed; 1 failed"));
        assert!(is_error_line("thread 'main' panicked at src/x.rs:1"));
        assert!(!is_error_line("Compiling errorkit v1.0"));
        assert!(!is_error_line("    ok 3 - meldet einen error"));
        assert!(!is_error_line("# Subtest: zeigt failed an"));
        assert!(!is_error_line("test parse::error_case ... ok"));
        assert!(is_error_line("    not ok 13 - Löschen: Escape bricht ab"));
    }

    #[test]
    fn gitlab_abschnitte_und_fortschritt() {
        let log = "section_start:1:build\r\x1b[0K\nDownloading 10%\rDownloading 100%\nFAILED tests/a.py::test_x\n";
        let out = log_excerpt(log, 1000);
        assert!(!out.contains("section_start"));
        assert!(out.contains("Downloading 100%"));
        assert!(!out.contains("10%"));
        assert!(out.contains("FAILED tests/a.py::test_x"));
    }

    #[test]
    fn kuerzt_in_der_mitte() {
        let log: String = (0..2000).map(|i| format!("error {i}\n")).collect();
        let out = log_excerpt(&log, 500);
        assert!(out.chars().count() < 540);
        assert!(out.starts_with("error 0"));
        assert!(out.ends_with("error 1999"));
        assert!(out.contains("(gekürzt)"));
    }

    #[test]
    fn leeres_protokoll() {
        assert_eq!(log_excerpt("\n\n  \n", 100), "");
    }
}
