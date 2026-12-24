//! Baut kleine Fehler in Quelltext ein: vertauschte Vergleiche, `und` statt
//! `oder`, falsche Zahlen. Ein guter Test merkt das.

use std::sync::LazyLock;

use regex::Regex;

use super::code::{Language, after_close, code_only, rust_test_parts};
use crate::flow::is_test_path;

/// Ein möglicher Fehler: `from..to` in der Datei wird zu `new`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Swap {
    /// Ab 1 gezählt.
    pub line: u32,
    pub from: usize,
    pub to: usize,
    pub new: String,
}

impl Swap {
    pub fn apply(&self, text: &str) -> String {
        format!("{}{}{}", &text[..self.from], self.new, &text[self.to..])
    }

    /// Die Zeile vorher und nachher, für Menschen.
    pub fn shown(&self, text: &str) -> (String, String) {
        const MAX: usize = 200;
        let line = |text: &str| {
            text.lines()
                .nth(self.line as usize - 1)
                .unwrap_or_default()
                .trim()
                .chars()
                .take(MAX)
                .collect()
        };
        (line(text), line(&self.apply(text)))
    }
}

/// Ob in dieser Datei Fehler Sinn haben: Code, der kein Test und keine
/// Einstellung ist.
pub(super) fn is_source(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let settings = name.ends_with(".d.ts")
        || name.contains(".config.")
        || name.contains(".stories.")
        || name.contains(".min.")
        || matches!(name, "build.rs" | "setup.py" | "conftest.py");
    let elsewhere = path.split('/').any(|dir| {
        matches!(
            dir,
            "node_modules" | "dist" | "build" | "target" | "vendor" | "examples" | "benches"
        )
    });
    Language::of(path).is_some() && !settings && !elsewhere && !is_test_path(path)
}

/// Zeilen, die Code enthalten und nicht zu Tests gehören, ab 1 gezählt.
pub(super) fn code_lines(path: &str, text: &str, lines: &[u32]) -> Vec<u32> {
    let Some(language) = Language::of(path) else {
        return Vec::new();
    };
    let code = plain(text, language);
    let all: Vec<&str> = code.lines().collect();
    lines
        .iter()
        .copied()
        .filter(|&number| {
            all.get(number as usize - 1)
                .is_some_and(|line| line.chars().any(char::is_alphanumeric) && !is_dull(line))
        })
        .collect()
}

/// Nur Code, ohne die Tests, die in Rust in derselben Datei stehen.
fn plain(text: &str, language: Language) -> String {
    let mut code = code_only(text, language);
    if language == Language::Rust {
        for (from, to) in rust_test_parts(&code) {
            let blank: String = code[from..to]
                .chars()
                .map(|c| if c == '\n' { '\n' } else { ' ' })
                .collect();
            // Umlaute in Bezeichnern sind selten, dürfen aber nichts verschieben.
            if blank.len() == to - from {
                code.replace_range(from..to, &blank);
            }
        }
    }
    code
}

/// Zeilen ohne eigenes Verhalten. Fehler darin fielen zu Recht niemandem auf.
fn is_dull(line: &str) -> bool {
    static START: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^\s*(?:#!?\[|@|use |pub use |mod |pub mod |import |from |package |export \{|export \* |(?:export )?(?:type|interface) |\}? ?from )",
        )
        .expect("Muster ist gültig")
    });
    static OUTPUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\b(?:console\.|log\.|logger\.|logging\.|log::|tracing::|e?println!|debug!|info!|warn!|trace!|print\()",
        )
        .expect("Muster ist gültig")
    });
    START.is_match(line) || OUTPUT.is_match(line)
}

