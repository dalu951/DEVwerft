//! Findet die Tests in einer Datei und ob sie überhaupt laufen.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::code::{Language, after_close, code_only};
use crate::flow::is_test_path;

/// Ein einzelner Test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Case {
    pub name: String,
    /// Abgeschaltet, ohne Bedingung.
    #[serde(default)]
    pub skipped: bool,
    /// Nur er läuft, die anderen in der Datei nicht (`.only`).
    #[serde(default)]
    pub focused: bool,
    /// Prüfsummen der Zeilen, um umbenannte Tests wiederzuerkennen.
    #[serde(default)]
    pub(super) body: Vec<u32>,
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("Muster ist gültig")
}

/// Die Tests in `text`. Leer, wenn die Sprache unbekannt ist.
pub(super) fn cases(path: &str, text: &str) -> Vec<Case> {
    let Some(language) = Language::of(path) else {
        return Vec::new();
    };
    let code = code_only(text, language);
    match language {
        Language::Rust => rust(text, &code),
        Language::Script => script(path, text, &code),
        Language::Python => python(text, &code),
        Language::Go => go(text, &code),
    }
}

/// FNV-1a. Muss über Programmstarts hinweg gleich bleiben, weil der
/// Zwischenstand eines Ablaufs die Werte aufbewahrt.
fn checksum(line: &str) -> u32 {
    line.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// Zeilen mit Aussage. Klammern allein machen zwei Tests nicht ähnlich.
fn body(parts: [&str; 2]) -> Vec<u32> {
    parts
        .iter()
        .flat_map(|part| part.lines())
        .map(str::trim)
        .filter(|line| line.chars().any(char::is_alphanumeric))
        .map(checksum)
        .collect()
}

/// Der Block ab `open` ohne das, was in weiteren Klammern steckt. Was darin
/// steht, geschieht ohne Bedingung.
fn direct(code: &str, open: usize) -> String {
    let end = after_close(code, open);
    let mut depth = 0;
    let bytes = code.as_bytes()[open..end]
        .iter()
        .map(|&byte| {
            if byte == b'}' {
                depth -= 1;
            }
            let shown = if depth <= 1 { byte } else { b' ' };
            if byte == b'{' {
                depth += 1;
            }
            shown
        })
        .collect::<Vec<_>>();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn rust(text: &str, code: &str) -> Vec<Case> {
    static FUNCTION: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r#"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern\s+"\s*")\s+)*fn\s+(\w+)"#,
        )
    });
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(next) = code[at..].find("#[") {
        at += next;
        let (mut test, mut skipped) = (false, false);
        loop {
            let end = after_close(code, at + 1);
            let inner = &code[at + 2..end.saturating_sub(1).max(at + 2)];
            let path = inner
                .split(['(', '=', ' ', '\n'])
                .next()
                .unwrap_or_default()
                .trim();
            let last = path.rsplit("::").next().unwrap_or(path);
            test |= matches!(last, "test" | "rstest" | "test_case");
            skipped |= last == "ignore";
            at = end;
            let rest = code[at..].trim_start();
            if !rest.starts_with("#[") {
                break;
            }
            at = code.len() - rest.len();
        }
        let Some(function) = FUNCTION.captures(&code[at..]).filter(|_| test) else {
            continue;
        };
        let name = function.get(1).expect("Name gehört zum Muster");
        let open = code[at + name.end()..]
            .find('{')
            .map_or(code.len(), |brace| at + name.end() + brace);
        found.push(Case {
            name: name.as_str().to_string(),
            skipped,
            focused: false,
            body: body(["", &text[open..after_close(code, open)]]),
        });
    }
    found
}

/// Ein Aufruf wie `test.skip("Name", …)`.
struct Call {
    suite: bool,
    skipped: bool,
    focused: bool,
    /// Die öffnende Klammer.
    open: usize,
    end: usize,
}

