//! Zerlegt einen Satz in Wörter, Zahlen und Zeichen und weiß noch, wo sie standen.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

use super::days;

pub(super) struct Token<'a> {
    /// In Kleinbuchstaben, zum Vergleichen.
    pub text: String,
    pub raw: &'a str,
    /// Stelle im Satz, in Bytes.
    pub at: Range<usize>,
}

pub(super) struct Words<'a> {
    sentence: &'a str,
    tokens: Vec<Token<'a>>,
}

/// Eine Stelle, gezählt in Wörtern.
pub(super) type Span = Range<usize>;

impl<'a> Words<'a> {
    pub fn new(sentence: &'a str) -> Self {
        static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?i)\b[ap]\.\s?m\b\.?|\p{L}[\p{L}\p{M}'’]*(?:-\p{L}[\p{L}\p{M}'’]*)*|\d+|\S",
            )
            .expect("regex")
        });
        let mut tokens = Vec::new();
        for found in TOKEN.find_iter(sentence) {
            let parts: Vec<&str> = found.as_str().split('-').collect();
            // „Mo-Fr“ sind zwei Tage, „Nacht-Builds“ ist ein Wort.
            if parts.len() == 2 && parts.iter().all(|p| days::is_day(p)) {
                let dash = found.start() + parts[0].len();
                for at in [found.start()..dash, dash..dash + 1, dash + 1..found.end()] {
                    tokens.push(Token::new(sentence, at));
                }
            } else {
                tokens.push(Token::new(sentence, found.range()));
            }
        }
        Self { sentence, tokens }
    }

    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    pub fn raw(&self, i: usize) -> &str {
        self.tokens.get(i).map_or("", |t| t.raw)
    }

    /// Das Wort an dieser Stelle, dahinter und davor ist alles leer.
    pub fn word(&self, i: usize) -> &str {
        self.tokens.get(i).map_or("", |t| &t.text)
    }

    pub fn before(&self, i: usize) -> &str {
        i.checked_sub(1).map_or("", |i| self.word(i))
    }

    pub fn is(&self, i: usize, any: &[&str]) -> bool {
        any.contains(&self.word(i))
    }

    /// Steht das Wort ohne Abstand hinter dem davor?
    pub fn glued(&self, i: usize) -> bool {
        i > 0 && i < self.len() && self.tokens[i - 1].at.end == self.tokens[i].at.start
    }

    pub fn slice(&self, span: &Span) -> &'a str {
        match (self.tokens.get(span.start), span.end.checked_sub(1)) {
            (Some(first), Some(last)) if last >= span.start => {
                let last = &self.tokens[last.min(self.len() - 1)];
                &self.sentence[first.at.start..last.at.end]
            }
            _ => "",
        }
    }

    /// Der Satz ohne diese Stellen, als neuer Satz.
    pub fn without(&self, spans: &[Span]) -> String {
        const FILLERS: &[&str] = &[
            "immer",
            "jeweils",
            "stets",
            "pünktlich",
            "nur",
            "always",
            "only",
        ];
        let mut cut: Vec<Range<usize>> = spans
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| {
                let mut start = s.start;
                while start > 0 && self.is(start - 1, FILLERS) {
                    start -= 1;
                }
                self.tokens[start].at.start..self.tokens[s.end - 1].at.end
            })
            .collect();
        cut.sort_by_key(|r| r.start);
        let (mut left, mut from) = (String::new(), 0);
        for range in cut {
            if range.start > from {
                left.push_str(&self.sentence[from..range.start]);
                left.push(' ');
            }
            from = from.max(range.end);
        }
        left.push_str(&self.sentence[from..]);
        tidy(&left)
    }
}

impl<'a> Token<'a> {
    fn new(sentence: &'a str, at: Range<usize>) -> Self {
        let raw = &sentence[at.clone()];
        Self {
            text: raw.to_lowercase().replace('’', "'"),
            raw,
            at,
        }
    }
}

/// Räumt auf, was nach dem Herausnehmen an Lücken und Satzzeichen übrig ist.
fn tidy(text: &str) -> String {
    static STEPS: LazyLock<[(Regex, &str); 5]> = LazyLock::new(|| {
        [
            (r"[^\S\n]+", " "),
            (r"\s+([,.;:!?])", "$1"),
            (r"[,;:]+([,.;:!?])", "$1"),
            (r"^[\s,.;:!?–-]+(?:(?i:und|and|dann|then)\s+)?", ""),
            (r"[\s,;:–-]+$", ""),
        ]
        .map(|(pattern, to)| (Regex::new(pattern).expect("regex"), to))
    });
    let mut text = text.to_string();
    for (pattern, to) in STEPS.iter() {
        text = pattern.replace_all(&text, *to).into_owned();
    }
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => text,
    }
}
