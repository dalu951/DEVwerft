//! Ob ein Satz auf etwas beim Git-Dienst wartet: „wenn ein neues Issue kommt“.

use std::sync::LazyLock;

use regex::Regex;

use super::super::{CiResult, Filter};
use super::text::{Span, Words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Issue,
    Comment,
    Ci,
    /// Gibt es, aber keine Automation kann darauf warten.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Event {
    Issue(Filter),
    Comment(Filter),
    /// Ohne Ergebnis, wenn der Satz keines nennt.
    Ci(Option<CiResult>),
    Unsupported,
}

const CLAUSE: &[&str] = &["wenn", "sobald", "falls", "when", "whenever", "if", "once"];
const EACH: &[&str] = &["jedem", "jeder", "jedes", "jede", "jeden", "every", "each"];
/// So weit reicht ein Nebensatz ohne Komma höchstens.
const REACH: usize = 14;

fn subject(word: &str) -> Option<Subject> {
    let starts = |any: &[&str]| {
        any.iter()
            .any(|a| word == *a || word.starts_with(&format!("{a}-")))
    };
    if word.starts_with("issue") {
        Some(Subject::Issue)
    } else if word.starts_with("kommentar") || word == "comment" || word == "comments" {
        Some(Subject::Comment)
    } else if starts(&["ci", "pipeline", "pipelines", "build", "builds", "workflow"]) {
        Some(Subject::Ci)
    } else if starts(&[
        "pull", "pr", "prs", "merge", "push", "commit", "commits", "release",
    ]) {
        Some(Subject::Other)
    } else {
        None
    }
}

/// Das erste Ereignis im Satz.
pub(super) fn scan(w: &Words) -> Option<Event> {
    let mut other = None;
    for i in 0..w.len() {
        // „every time an issue is opened“
        let time = w.word(i) == "time" && EACH.contains(&w.before(i));
        let found = if w.is(i, CLAUSE) || time {
            clause(w, i)
        } else if w.is(i, &["bei", "nach", "für", "on", "after", "for", "upon"]) {
            phrase(w, i)
        } else {
            None
        };
        match found {
            Some(Event::Unsupported) => other = found,
            Some(_) => return found,
            None => {}
        }
    }
    other
}

/// „wenn die CI rot wird“
fn clause(w: &Words, start: usize) -> Option<Event> {
    let end = (start + 1..w.len().min(start + REACH))
        .find(|i| w.is(*i, &[",", ":", ";", ".", "!", "?"]))
        .unwrap_or(w.len().min(start + REACH));
    let span = start..end;
    let named = |range: Span| range.clone().find_map(|i| subject(w.word(i)));
    let found = named(span.clone()).or_else(|| {
        // „Ordne jedes Issue ein, sobald es eröffnet wird“
        (start + 1..end)
            .any(|i| w.is(i, &["es", "er", "eines", "einer", "it", "one"]))
            .then(|| named(0..start))
            .flatten()
    })?;
    let has = |stems: &[&str]| {
        span.clone()
            .any(|i| stems.iter().any(|s| w.word(i).starts_with(s)))
    };
    let negated = span.clone().any(|i| {
        w.is(i, &["nicht", "not", "nie", "never", "no"])
            || w.word(i).starts_with("kein")
            || w.word(i).ends_with("n't")
    });
    if found == Subject::Ci {
        return Some(Event::Ci(if negated { None } else { result(&has) }));
    }
    let fresh = has(&[
        "neu",
        "new",
        "komm",
        "eingeh",
        "rein",
        "eröffn",
        "erstell",
        "angeleg",
        "geöffn",
        "aufmach",
        "aufgemach",
        "open",
        "create",
        "arriv",
        "comes",
        "file",
        "post",
        "schreib",
        "geschrieb",
        "write",
        "hinzu",
        "eintriff",
    ]);
    match found {
        Subject::Issue if fresh && !negated => Some(Event::Issue(filter(w.slice(&span)))),
        Subject::Comment if fresh && !negated => Some(Event::Comment(filter(w.slice(&span)))),
        _ => Some(Event::Unsupported),
    }
}

/// „bei jedem neuen Issue“, „nach jedem CI-Lauf“
fn phrase(w: &Words, start: usize) -> Option<Event> {
    let between = [
        "neuen",
        "neuem",
        "neue",
        "neues",
        "new",
        "a",
        "an",
        "any",
        "einem",
        "einer",
        "roter",
        "rotem",
        "grüner",
        "grünem",
        "red",
        "green",
        "failed",
        "successful",
        "finished",
    ];
    let mut i = start + 1;
    while w.is(i, EACH) || w.is(i, &between) {
        i += 1;
    }
    let found = subject(w.word(i))?;
    let words = start + 1..i;
    let has = |stems: &[&str]| {
        words
            .clone()
            .any(|i| stems.iter().any(|s| w.word(i).starts_with(s)))
    };
    let each = words.clone().any(|i| w.is(i, EACH));
    // „für neue Issues“ und „nach neuen Issues schauen“ gehören zum Auftrag.
    let fresh = each || (has(&["neu", "new"]) && w.is(start, &["bei", "on", "upon"]));
    match found {
        Subject::Ci => match result(&has) {
            Some(result) => Some(Event::Ci(Some(result))),
            None => each.then_some(Event::Ci(Some(CiResult::Any))),
        },
        _ if !fresh => None,
        Subject::Issue => Some(Event::Issue(Filter::default())),
        Subject::Comment => Some(Event::Comment(Filter::default())),
        Subject::Other => Some(Event::Unsupported),
    }
}

fn result(has: &dyn Fn(&[&str]) -> bool) -> Option<CiResult> {
    let red = has(&[
        "rot",
        "fehl",
        "scheiter",
        "gescheiter",
        "kaputt",
        "abbrich",
        "red",
        "fail",
        "break",
        "broke",
    ]);
    let green = has(&["grün", "erfolg", "klappt", "green", "pass", "succe"]);
    let any = has(&[
        "fertig", "beend", "durch", "endet", "finish", "done", "complet", "ends",
    ]);
    match (red, green, any) {
        (true, false, _) => Some(CiResult::Red),
        (false, true, _) => Some(CiResult::Green),
        (false, false, true) => Some(CiResult::Any),
        _ => None,
    }
}

/// Einschränkungen, die der Auslöser selbst kennt. Alle anderen bleiben im Auftrag stehen.
fn filter(clause: &str) -> Filter {
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"[„“”"«»]([^„“”"«»]{1,100})[„“”"«»]"#).expect("regex"));
    static MINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:von mir|by me|from me)\b").expect("regex"));
    Filter {
        contains: QUOTED
            .captures(clause)
            .map(|c| c[1].trim().to_string())
            .unwrap_or_default(),
        mine_only: MINE.is_match(clause),
    }
}