fn script(path: &str, text: &str, code: &str) -> Vec<Case> {
    static START: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?:^|[^\w$.])(xit|xtest|xdescribe|fit|fdescribe|it|test|describe|suite|context|t\.test)\b",
        )
    });
    static OPTION: LazyLock<Regex> =
        LazyLock::new(|| pattern(r#"\b(skip|todo|only)\s*:\s*(?:true\b|["'`])"#));
    static INSIDE: LazyLock<Regex> =
        LazyLock::new(|| pattern(r#"\b\w+\.(?:skip|todo)\(\s*(?:\)|["'`])"#));
    let in_test_file = is_test_path(path);
    let mut found = Vec::new();
    let mut suites: Vec<Call> = Vec::new();
    for start in START.captures_iter(code) {
        let word = start.get(1).expect("Wort gehört zum Muster");
        if code[..word.start()].trim_end().ends_with("function") {
            continue;
        }
        let Some(mut call) = script_call(code, word.as_str(), word.end()) else {
            continue;
        };
        let first = call.open + 1 + space(&code[call.open + 1..]);
        let (name, after_name) = match code.as_bytes().get(first) {
            Some(quote @ (b'"' | b'\'' | b'`')) => {
                let close = code[first + 1..]
                    .find(char::from(*quote))
                    .map_or(first + 1, |at| first + 1 + at);
                (text[first + 1..close].to_string(), close + 1)
            }
            // Eine eigene Funktion namens `test` gibt es überall.
            _ if !in_test_file => continue,
            _ => {
                let rest = &code[first..call.end.max(first)];
                let close = first + rest.find([',', ')']).unwrap_or(rest.len());
                let name = text[first..close].trim();
                if name.is_empty() {
                    continue;
                }
                (name.chars().take(80).collect(), close)
            }
        };
        let rest = &code[after_name.min(call.end)..call.end];
        let function = ["=>", "function"]
            .iter()
            .filter_map(|mark| rest.find(mark))
            .min()
            .unwrap_or(rest.len());
        for option in OPTION.captures_iter(&rest[..function]) {
            match &option[1] {
                "only" => call.focused = true,
                _ => call.skipped = true,
            }
        }
        for outer in suites
            .iter()
            .filter(|s| s.open < call.open && call.end <= s.end)
        {
            call.skipped |= outer.skipped;
        }
        if call.suite {
            if call.focused {
                found.push(Case {
                    name: name.clone(),
                    skipped: false,
                    focused: true,
                    body: Vec::new(),
                });
            }
            suites.push(call);
            continue;
        }
        if let Some(brace) = rest[function..].find('{') {
            let block = direct(code, after_name + function + brace);
            call.skipped |= INSIDE.is_match(&block);
        }
        found.push(Case {
            name,
            skipped: call.skipped,
            focused: call.focused,
            body: body(["", &text[after_name.min(call.end)..call.end]]),
        });
    }
    found
}

fn space(text: &str) -> usize {
    text.len() - text.trim_start().len()
}

/// Liest `.skip`, `.each([…])` und Ähnliches bis zum eigentlichen Aufruf.
fn script_call(code: &str, word: &str, mut at: usize) -> Option<Call> {
    let mut call = Call {
        suite: matches!(
            word,
            "describe" | "xdescribe" | "fdescribe" | "suite" | "context"
        ),
        skipped: word.starts_with('x'),
        focused: word.starts_with('f'),
        open: 0,
        end: 0,
    };
    loop {
        at += space(&code[at..]);
        match code.as_bytes().get(at)? {
            b'.' => {
                at += 1 + space(&code[at + 1..]);
                let length = code[at..]
                    .find(|c: char| !c.is_alphanumeric() && c != '_')
                    .unwrap_or(code.len() - at);
                let part = &code[at..at + length];
                at += length;
                match part {
                    "skip" | "todo" => call.skipped = true,
                    "only" => call.focused = true,
                    "describe" => call.suite = true,
                    "each" | "for" | "skipIf" | "runIf" => {
                        at += space(&code[at..]);
                        match code.as_bytes().get(at)? {
                            b'(' => at = after_close(code, at),
                            b'`' => at += 2 + code[at + 1..].find('`')?,
                            _ => return None,
                        }
                    }
                    "concurrent" | "sequential" | "serial" | "parallel" | "fails" | "failing" => {}
                    // `test.beforeEach(…)`, `test.step(…)` sind keine Tests.
                    _ => return None,
                }
            }
            b'(' => {
                call.open = at;
                call.end = after_close(code, at);
                return Some(call);
            }
            _ => return None,
        }
    }
}

fn python(text: &str, code: &str) -> Vec<Case> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?m)^([ \t]*)(?:(@)|(?:async[ \t]+)?def[ \t]+(\w+)|class[ \t]+(\w+)|(pytestmark)[ \t]*=)",
        )
    });
    static OFF: LazyLock<Regex> = LazyLock::new(|| {
        pattern(r"(?:^|\.|@)(?:skip|xfail|expectedFailure)\b|skipif\(\s*True\b|skipIf\(\s*True\b")
    });
    static INSIDE: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?m)^([ \t]*)(?:pytest\.(?:skip|xfail)|self\.skipTest|raise[ \t]+(?:unittest\.)?SkipTest)\b",
        )
    });
    let width = |indent: &str| indent.len();
    let mut found = Vec::new();
    let mut off = false;
    let mut all_off = INSIDE
        .captures_iter(code)
        .any(|c| c[1].is_empty() && code[c.get(0).expect("Treffer").end()..].starts_with('('));
    let mut classes: Vec<(usize, String, bool)> = Vec::new();
    for line in LINE.captures_iter(code) {
        let indent = width(&line[1]);
        let from = line.get(0).expect("Treffer").end();
        let line_end = code[from..].find('\n').map_or(code.len(), |at| from + at);
        let statement = || {
            let end = code[from..line_end]
                .find(['(', '['])
                .map_or(line_end, |at| after_close(code, from + at));
            &code[from..end]
        };
        if line.get(2).is_some() {
            off |= OFF.is_match(&format!("@{}", statement().trim_start()));
            continue;
        }
        if line.get(5).is_some() {
            all_off |= indent == 0 && OFF.is_match(statement());
            continue;
        }
        while classes.last().is_some_and(|(outer, ..)| *outer >= indent) {
            classes.pop();
        }
        let skipped = std::mem::take(&mut off);
        if let Some(class) = line.get(4) {
            let outer = classes.last().is_some_and(|(.., off)| *off);
            classes.push((indent, class.as_str().to_string(), skipped || outer));
            continue;
        }
        let name = &line[3];
        if !name.starts_with("test") {
            continue;
        }
        let header = code[from..]
            .find('(')
            .map_or(line_end, |at| after_close(code, from + at));
        let start = code[header..]
            .find('\n')
            .map_or(code.len(), |at| header + at + 1);
        let end = block_end(code, start, indent);
        let block = &code[start..end];
        let inner = block.lines().find(|l| !l.trim().is_empty()).map(space);
        let gives_up = INSIDE
            .captures_iter(block)
            .any(|c| Some(width(&c[1])) == inner);
        let class = classes.last();
        found.push(Case {
            name: class.map_or(name.to_string(), |(_, class, _)| format!("{class}.{name}")),
            skipped: skipped || gives_up || class.is_some_and(|(.., off)| *off),
            focused: false,
            body: body([&text[header..start], &text[start..end]]),
        });
    }
    if all_off {
        found.iter_mut().for_each(|case| case.skipped = true);
    }
    found
}

