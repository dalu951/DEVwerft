//! Ob ein Satz auf ein Ereignis wartet: „wenn ein neues Issue kommt“, „wenn mein Produkt ausfällt“.

use std::sync::LazyLock;

use regex::Regex;

use super::super::{CiResult, Filter, ProductChange};
use super::text::{Span, Words};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Subject {
    Issue,
    Comment,
    Ci,
    Pull,
    Release,
    /// Gibt es, aber keine Automation kann darauf warten.
    Other,
}

/// Worauf ein Satz auch warten kann, ohne dass das Wort allein schon ein Ereignis meint: „wenn die
/// Seite langsam lädt“.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Thing {
    Product,
    Version,
    Care,
    Automation,
    Outage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Event {
    Issue(Filter),
    Comment(Filter),
    /// Ohne Ergebnis, wenn der Satz keines nennt.
    Ci(Option<CiResult>),
    Merged(Filter),
    Release,
    /// Ebenso.
    Product(Option<ProductChange>),
    Care,
    After,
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
    } else if starts(&["pull", "pr", "prs", "merge", "merges"]) {
        Some(Subject::Pull)
    } else if starts(&["release", "releases"]) {
        Some(Subject::Release)
    } else if starts(&["push", "commit", "commits"]) {
        Some(Subject::Other)
    } else {
        None
    }
}

fn thing(w: &Words, i: usize) -> Option<Thing> {
    Some(match w.word(i) {
        "produkt" | "produkts" | "seite" | "webseite" | "website" | "webapp" | "web-app"
        | "homepage" | "app" | "shop" | "product" | "site" | "page" => Thing::Product,
        "version" | "versionen" | "versions" => Thing::Version,
        "pflege" | "repo-pflege" | "projektpflege" | "wartung" | "repo-care" | "maintenance" => {
            Thing::Care
        }
        "care" if w.before(i) == "repo" => Thing::Care,
        "automation" | "automations" | "automatisierung" => Thing::Automation,
        "ausfall" | "ausfälle" | "ausfällen" | "störung" | "störungen" | "outage" | "outages"
        | "downtime" => Thing::Outage,
        _ => return None,
    })
}

/// „eine neue Version von Svelte“ ist nicht die des Projekts.
fn of_something_else(w: &Words, noun: usize) -> bool {
    const OWN: &[&str] = &[
        "mir", "uns", "meinem", "meiner", "unserem", "unserer", "diesem", "dem", "me", "us", "my",
        "our", "this", "the", "mein", "mich",
    ];
    w.is(noun + 1, &["von", "of", "für", "for"]) && !w.is(noun + 2, OWN)
}

/// Kommt „merge“ hier als Vorgang vor? „Merge Request“ allein ist noch keiner.
fn merging(w: &Words, span: &Span) -> bool {
    span.clone().any(|i| {
        let word = w.word(i);
        ["zusammengef", "zusammenf", "gemerg", "merged", "gemerged"]
            .iter()
            .any(|stem| word.starts_with(stem))
            || (w.is(i, &["merge", "merges"]) && !w.is(i + 1, &["request", "requests"]))
    })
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
            phrase(w, i).or_else(|| phrase_about(w, i))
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
    let named = |mut range: Span| range.find_map(|i| Some((i, subject(w.word(i))?)));
    // „Ordne jedes Issue ein, sobald es eröffnet wird“
    let refers = (start + 1..end).any(|i| w.is(i, &["es", "er", "eines", "einer", "it", "one"]));
    let Some((noun, found)) =
        named(span.clone()).or_else(|| refers.then(|| named(0..start)).flatten())
    else {
        let named = |mut range: Span| range.find_map(|i| Some((i, thing(w, i)?)));
        let (noun, found) =
            named(span.clone()).or_else(|| refers.then(|| named(0..start)).flatten())?;
        return clause_about(w, &span, noun, found);
    };
    let has = |stems: &[&str]| {
        span.clone()
            .any(|i| stems.iter().any(|s| w.word(i).starts_with(s)))
    };
    let negated = negated(w, &span);
    if found == Subject::Ci {
        return Some(Event::Ci(if negated { None } else { result(&has) }));
    }
    let fresh = has(FRESH);
    match found {
        Subject::Issue if fresh && !negated => Some(Event::Issue(filter(w.slice(&span)))),
        Subject::Comment if fresh && !negated => Some(Event::Comment(filter(w.slice(&span)))),
        Subject::Pull if merging(w, &span) && !negated => {
            Some(Event::Merged(filter(w.slice(&span))))
        }
        Subject::Release
            if (fresh || has(PUBLISHED)) && !negated && !of_something_else(w, noun) =>
        {
            Some(Event::Release)
        }
        _ => Some(Event::Unsupported),
    }
}

