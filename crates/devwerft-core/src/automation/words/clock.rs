//! Welche Uhrzeiten ein Satz nennt. Eindeutig ist nur, was keine zweite Lesart hat: „um 8 Uhr“
//! und „8 pm“, aber nicht „at 8“ oder „um 3“.

use super::Clock;
use super::days::{Part, part_phrase};
use super::text::{Span, Words};

/// Eine genannte Uhrzeit oder zwei, die zusammengehören („zwischen 8 und 10“).
#[derive(Debug, Clone)]
pub(super) struct Mention {
    pub span: Span,
    times: Vec<Raw>,
    /// „gegen“, „vor“, „zwischen … und“
    vague: bool,
    part: Option<Part>,
}

#[derive(Debug, Clone, Copy)]
struct Raw {
    hour: u8,
    minute: u8,
    /// Mit führender Null oder über 12: Hier gibt es keine zweite Lesart.
    exact: bool,
    midnight: bool,
    pm: Option<bool>,
    english: bool,
    /// Steht „Uhr“, ein Doppelpunkt oder „am“ dabei? Sonst ist es nur eine Zahl.
    marked: bool,
    /// „viertel acht“ versteht nicht jeder gleich.
    regional: bool,
}

/// Was eine Nennung bedeutet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Meaning {
    One(Clock),
    /// Mitternacht zwischen zwei Tagen.
    Midnight,
    /// Vor oder nach Mittag?
    HalfDay(Vec<Clock>),
    Vague(Vec<Clock>),
}

impl Meaning {
    pub fn options(&self) -> Vec<Clock> {
        match self {
            Meaning::One(clock) => vec![*clock],
            Meaning::Midnight => vec![Clock { hour: 0, minute: 0 }],
            Meaning::HalfDay(all) | Meaning::Vague(all) => all.clone(),
        }
    }
}

/// Zahlen von 0 bis 59, auch als Wort.
pub(super) fn number(word: &str) -> Option<u8> {
    const GERMAN: [&str; 25] = [
        "null",
        "eins",
        "zwei",
        "drei",
        "vier",
        "fünf",
        "sechs",
        "sieben",
        "acht",
        "neun",
        "zehn",
        "elf",
        "zwölf",
        "dreizehn",
        "vierzehn",
        "fünfzehn",
        "sechzehn",
        "siebzehn",
        "achtzehn",
        "neunzehn",
        "zwanzig",
        "einundzwanzig",
        "zweiundzwanzig",
        "dreiundzwanzig",
        "vierundzwanzig",
    ];
    if !word.is_empty() && word.len() <= 2 && word.bytes().all(|b| b.is_ascii_digit()) {
        return word.parse().ok().filter(|n| *n < 60);
    }
    if word == "ein" {
        return Some(1);
    }
    let at = GERMAN.iter().position(|n| *n == word);
    at.or_else(|| english(word)).map(|n| n as u8)
}

fn english(word: &str) -> Option<usize> {
    const ENGLISH: [&str; 13] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve",
    ];
    ENGLISH.iter().position(|n| *n == word)
}

const VAGUE: &[&str] = &[
    "gegen",
    "ca",
    "circa",
    "etwa",
    "ungefähr",
    "around",
    "about",
    "ab",
    "bis",
    "vor",
    "nach",
    "zwischen",
    "before",
    "after",
    "by",
    "until",
    "between",
    "from",
    "von",
    "since",
    "seit",
];
const TO: &[&str] = &["bis", "to", "till", "until", "-", "–"];
const AND: &[&str] = &["und", "and", "oder", "or", "/", "&"];
/// Was hinter einer Zahl steht, wenn sie keine Uhrzeit ist: „um 8 Prozent“.
const UNITS: &[&str] = &[
    "prozent", "percent", "%", "€", "$", "euro", "dollar", "punkt", "punkte", "points", "mal",
    "times", "x", "stunde", "stunden", "hour", "hours", "minute", "minuten", "minutes", "sekunden",
    "seconds", "tag", "tage", "tagen", "day", "days", "woche", "wochen", "week", "weeks", "monate",
    "months", "zeilen", "lines", "zeichen", "grad", "mb", "gb", "kb",
];