/// Mögliche Fehler in `lines`, die auffälligsten zuerst: Eine Zeile kommt erst
/// ein zweites Mal dran, wenn alle anderen einmal dran waren.
pub(super) fn swaps(path: &str, text: &str, lines: &[u32]) -> Vec<Swap> {
    let Some(language) = Language::of(path) else {
        return Vec::new();
    };
    let code = plain(text, language);
    let mut start = 0;
    let mut ranked: Vec<(usize, Swap)> = Vec::new();
    for (index, line) in code.split_inclusive('\n').enumerate() {
        let number = index as u32 + 1;
        if lines.contains(&number) && !is_dull(line) {
            let found = in_line(language, &code, start, line);
            ranked.extend(
                found
                    .into_iter()
                    .enumerate()
                    .map(|(rank, (from, to, new))| {
                        (
                            rank,
                            Swap {
                                line: number,
                                from: start + from,
                                to: start + to,
                                new,
                            },
                        )
                    }),
            );
        }
        start += line.len();
    }
    ranked.sort_by_key(|(rank, swap)| (*rank, swap.from));
    ranked.into_iter().map(|(_, swap)| swap).collect()
}

/// Zeichen, die in formatiertem Code zwischen Leerzeichen stehen. Ohne
/// Leerzeichen könnte `<` auch eine Typangabe beginnen.
const SIGNS: [(&str, &str); 18] = [
    ("===", "!=="),
    ("!==", "==="),
    ("==", "!="),
    ("!=", "=="),
    ("<", ">="),
    (">", "<="),
    ("<=", ">"),
    (">=", "<"),
    ("&&", "||"),
    ("||", "&&"),
    ("and", "or"),
    ("or", "and"),
    ("+", "-"),
    ("-", "+"),
    ("*", "/"),
    ("/", "*"),
    ("+=", "-="),
    ("-=", "+="),
];

/// Knapp daneben ist schwerer zu merken als ganz falsch und kommt deshalb später.
const EDGES: [(&str, &str); 4] = [("<", "<="), (">", ">="), ("<=", "<"), (">=", ">")];

fn in_line(
    language: Language,
    code: &str,
    start: usize,
    line: &str,
) -> Vec<(usize, usize, String)> {
    static WORD: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(?:true|false|True|False)\b").expect("Muster ist gültig"));
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b\d{1,9}\b").expect("Muster ist gültig"));
    static NOT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"!([A-Za-z_(])").expect("Muster ist gültig"));
    static RETURN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*return\s+([^;\n]+?);?\s*$").expect("Muster ist gültig"));
    let mut found = Vec::new();
    let bytes = line.as_bytes();
    let mut signs = |table: &[(&str, &str)]| {
        let mut at = 0;
        for word in line.split(' ') {
            let from = at;
            at += word.len() + 1;
            let end = from + word.len();
            let between =
                from > 0 && !line[..from].trim().is_empty() && bytes.get(end) == Some(&b' ');
            let words = matches!(word, "and" | "or");
            if !between || (words && language != Language::Python) {
                continue;
            }
            if let Some((_, new)) = table.iter().find(|(old, _)| *old == word) {
                found.push((from, end, new.to_string()));
            }
        }
    };
    signs(&SIGNS);
    signs(&EDGES);
    for word in WORD.find_iter(line) {
        let new = match word.as_str() {
            "true" => "false",
            "false" => "true",
            "True" => "False",
            _ => "True",
        };
        found.push((word.start(), word.end(), new.to_string()));
    }
    if language != Language::Python {
        for not in NOT.captures_iter(line) {
            let at = not.get(0).expect("Treffer").start();
            // `println!(…)` ist ein Makro und keine Verneinung.
            let macro_call =
                at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
            if !macro_call {
                found.push((at, at + 1, String::new()));
            }
        }
    }
    if let Some(value) = RETURN.captures(line).and_then(|c| c.get(1)) {
        let nothing = match language {
            Language::Script => "undefined",
            Language::Python => "None",
            // Hier prüft schon der Compiler, was zurückkommt.
            Language::Rust | Language::Go => "",
        };
        let whole = ends_here(code, start + value.start(), start + value.end());
        let empty = [
            "undefined",
            "null",
            "None",
            "false",
            "true",
            "False",
            "True",
        ];
        if !nothing.is_empty() && whole && !empty.contains(&value.as_str()) {
            found.push((value.start(), value.end(), nothing.to_string()));
        }
    }
    for number in NUMBER.find_iter(line) {
        let (from, to) = (number.start(), number.end());
        let part = |at: Option<&u8>| at.is_some_and(|b| *b == b'.');
        // Teil einer Kommazahl, einer Version oder von `tupel.0`.
        let within = (from > 0 && part(bytes.get(from - 1)) && !line[..from].ends_with(".."))
            || (part(bytes.get(to)) && bytes.get(to + 1).is_some_and(u8::is_ascii_digit));
        if let (false, Ok(value)) = (within, number.as_str().parse::<u64>()) {
            found.push((from, to, (value + 1).to_string()));
        }
    }
    found
}

