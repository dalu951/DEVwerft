//! Doppelter Code: gleiche Zeilen an zwei Stellen. Abstände, Kommentare und
//! Zeilen ohne Inhalt wie `});` spielen keine Rolle.

use std::collections::HashMap;

use super::source::Source;
use super::{Find, Kind, Place};

/// So viele gleiche Zeilen hintereinander sind kein Zufall mehr.
const WINDOW: usize = 8;
/// So viele Zeichen müssen es dabei mindestens sein.
const CHARS: usize = 160;

struct Line {
    source: usize,
    number: usize,
    text: String,
}

pub fn find(sources: &[Source<'_>]) -> Vec<Find> {
    let mut lines = Vec::new();
    for (at, source) in sources.iter().enumerate().filter(|(_, s)| !s.data) {
        collect(at, source, &mut lines);
    }
    let mut seen: HashMap<Vec<&str>, usize> = HashMap::new();
    let mut finds = Vec::new();
    let mut at = 0;
    while at + WINDOW <= lines.len() {
        let window = &lines[at..at + WINDOW];
        let chars: usize = window.iter().map(|l| l.text.len()).sum();
        if window[WINDOW - 1].source != window[0].source || chars < CHARS {
            at += 1;
            continue;
        }
        let key: Vec<&str> = window.iter().map(|l| l.text.as_str()).collect();
        let first = *seen.entry(key).or_insert(at);
        // Was sich überlappt, wiederholt sich nur in sich selbst.
        if first + WINDOW > at {
            at += 1;
            continue;
        }
        let mut length = WINDOW;
        while let (Some(old), Some(new)) = (lines.get(first + length), lines.get(at + length))
            && first + length < at
            && old.source == lines[first].source
            && new.source == lines[at].source
            && old.text == new.text
        {
            length += 1;
        }
        let place = |from: usize| Place {
            path: sources[lines[from].source].path.to_string(),
            from: lines[from].number,
            to: lines[from + length - 1].number,
        };
        finds.push(Find {
            kind: Kind::Double,
            places: vec![place(first), place(at)],
            name: None,
            lines: length,
        });
        at += length;
    }
    finds
}

fn collect(at: usize, source: &Source<'_>, lines: &mut Vec<Line>) {
    let mut importing = false;
    for (index, (code, text)) in source.code.lines().zip(source.text.lines()).enumerate() {
        let code = code.trim();
        // Gleiche Importe sind kein doppelter Code.
        if importing {
            importing = !code.contains("from") && !code.ends_with(';');
            continue;
        }
        if code.starts_with("import ")
            || code.starts_with("export {")
            || code.starts_with("export *")
        {
            importing = !code.contains(['"', '\'']) && !code.ends_with(';');
            continue;
        }
        if code.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
            continue;
        }
        lines.push(Line {
            source: at,
            number: index + 1,
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
        });
    }
}