/// Alle Uhrzeiten des Satzes.
pub(super) fn scan(w: &Words) -> Vec<Mention> {
    // Ohne „um“ oder „at“ entscheidet die Sprache des Satzes, ob „9:30“ zwei Lesarten hat.
    let count = |any: &[&str]| (0..w.len()).filter(|i| w.is(*i, any)).count();
    let english = count(&[
        "every", "each", "the", "at", "daily", "and", "what", "on", "to",
    ]) > count(&[
        "jeden", "jede", "der", "die", "das", "um", "täglich", "und", "was", "uhr",
    ]);
    let (mut found, mut i) = (Vec::new(), 0);
    while i < w.len() {
        match mention(w, i, english) {
            Some(one) => {
                i = one.span.end;
                found.push(one);
            }
            None => i += 1,
        }
    }
    found
}

fn mention(w: &Words, start: usize, english: bool) -> Option<Mention> {
    let (mut part, mut i) = match part_phrase(w, start, false) {
        Some((part, next)) => (Some(part), next),
        None => (None, start),
    };
    let mut vague = false;
    let mut lead = None;
    loop {
        if w.is(i, &["um", "at", "@"]) {
            lead = Some(w.word(i) == "um");
        } else if w.is(i, VAGUE) {
            vague = true;
            if w.word(i) == "gegen" {
                lead = Some(true);
            }
        } else if w.is(i, &["kurz", "shortly", "just"]) && w.is(i + 1, VAGUE) {
            vague = true;
            i += 1;
            lead = lead.or(Some(w.word(i - 1) == "kurz"));
        } else if !(w.is(i, &["punkt", "pünktlich", "genau", "exactly", "sharp"])
            || (w.word(i) == "." && w.glued(i) && vague))
        {
            break;
        }
        i += 1;
    }
    let english = lead.map_or(english, |um| !um);
    let (first, mut end) = time(w, i, english, lead == Some(true))?;
    let mut times = vec![first];
    while w.is(end, TO) || w.is(end, AND) {
        let Some((next, after)) = time(w, end + 1, english, lead == Some(true)) else {
            break;
        };
        // „8 Uhr und 3 Issues“
        if !next.marked && first.marked {
            break;
        }
        vague |= w.is(end, TO);
        times.push(next);
        end = after;
    }
    // Eine bloße Zahl ist nur mit „um“ davor eine Uhrzeit.
    if !times.iter().any(|t| t.marked) && lead.is_none() {
        return None;
    }
    // „between 8 and 10 am“ meint beide.
    let pm = times.last().and_then(|t| t.pm);
    let regional = times.iter().any(|t| t.regional);
    for time in &mut times {
        time.pm = time.pm.or(pm);
    }
    if let Some((after, next)) = part_phrase(w, end, false) {
        part = Some(after);
        end = next;
    }
    Some(Mention {
        span: start..end,
        times,
        vague: vague || regional,
        part,
    })
}