/// Ob alle Klammern im Bereich auch darin schließen.
fn ends_here(code: &str, from: usize, to: usize) -> bool {
    let mut at = from;
    while let Some(open) = code[at..to].find(['(', '[', '{']) {
        at = after_close(code, at + open);
        if at > to {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(path: &str, text: &str) -> Vec<String> {
        let lines: Vec<u32> = (1..=text.lines().count() as u32).collect();
        swaps(path, text, &lines)
            .iter()
            .map(|swap| swap.shown(text).1)
            .collect()
    }

    #[test]
    fn vertauscht_nur_code() {
        assert_eq!(
            all(
                "a.js",
                "if (a === 1 && !b) return x + \"a === b\"; // c === d"
            ),
            [
                "if (a !== 1 && !b) return x + \"a === b\"; // c === d",
                "if (a === 1 || !b) return x + \"a === b\"; // c === d",
                "if (a === 1 && !b) return x - \"a === b\"; // c === d",
                "if (a === 1 && b) return x + \"a === b\"; // c === d",
                "if (a === 2 && !b) return x + \"a === b\"; // c === d",
            ]
        );
    }

    #[test]
    fn jede_zeile_kommt_erst_einmal_dran() {
        assert_eq!(
            all("a.py", "if a < 1 and b:\n    return a\nx = True\n"),
            [
                "if a >= 1 and b:",
                "return None",
                "x = False",
                "if a < 1 or b:",
                "if a <= 1 and b:",
                "if a < 2 and b:",
            ]
        );
    }

    #[test]
    fn typen_makros_und_kommazahlen_bleiben() {
        assert!(
            all(
                "a.rs",
                "fn f<T: Into<u8>>(x: Vec<T>) -> &'static str { vec![] }"
            )
            .is_empty()
        );
        assert!(all("a.rs", "let x = 1.5 ; let y = t.0;").is_empty());
        assert_eq!(all("a.rs", "for i in 0..n {}"), ["for i in 1..n {}"]);
        // Mehrzeiliges bliebe sonst halb stehen.
        assert!(all("a.js", "return foo(\n").is_empty());
        assert!(all("a.js", "return {\n").is_empty());
    }

    #[test]
    fn testcode_ausgaben_und_einbindungen_bleiben() {
        let text =
            "use a;\nfn a() -> bool { b == c }\n#[cfg(test)]\nmod tests { fn x() { a == b } }\n";
        assert_eq!(all("src/a.rs", text), ["fn a() -> bool { b != c }"]);
        assert_eq!(code_lines("src/a.rs", text, &[1, 2, 3, 4]), [2]);
        assert!(
            all(
                "a.ts",
                "console.log(1);\ntype A = { b: true };\nimport x from 'y';"
            )
            .is_empty()
        );
    }

    #[test]
    fn nur_die_genannten_zeilen() {
        let text = "a = b == c\nd = e == f\n";
        assert_eq!(swaps("a.py", text, &[2]).len(), 1);
        assert_eq!(swaps("a.py", text, &[2])[0].line, 2);
    }

    #[test]
    fn welche_dateien_zaehlen() {
        for yes in ["src/a.ts", "lib/x.py", "a.go", "src/main.rs"] {
            assert!(is_source(yes), "{yes}");
        }
        for no in [
            "src/a.test.ts",
            "vite.config.ts",
            "a.d.ts",
            "README.md",
            "tests/a.rs",
            "dist/a.js",
            "build.rs",
        ] {
            assert!(!is_source(no), "{no}");
        }
    }
}
