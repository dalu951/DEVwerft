//! Trennt Code von Kommentaren und Texten. Ein auskommentierter Test ist keiner,
//! und in einem Text steht kein `==`, das sich vertauschen ließe. Das ist kein
//! Parser: Es genügt zu wissen, was zu einem Text oder Kommentar gehört.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Rust,
    /// JavaScript und TypeScript.
    Script,
    Python,
    Go,
}

impl Language {
    pub fn of(path: &str) -> Option<Self> {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let (_, ending) = name.rsplit_once('.')?;
        Some(match ending.to_ascii_lowercase().as_str() {
            "rs" => Self::Rust,
            "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" => Self::Script,
            "py" => Self::Python,
            "go" => Self::Go,
            _ => return None,
        })
    }
}

/// `text`, in dem nur Code übrig ist. Kommentare und das Innere von Texten sind
/// Leerzeichen, Anführungszeichen und Zeilenumbrüche bleiben. Jedes Byte steht
/// noch an seiner Stelle.
pub(super) fn code_only(text: &str, language: Language) -> String {
    let mut scan = Scan {
        bytes: text.as_bytes(),
        out: text.as_bytes().to_vec(),
        at: 0,
    };
    // Offene `${` in Vorlagentexten, je mit der Zahl offener Klammern darin.
    let mut holes: Vec<usize> = Vec::new();
    while scan.at < scan.bytes.len() {
        let here = scan.bytes[scan.at];
        match (language, here) {
            (Language::Python, b'#') => scan.line_comment(),
            (Language::Python, b'"' | b'\'') if scan.starts(&[here; 3]) => {
                scan.quoted(&[here; 3], true, true);
            }
            (Language::Python, b'"' | b'\'') => scan.quoted(&[here], true, false),
            (_, b'/') if language != Language::Python && scan.starts(b"//") => scan.line_comment(),
            (_, b'/') if language != Language::Python && scan.starts(b"/*") => {
                scan.block_comment(language == Language::Rust);
            }
            (Language::Script, b'/') if scan.regex_starts() => scan.regex(),
            (Language::Script, b'"' | b'\'') => scan.quoted(&[here], true, false),
            (Language::Script, b'`') => {
                scan.at += 1;
                if scan.template() {
                    holes.push(0);
                }
            }
            (Language::Script, b'{') if !holes.is_empty() => {
                *holes.last_mut().expect("nicht leer") += 1;
                scan.at += 1;
            }
            (Language::Script, b'}') if !holes.is_empty() => {
                scan.at += 1;
                let depth = holes.last_mut().expect("nicht leer");
                if *depth > 0 {
                    *depth -= 1;
                } else if !scan.template() {
                    holes.pop();
                }
            }
            (Language::Go, b'`') => scan.quoted(b"`", false, true),
            (Language::Go, b'"' | b'\'') => scan.quoted(&[here], true, false),
            (Language::Rust, b'r') if scan.raw_hashes().is_some() => {
                let hashes = scan.raw_hashes().unwrap_or_default();
                scan.at += 1 + hashes;
                let mut end = vec![b'"'];
                end.resize(1 + hashes, b'#');
                scan.at += 1;
                scan.blank_until(&end, false, true);
            }
            (Language::Rust, b'"') => scan.quoted(b"\"", true, true),
            (Language::Rust, b'\'') if scan.is_char() => scan.quoted(b"'", true, false),
            _ => scan.at += 1,
        }
    }
    // Ersetzt werden nur ganze Zeichen, siehe `Scan::blank`.
    String::from_utf8(scan.out).unwrap_or_else(|_| " ".repeat(text.len()))
}

struct Scan<'a> {
    bytes: &'a [u8],
    out: Vec<u8>,
    at: usize,
}