fn time(w: &Words, i: usize, english: bool, um: bool) -> Option<(Raw, usize)> {
    let raw = |hour: u8, minute: u8| Raw {
        hour,
        minute,
        exact: false,
        midnight: false,
        pm: None,
        english,
        marked: true,
        regional: false,
    };
    let whole = |i: usize| number(w.word(i)).filter(|h| *h <= 24);
    let earlier = |hour: u8| if hour <= 1 { 12 } else { hour - 1 };
    let quarter = w.is(i, &["viertel", "quarter"]);
    match w.word(i) {
        "mitternacht" | "midnight" => {
            let night = Raw {
                midnight: true,
                ..raw(0, 0)
            };
            return Some((night, i + 1));
        }
        "noon" | "midday" => {
            return Some((
                Raw {
                    exact: true,
                    ..raw(12, 0)
                },
                i + 1,
            ));
        }
        "halb" => {
            let hour = whole(i + 1)?;
            return Some(finish(w, raw(earlier(hour), 30), i + 2, um));
        }
        "dreiviertel" => {
            let hour = whole(i + 1)?;
            return Some(finish(w, raw(earlier(hour), 45), i + 2, um));
        }
        "half" if w.word(i + 1) == "past" => {
            return Some(finish(w, raw(whole(i + 2)?, 30), i + 3, um));
        }
        _ => {}
    }
    // „viertel vor neun“, „zehn nach 8“, „quarter to nine“
    let minutes = if quarter { Some(15) } else { number(w.word(i)) };
    if let Some(minutes) = minutes.filter(|m| (1..=30).contains(m))
        && w.is(i + 1, &["vor", "nach", "to", "past", "after"])
        && let Some(hour) = whole(i + 2)
        // „von 8 to 10“ ist ein Zeitraum.
        && (quarter || w.word(i + 1) != "to")
    {
        let time = if w.is(i + 1, &["vor", "to"]) {
            raw(earlier(hour), 60 - minutes)
        } else {
            raw(hour, minutes)
        };
        return Some(finish(w, time, i + 3, um));
    }
    if quarter {
        let hour = whole(i + 1).filter(|_| w.word(i) == "viertel")?;
        let time = Raw {
            regional: true,
            ..raw(earlier(hour), 15)
        };
        return Some(finish(w, time, i + 2, um));
    }

    let hour = whole(i)?;
    let two = |at: usize| {
        (w.word(at).len() == 2)
            .then(|| number(w.word(at)))
            .flatten()
    };
    let digits = w.word(i).starts_with(|c: char| c.is_ascii_digit());
    let mut time = Raw {
        exact: w.word(i).starts_with('0'),
        english: english || super::clock::english(w.word(i)).is_some(),
        marked: false,
        ..raw(hour, 0)
    };
    let mut end = i + 1;
    if digits && w.is(end, &[":", "."]) && w.glued(end) && w.glued(end + 1) {
        let Some(minute) = two(end + 1) else {
            // „um 3.5“
            return None;
        };
        let colon = w.word(end) == ":";
        // „8.30“ ohne „Uhr“ kann alles Mögliche sein.
        if !colon && w.word(end + 2) != "uhr" && !um && !w.is(i.wrapping_sub(1), &["at"]) {
            return None;
        }
        time.minute = minute;
        time.marked = true;
        end += 2;
    }
    // „18h“, „7 Uhr 30“
    if w.word(end) == "uhr" || (w.word(end) == "h" && w.glued(end)) {
        time.marked = true;
        time.english = false;
        end += 1;
        if time.minute == 0
            && let Some(minute) =
                two(end).filter(|_| !w.is(end + 1, UNITS) && w.word(end + 1) != "uhr")
        {
            time.minute = minute;
            end += 1;
        }
    }
    let (time, end) = finish(w, time, end, um);
    if hour == 24 && time.minute > 0 {
        return None;
    }
    if !time.marked && (w.is(end, UNITS) || (w.word(end) == "." && w.glued(end + 1))) {
        return None;
    }
    Some((time, end))
}

/// Was hinter der Uhrzeit noch dazugehört: „Uhr“, „o'clock“, „am“, „p.m.“.
fn finish(w: &Words, mut time: Raw, mut end: usize, um: bool) -> (Raw, usize) {
    if w.is(end, &["uhr", "o'clock"]) {
        time.marked = true;
        time.english = w.word(end) != "uhr";
        end += 1;
    }
    let word = w.word(end);
    // „um 8 am Abend“ ist nicht „8 am“.
    let german = um || part_phrase(w, end, false).is_some() || super::days::is_day(w.raw(end + 1));
    let pm = match word {
        "pm" => Some(true),
        "am" if w.glued(end) || !german => Some(false),
        _ if word.starts_with("p.") => Some(true),
        _ if word.starts_with("a.") => Some(false),
        _ => None,
    };
    if pm.is_some() {
        time.pm = pm;
        time.marked = true;
        end += 1;
    }
    (time, end)
}

