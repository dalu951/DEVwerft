//! Ob ein Satz einen Tag im Monat nennt: „am 1. jedes Monats“, „am Monatsende“, „monatlich“.

use super::text::{Span, Words};

/// Kürzere Monate nehmen ihren letzten Tag.
const LAST: u8 = 31;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Month {
    /// Leer, wenn der Tag fehlt. Mehrere sind eine Frage.
    pub days: Vec<u8>,
    pub span: Span,
    /// „monatlich“ oder „am Monatsende“ kann auch zum Auftrag gehören und gilt nur, wenn sonst
    /// nichts dasteht.
    pub loose: bool,
}

const MONTH: &[&str] = &["monat", "monats", "month"];
const EVERY: &[&str] = &[
    "jeden", "jedes", "jeder", "jedem", "every", "each", "pro", "a", "per",
];
const ADVERB: &[&str] = &["monatlich", "monthly"];

pub(super) fn scan(w: &Words) -> Option<Month> {
    let mut loose = None;
    for i in 0..w.len() {
        if let Some(found) = dated(w, i).or_else(|| monthly(w, i)).or_else(|| edge(w, i)) {
            if !found.loose {
                return Some(found);
            }
            loose = loose.or(Some(found));
        }
    }
    loose
}

/// „1.“, „15th“, „ersten“, „letzten“
fn ordinal(w: &Words, i: usize) -> Option<(u8, usize)> {
    const NAMES: [(&str, u8); 26] = [
        ("ersten", 1),
        ("erster", 1),
        ("first", 1),
        ("zweiten", 2),
        ("second", 2),
        ("dritten", 3),
        ("third", 3),
        ("vierten", 4),
        ("fourth", 4),
        ("fünften", 5),
        ("fifth", 5),
        ("sechsten", 6),
        ("sixth", 6),
        ("siebten", 7),
        ("seventh", 7),
        ("achten", 8),
        ("eighth", 8),
        ("neunten", 9),
        ("ninth", 9),
        ("zehnten", 10),
        ("tenth", 10),
        ("fünfzehnten", 15),
        ("fifteenth", 15),
        ("zwanzigsten", 20),
        ("letzten", LAST),
        ("last", LAST),
    ];
    let word = w.word(i);
    if let Some((_, day)) = NAMES.iter().find(|(name, _)| *name == word) {
        return Some((*day, i + 1));
    }
    let day = word.parse::<u8>().ok().filter(|d| (1..=31).contains(d))?;
    let ending = w.glued(i + 1) && w.is(i + 1, &[".", "st", "nd", "rd", "th", "ten", "sten"]);
    Some((day, i + 1 + usize::from(ending)))
}

/// „1.“, „1. und 15.“, dahinter vielleicht „Tag“.
fn ordinals(w: &Words, start: usize) -> Option<(Vec<u8>, usize)> {
    let (first, mut end) = ordinal(w, start)?;
    let mut days = vec![first];
    loop {
        let mut next = end;
        while w.is(
            next,
            &[
                ",", "und", "and", "oder", "or", "&", "/", "am", "on", "the", "zum",
            ],
        ) {
            next += 1;
        }
        match ordinal(w, next).filter(|_| next > end) {
            Some((day, after)) => {
                days.push(day);
                end = after;
            }
            None => break,
        }
    }
    days.sort_unstable();
    days.dedup();
    if w.is(end, &["tag", "tage", "day", "days", "kalendertag"]) {
        end += 1;
    }
    Some((days, end))
}

/// „des Monats“, „jeden Monats“, „of every month“, „monatlich“
fn of_month(w: &Words, start: usize) -> Option<usize> {
    if w.is(start, ADVERB) {
        return Some(start + 1);
    }
    let mut at = start;
    while w.is(
        at,
        &["des", "im", "in", "of", "the", "eines", "einem", "dem"],
    ) || w.is(at, EVERY)
    {
        at += 1;
    }
    (at > start && w.is(at, MONTH)).then_some(at + 1)
}

/// Nimmt „jeweils am“, „on the“ davor mit. Ohne so ein Wort ist „vom 1. des Monats“ kein Termin.
fn led(w: &Words, i: usize) -> Option<usize> {
    let mut start = i;
    while start > 0
        && w.is(
            start - 1,
            &["am", "zum", "on", "at", "the", "every", "jeden"],
        )
    {
        start -= 1;
    }
    let bare = start == i && i > 0 && !w.is(i - 1, &[",", ":", ";", ".", "jeweils", "immer"]);
    // „until the 1st of the month“
    let bound = w.is(
        start.wrapping_sub(1),
        &[
            "bis", "until", "till", "by", "since", "seit", "from", "ab", "vor", "before",
        ],
    );
    (!bare && !bound).then_some(start)
}

/// „am 15. jedes Monats“, „on the last day of the month“
fn dated(w: &Words, i: usize) -> Option<Month> {
    let (days, next) = ordinals(w, i)?;
    let end = of_month(w, next)?;
    Some(Month {
        days,
        span: led(w, i)?..end,
        loose: false,
    })
}

/// „jeden Monat am 15.“, „einmal im Monat“, „monatlich“
fn monthly(w: &Words, i: usize) -> Option<Month> {
    let once = w.is(i, &["einmal", "once"]);
    let adjective = ["the", "a", "our", "my", "this", "your"].contains(&w.before(i));
    let (end, firm) = if w.is(i, ADVERB) && !adjective {
        (i + 1, false)
    } else if once {
        (of_month(w, i + 1)?, true)
    } else if w.is(i, EVERY) && !w.is(i, &["pro", "a", "per"]) && w.is(i + 1, MONTH) {
        (i + 2, true)
    } else {
        return None;
    };
    let mut at = end;
    while w.is(at, &[",", "am", "zum", "on", "the", "jeweils"]) {
        at += 1;
    }
    match ordinals(w, at).filter(|_| at > end) {
        // „jeden Monat am ersten Montag“
        Some((_, next)) if super::days::is_day(w.raw(next)) => None,
        Some((days, end)) => Some(Month {
            days,
            span: i..end,
            loose: false,
        }),
        None => Some(Month {
            days: Vec::new(),
            span: i..end,
            loose: !firm,
        }),
    }
}

/// „am Monatsende“, „Anfang jeden Monats“, „at the end of the month“
fn edge(w: &Words, i: usize) -> Option<Month> {
    let (day, end) = match w.word(i) {
        "monatsende" | "monatsletzten" => (LAST, i + 1),
        "monatsanfang" | "monatsersten" | "monatsbeginn" => (1, i + 1),
        "ende" | "end" => (LAST, of_month(w, i + 1)?),
        "anfang" | "beginn" | "beginning" | "start" => (1, of_month(w, i + 1)?),
        _ => return None,
    };
    Some(Month {
        days: vec![day],
        span: led(w, i)?..end,
        // „am Ende jeden Monats“ ist ein Termin, „am Ende des Monats“ vielleicht nicht.
        loose: !(i + 1..end).any(|at| w.is(at, EVERY)),
    })
}