impl Scan<'_> {
    fn starts(&self, what: &[u8]) -> bool {
        self.bytes[self.at..].starts_with(what)
    }

    fn blank(&mut self, from: usize, to: usize) {
        for byte in &mut self.out[from..to] {
            if !matches!(*byte, b'\n' | b'\r') {
                *byte = b' ';
            }
        }
    }

    fn line_comment(&mut self) {
        let from = self.at;
        while self.at < self.bytes.len() && self.bytes[self.at] != b'\n' {
            self.at += 1;
        }
        self.blank(from, self.at);
    }

    fn block_comment(&mut self, nests: bool) {
        let from = self.at;
        let mut depth = 0;
        while self.at < self.bytes.len() {
            if self.starts(b"/*") && (nests || depth == 0) {
                depth += 1;
                self.at += 2;
            } else if self.starts(b"*/") {
                depth -= 1;
                self.at += 2;
                if depth == 0 {
                    break;
                }
            } else {
                self.at += 1;
            }
        }
        self.at = self.at.min(self.bytes.len());
        self.blank(from, self.at);
    }

    fn quoted(&mut self, quote: &[u8], escapes: bool, lines: bool) {
        self.at += quote.len();
        self.blank_until(quote, escapes, lines);
    }

    /// Leert bis `end`. Ohne `lines` endet ein Text spätestens mit der Zeile, etwa
    /// ein Apostroph im Fließtext von JSX.
    fn blank_until(&mut self, end: &[u8], escapes: bool, lines: bool) {
        let from = self.at;
        while self.at < self.bytes.len() {
            if self.starts(end) {
                self.blank(from, self.at);
                self.at += end.len();
                return;
            }
            match self.bytes[self.at] {
                b'\\' if escapes => self.at += 2,
                b'\n' if !lines => break,
                _ => self.at += 1,
            }
        }
        self.at = self.at.min(self.bytes.len());
        self.blank(from, self.at);
    }

    /// Leert einen Vorlagentext bis zum Ende oder bis zum nächsten `${`.
    /// `true`, wenn jetzt Code folgt.
    fn template(&mut self) -> bool {
        let from = self.at;
        while self.at < self.bytes.len() {
            if self.starts(b"${") {
                self.blank(from, self.at);
                self.at += 2;
                return true;
            }
            match self.bytes[self.at] {
                b'`' => {
                    self.blank(from, self.at);
                    self.at += 1;
                    return false;
                }
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        self.at = self.at.min(self.bytes.len());
        self.blank(from, self.at);
        false
    }

    /// Ob `/` hier einen regulären Ausdruck beginnt und keine Division ist.
    fn regex_starts(&self) -> bool {
        let before = self.out[..self.at].trim_ascii_end();
        let word = before
            .iter()
            .rposition(|b| !b.is_ascii_alphanumeric())
            .map_or(before, |at| &before[at + 1..]);
        let allowed = before
            .last()
            .is_none_or(|last| b"(,=:[!&|?{};+-*%~^>".contains(last))
            || matches!(word, b"return" | b"typeof" | b"case" | b"in" | b"of");
        allowed && self.regex_end().is_some()
    }

    fn regex_end(&self) -> Option<usize> {
        let mut at = self.at + 1;
        let mut in_class = false;
        while let Some(byte) = self.bytes.get(at) {
            match byte {
                b'\n' => return None,
                b'\\' => at += 1,
                b'[' => in_class = true,
                b']' => in_class = false,
                b'/' if !in_class => return Some(at),
                _ => {}
            }
            at += 1;
        }
        None
    }

    fn regex(&mut self) {
        let end = self.regex_end().unwrap_or(self.at);
        self.blank(self.at + 1, end.max(self.at + 1));
        self.at = end + 1;
    }

    /// Zahl der Rauten, wenn hier ein `r"…"` oder `r#"…"#` beginnt.
    fn raw_hashes(&self) -> Option<usize> {
        let word = |at: usize| {
            self.bytes
                .get(at)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        };
        if let Some(before) = self.at.checked_sub(1)
            && word(before)
            && !(matches!(self.bytes[before], b'b' | b'c')
                && !before.checked_sub(1).is_some_and(word))
        {
            return None;
        }
        let rest = &self.bytes[self.at + 1..];
        let hashes = rest.iter().take_while(|b| **b == b'#').count();
        (rest.get(hashes) == Some(&b'"')).then_some(hashes)
    }

    /// `'a'` und nicht die Lebensdauer `'a`.
    fn is_char(&self) -> bool {
        let rest = &self.bytes[self.at + 1..];
        match rest.first() {
            Some(b'\\') => true,
            Some(first) => {
                let width = match first {
                    0xF0.. => 4,
                    0xE0.. => 3,
                    0xC0.. => 2,
                    _ => 1,
                };
                rest.get(width) == Some(&b'\'')
            }
            None => false,
        }
    }
}

/// Die Stelle hinter der Klammer, die `open` schließt. Fehlt sie, das Ende.
pub(super) fn after_close(code: &str, open: usize) -> usize {
    let mut depth = 0usize;
    for (at, byte) in code.bytes().enumerate().skip(open) {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// Bereiche in Rust-Dateien, die nur für Tests da sind.
pub(super) fn rust_test_parts(code: &str) -> Vec<(usize, usize)> {
    const MARK: &str = "#[cfg(test)]";
    let mut parts = Vec::new();
    let mut from = 0;
    while let Some(found) = code[from..].find(MARK) {
        let start = from + found;
        let after = start + MARK.len();
        let brace = code[after..].find('{').map(|at| after + at);
        let semicolon = code[after..].find(';').map(|at| after + at);
        let end = match (brace, semicolon) {
            (Some(brace), semicolon) if semicolon.is_none_or(|s| brace < s) => {
                after_close(code, brace)
            }
            (_, Some(semicolon)) => semicolon + 1,
            _ => code.len(),
        };
        parts.push((start, end));
        from = end;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(text: &str, language: Language) -> String {
        let out = code_only(text, language);
        assert_eq!(out.len(), text.len());
        assert_eq!(out.matches('\n').count(), text.matches('\n').count());
        out
    }

    #[test]
    fn rust_texte_und_kommentare() {
        let out = code(
            "let a = \"x == y\"; // a == b\n/* c /* d */ == */ let b = r#\"\"==\"\"#; let c = '\"'; fn f<'a>(x: &'a str) -> bool { 'ä' == e }",
            Language::Rust,
        );
        assert_eq!(out.matches("==").count(), 1, "{out}");
        assert!(out.contains("fn f<'a>(x: &'a str)"));
        assert!(out.ends_with("== e }"));
    }

    #[test]
    fn script_vorlagen_regex_und_apostrophe() {
        let out = code(
            "const a = `x == ${b === `y${c}`} == z`; const r = /[/\"]==/g; const d = a / b / c;\n<p>Don't == </p>\nx !== y",
            Language::Script,
        );
        assert!(out.contains("${b === `"), "{out}");
        assert!(out.contains("a / b / c;"));
        assert!(out.ends_with("x !== y"));
        assert_eq!(out.matches("==").count(), 2, "{out}");
    }

    #[test]
    fn python_und_go() {
        let out = code(
            "x = '''\na == b\n''' # c == d\ny = \"\\\" ==\" == z",
            Language::Python,
        );
        assert_eq!(out.matches("==").count(), 1, "{out}");
        let out = code("a := `\\` == '`' // ==", Language::Go);
        assert_eq!(out.matches("==").count(), 1, "{out}");
    }

    #[test]
    fn unvollstaendiges_bricht_nicht_ab() {
        for text in [
            "\"", "'", "`${", "/*", "r#\"", "'\\", "\"\\", "/", "`\\", "ä'",
        ] {
            for language in [
                Language::Rust,
                Language::Script,
                Language::Python,
                Language::Go,
            ] {
                code(text, language);
            }
        }
    }

    #[test]
    fn testteile_in_rust() {
        let text = "fn a() {}\n#[cfg(test)]\nmod tests { fn b() {} }\nfn c() {}\n#[cfg(test)]\nuse x;\nfn d() {}";
        let parts = rust_test_parts(text);
        let inside: Vec<&str> = parts.iter().map(|(a, b)| &text[*a..*b]).collect();
        assert!(inside[0].ends_with("{ fn b() {} }"));
        assert!(inside[1].ends_with("use x;"));
    }
}