impl Part {
    fn covers(self, hour: u8) -> bool {
        match self {
            Part::Morning => hour < 12,
            Part::Forenoon => (6..=12).contains(&hour),
            Part::Noon => (11..=15).contains(&hour),
            Part::Afternoon => (12..=18).contains(&hour),
            Part::Evening => (16..=23).contains(&hour),
            Part::Night => hour <= 5 || (20..=23).contains(&hour),
        }
    }

    /// Vorschläge, wenn nur die Tageszeit dasteht.
    pub fn usual(self) -> Vec<Clock> {
        let hours: &[u8] = match self {
            Part::Morning => &[7, 8, 9],
            Part::Forenoon => &[9, 10, 11],
            Part::Noon => &[12, 13],
            Part::Afternoon => &[14, 15, 16],
            Part::Evening => &[18, 19, 20],
            Part::Night => &[22, 2, 4],
        };
        full(hours)
    }
}

pub(super) fn full(hours: &[u8]) -> Vec<Clock> {
    let clock = |hour: &u8| Clock {
        hour: *hour,
        minute: 0,
    };
    hours.iter().map(clock).collect()
}

impl Raw {
    fn at(self, hour: u8) -> Clock {
        Clock {
            hour,
            minute: self.minute,
        }
    }

    fn meaning(self, part: Option<Part>) -> Meaning {
        let Raw { hour, minute, .. } = self;
        if self.midnight || hour == 24 {
            return Meaning::Midnight;
        }
        let one = |hour: u8| Meaning::One(self.at(hour));
        let known = match self.pm {
            Some(_) if hour == 0 || hour > 12 => Some(hour),
            Some(false) if hour == 12 && minute == 0 => return Meaning::Midnight,
            Some(pm) => Some(hour % 12 + if pm { 12 } else { 0 }),
            None if self.exact || hour == 0 || hour > 12 => Some(hour),
            None => None,
        };
        if let Some(known) = known {
            // „Monday morning at 8 pm“ widerspricht sich.
            return if part.is_none_or(|p| p.covers(known)) {
                one(known)
            } else {
                Meaning::Vague(vec![self.at(known)])
            };
        }
        let mut both = vec![hour % 12, hour % 12 + 12];
        both.sort_unstable();
        let clocks = |hours: &[u8]| hours.iter().map(|h| self.at(*h)).collect::<Vec<_>>();
        match part {
            Some(part) => {
                let fits: Vec<u8> = both.iter().copied().filter(|h| part.covers(*h)).collect();
                match fits[..] {
                    [0] if minute == 0 && part == Part::Night => Meaning::Midnight,
                    [_] if hour == 12 && part == Part::Morning => Meaning::HalfDay(clocks(&both)),
                    [only] => one(only),
                    _ => Meaning::HalfDay(clocks(&both)),
                }
            }
            // Im Deutschen zählt die Uhr bis 24. Nur nachts um drei meint kaum jemand so.
            None if !self.english && hour >= 6 => one(hour),
            None => Meaning::HalfDay(clocks(&both)),
        }
    }
}

impl Mention {
    /// `day` ist die Tageszeit, die bei den Tagen steht („jeden Abend“).
    pub fn meaning(&self, day: Option<Part>) -> Meaning {
        let part = self.part.or(day);
        let all = |part| {
            let mut all: Vec<Clock> = Vec::new();
            for time in &self.times {
                all.extend(time.meaning(part).options());
                if time.regional {
                    all.push(time.at((time.hour % 24) + 1));
                }
            }
            all.sort_unstable();
            all.dedup();
            all
        };
        if let (Some(own), Some(day)) = (self.part, day)
            && own != day
        {
            // „jeden Abend um 8 Uhr morgens“
            let mut both = all(Some(own));
            both.extend(all(Some(day)));
            both.sort_unstable();
            both.dedup();
            if both.len() > 1 {
                return Meaning::Vague(both);
            }
        }
        match self.times[..] {
            [only] if !self.vague => only.meaning(part),
            _ => Meaning::Vague(all(part)),
        }
    }

    /// „um 8 und 20 Uhr“ sind zwei Zeiten, „8 bis 10 Uhr“ ist eine ungenaue.
    pub fn several(&self) -> bool {
        self.times.len() > 1 && !self.vague
    }
}