const FRESH: &[&str] = &[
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
];
const PUBLISHED: &[&str] = &["veröffentlich", "erschein", "publish", "raus", "out"];
const OVER: &[&str] = &[
    "fertig",
    "beend",
    "durch",
    "endet",
    "gelauf",
    "abgeschlossen",
    "finish",
    "done",
    "complet",
    "ends",
    "ran",
];

fn negated(w: &Words, span: &Span) -> bool {
    span.clone().any(|i| {
        w.is(i, &["nicht", "not", "nie", "never", "no"])
            || w.word(i).starts_with("kein")
            || w.word(i).ends_with("n't")
    })
}

/// „wenn mein Produkt ausfällt“, „wenn die Pflege fertig ist“
fn clause_about(w: &Words, span: &Span, noun: usize, found: Thing) -> Option<Event> {
    let has = |stems: &[&str]| {
        span.clone()
            .any(|i| stems.iter().any(|s| w.word(i).starts_with(s)))
    };
    let negated = negated(w, span);
    match found {
        Thing::Product => product(w, span, negated).map(|on| Event::Product(Some(on))),
        Thing::Outage => Some(Event::Product(None)),
        Thing::Version if (has(FRESH) || has(PUBLISHED)) && !negated => {
            Some(if of_something_else(w, noun) {
                Event::Unsupported
            } else {
                Event::Release
            })
        }
        Thing::Care if has(OVER) && !negated => Some(Event::Care),
        Thing::Automation if has(OVER) && !negated => Some(Event::After),
        Thing::Automation => Some(Event::Unsupported),
        Thing::Version | Thing::Care => None,
    }
}

/// Fällt es aus oder ist es wieder da?
fn product(w: &Words, span: &Span, negated: bool) -> Option<ProductChange> {
    let is = |any: &[&str]| span.clone().any(|i| w.is(i, any));
    let broken = is(&[
        "down",
        "offline",
        "weg",
        "unreachable",
        "unavailable",
        "ausfällt",
        "ausgefallen",
        "ausfall",
        "gestört",
        "störung",
        "störungen",
        "unerreichbar",
    ]);
    let there = is(&[
        "erreichbar",
        "online",
        "da",
        "läuft",
        "lädt",
        "antwortet",
        "funktioniert",
        "geht",
        "reachable",
        "available",
        "up",
        "responds",
        "responding",
        "works",
        "loads",
        "loading",
        "working",
    ]);
    let again = is(&["wieder", "back", "again"]);
    match (broken, there, negated) {
        (true, _, true) => Some(ProductChange::Up),
        (true, true, _) if again => Some(ProductChange::Any),
        (true, ..) if is(&["back", "recovers"]) => Some(ProductChange::Any),
        (true, ..) => Some(ProductChange::Down),
        (false, true, true) => Some(ProductChange::Down),
        (false, true, false) if again => Some(ProductChange::Up),
        _ => None,
    }
}

/// „bei einer Störung“, „nach jeder Pflege“, „nach der Automation „Wochenbericht““
fn phrase_about(w: &Words, start: usize) -> Option<Event> {
    let mut i = start + 1;
    while w.is(i, EACH)
        || w.is(
            i,
            &[
                "der", "dem", "den", "einer", "einem", "neuen", "neuer", "meiner", "the", "a",
                "an", "new", "another", "anderen", "any",
            ],
        )
    {
        i += 1;
    }
    let words = start + 1..i;
    let each = words.clone().any(|i| w.is(i, EACH));
    let fresh = words.clone().any(|i| w.is(i, &["neuen", "neuer", "new"]));
    let after = w.is(start, &["nach", "after"]);
    match thing(w, i)? {
        // Danach kann auch heißen: wenn es vorbei ist.
        Thing::Outage if after => Some(Event::Product(None)),
        Thing::Outage if each || w.is(start, &["bei", "on", "upon"]) => {
            Some(Event::Product(Some(ProductChange::Down)))
        }
        Thing::Version if each || (fresh && w.is(start, &["bei", "on", "upon"])) => {
            Some(if of_something_else(w, i) {
                Event::Unsupported
            } else {
                Event::Release
            })
        }
        Thing::Care if after => Some(Event::Care),
        Thing::Automation if after && !words.is_empty() => Some(Event::After),
        _ => None,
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
        "merged",
        "gemergten",
        "gemergtem",
        "zusammengeführten",
        "zusammengeführtem",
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
        // „nach jedem Merge“, „nach jedem gemergten Pull Request“
        Subject::Pull if merging(w, &(start + 1..i + 1)) => Some(Event::Merged(Filter::default())),
        Subject::Release if !of_something_else(w, i) => Some(Event::Release),
        Subject::Pull | Subject::Release | Subject::Other => Some(Event::Unsupported),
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