/// Der Block geht bis zur ersten Zeile, die nicht weiter eingerückt ist.
fn block_end(code: &str, start: usize, indent: usize) -> usize {
    let mut at = start;
    for line in code[start..].split_inclusive('\n') {
        let content = line.trim();
        // Das Ende eines mehrzeiligen Textes steht oft ganz links.
        if !content.is_empty() && space(line) <= indent && !content.starts_with(['"', '\'', ')']) {
            return at;
        }
        at += line.len();
    }
    code.len()
}

fn go(text: &str, code: &str) -> Vec<Case> {
    static FUNCTION: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"(?m)^func\s+((?:Test|Fuzz|Example)\w*)\s*\("));
    static SKIP: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b\w+\.Skip(?:Now|f)?\("));
    FUNCTION
        .captures_iter(code)
        .filter(|function| &function[1] != "TestMain")
        .map(|function| {
            let params = after_close(code, function.get(0).expect("Treffer").end() - 1);
            let open = code[params..]
                .find('{')
                .map_or(code.len(), |at| params + at);
            Case {
                name: function[1].to_string(),
                skipped: SKIP.is_match(&direct(code, open)),
                focused: false,
                body: body(["", &text[open..after_close(code, open)]]),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `name`, dazu `-` für übersprungen und `!` für „nur dieser“.
    fn names(path: &str, text: &str) -> Vec<String> {
        cases(path, text)
            .into_iter()
            .map(|c| {
                let mark = match (c.skipped, c.focused) {
                    (true, _) => "-",
                    (_, true) => "!",
                    _ => "",
                };
                format!("{mark}{}", c.name)
            })
            .collect()
    }

    #[test]
    fn rust_tests() {
        let text = r##"
            #[test]
            fn eins() { assert!(true); }
            #[tokio::test(flavor = "multi_thread")]
            #[ignore = "langsam"]
            async fn zwei() {}
            #[ignore] #[test] fn drei() {}
            #[cfg_attr(windows, ignore)]
            #[test]
            fn nur_nicht_unter_windows() {}
            // #[test]
            // fn auskommentiert() {}
            #[derive(Debug)] struct S;
            #[inline] fn keiner() {}
            const T: &str = "#[test] fn text() {}";
            #[test]
        "##;
        assert_eq!(
            names("src/a.rs", text),
            ["eins", "-zwei", "-drei", "nur_nicht_unter_windows"]
        );
    }

    #[test]
    fn script_tests() {
        let text = r#"
            describe("Rechnen", () => {
              it("zählt", () => { expect(1).toBe(1); });
              it.skip("aus", () => {});
              test.each([[1, 2]])("je %i", (a) => {});
              it.skipIf(process.platform === "win32")("bedingt", () => {});
            });
            describe.skip("alles aus", () => { test('drin', () => {}); });
            xit("alt", () => {});
            it.only("nur der", () => {});
            it.todo("später");
            test("wahl", { skip: true }, () => {});
            test("grund", { skip: 'kaputt' }, () => {});
            test("bedingte wahl", { skip: process.env.CI }, () => {});
            test("gibt auf", (t) => { t.skip(); });
            test("gibt manchmal auf", (t) => { if (x) { t.skip(); } });
            // test("auskommentiert", () => {});
            await t.test("drinnen", () => {});
            regex.test("kein test");
            test.beforeEach(() => {});
            test(`vorlage ${1}`, () => {});
            test(benannt, () => {});
        "#;
        assert_eq!(
            names("a.test.ts", text),
            [
                "zählt",
                "-aus",
                "je %i",
                "bedingt",
                "-drin",
                "-alt",
                "!nur der",
                "-später",
                "-wahl",
                "-grund",
                "bedingte wahl",
                "-gibt auf",
                "gibt manchmal auf",
                "drinnen",
                "vorlage ${1}",
                "benannt",
            ]
        );
        // In gewöhnlichem Code ist `test(…)` nur mit einem Text ein Test.
        assert!(names("src/a.ts", "function test(a) {} test(b, c); fit(d)").is_empty());
    }

    #[test]
    fn python_tests() {
        let text = r#"
import pytest

def test_eins():
    text = """
nicht das Ende
"""
    assert text

@pytest.mark.skip(reason="aus")
def test_aus():
    assert True

@pytest.mark.skipif(sys.platform == "win32", reason="x")
@pytest.mark.parametrize("a", [
    1,
])
def test_bedingt(a):
    if a:
        pytest.skip("mal so")
    assert a

@unittest.skip("aus")
class TestAus:
    def test_drin(self):
        pass

class TestAn:
    def helfer(self): ...
    async def test_drin(
        self,
    ):
        self.skipTest("später")

# def test_weg(): pass
def test_xfail(): pytest.xfail("x")
"#;
        assert_eq!(
            names("tests/test_a.py", text),
            [
                "test_eins",
                "-test_aus",
                "test_bedingt",
                "-TestAus.test_drin",
                "-TestAn.test_drin",
                "test_xfail",
            ]
        );
        assert_eq!(
            names(
                "test_b.py",
                "pytestmark = pytest.mark.skip\ndef test_a():\n    pass\n"
            ),
            ["-test_a"]
        );
    }

    #[test]
    fn go_tests() {
        let text = "func TestA(t *testing.T) {\n\tt.Skip(\"aus\")\n}\nfunc TestB(t *testing.T) {\n\tif testing.Short() {\n\t\tt.Skip()\n\t}\n}\nfunc TestMain(m *testing.M) {}\nfunc hilfe() {}\n";
        assert_eq!(names("a_test.go", text), ["-TestA", "TestB"]);
    }

    #[test]
    fn unbekannte_sprachen_haben_keine_tests() {
        assert!(cases("spec/a_spec.rb", "it 'geht' do end").is_empty());
    }
}
