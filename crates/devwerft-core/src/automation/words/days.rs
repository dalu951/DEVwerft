//! Welche Wochentage ein Satz nennt, und wie: als Gewohnheit („jeden Montag“), beiläufig („am
//! Montag“) oder in einem Rhythmus, den der Zeitplan nicht kennt („alle zwei Wochen“).

use super::clock::number;
use super::text::{Span, Words};

/// Tageszeit, wie sie jemand nennt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Morning,
    Forenoon,
    Noon,
    Afternoon,
    Evening,
    Night,
}

pub(super) const ALL: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
const WORK: [u8; 5] = [0, 1, 2, 3, 4];

const NAMES: [(&str, u8); 15] = [
    ("montag", 0),
    ("dienstag", 1),
    ("mittwoch", 2),
    ("donnerstag", 3),
    ("freitag", 4),
    ("samstag", 5),
    ("sonnabend", 5),
    ("sonntag", 6),
    ("monday", 0),
    ("tuesday", 1),
    ("wednesday", 2),
    ("thursday", 3),
    ("friday", 4),
    ("saturday", 5),
    ("sunday", 6),
];
/// Nur mit großem Anfang: „so“ und „do“ sind meistens keine Tage.
const SHORT: [(&str, u8); 16] = [
    ("Mo", 0),
    ("Di", 1),
    ("Mi", 2),
    ("Do", 3),
    ("Fr", 4),
    ("Sa", 5),
    ("So", 6),
    ("Mon", 0),
    ("Tue", 1),
    ("Tues", 1),
    ("Wed", 2),
    ("Thu", 3),
    ("Thurs", 3),
    ("Fri", 4),
    ("Sat", 5),
    ("Sun", 6),
];

const EVERY: &[&str] = &["jeden", "jede", "jedes", "jedem", "jeder", "every", "each"];
const EXCEPT: &[&str] = &["außer", "ausser", "except", "ausgenommen", "excluding"];
const NOT: &[&str] = &["nicht", "not", "nie", "never"];
const ARTICLES: &[&str] = &["am", "an", "on", "at", "the", "den", "dem", "für", "for"];
const RANGE: &[&str] = &["bis", "to", "through", "until", "till", "-", "–"];
const WEEKEND: &[&str] = &[
    "wochenende",
    "wochenenden",
    "wochenends",
    "weekend",
    "weekends",
];
const MONTHS: &[&str] = &[
    "januar",
    "februar",
    "märz",
    "april",
    "mai",
    "juni",
    "juli",
    "august",
    "september",
    "oktober",
    "november",
    "dezember",
    "january",
    "february",
    "march",
    "may",
    "june",
    "july",
    "october",
    "december",
];

struct Day {
    day: u8,
    part: Option<Part>,
    /// „montags“, „Mondays“
    habit: bool,
    short: bool,
}

pub(super) fn part(word: &str) -> Option<Part> {
    Some(match word {
        "morgen" | "morgens" | "früh" | "frühmorgens" | "morning" | "mornings" => Part::Morning,
        "vormittag" | "vormittags" => Part::Forenoon,
        "mittag" | "mittags" => Part::Noon,
        "nachmittag" | "nachmittags" | "afternoon" | "afternoons" => Part::Afternoon,
        "abend" | "abends" | "evening" | "evenings" => Part::Evening,
        "nacht" | "nachts" | "night" | "nights" => Part::Night,
        _ => return None,
    })
}

/// „am Abend“, „in der Früh“, „in the morning“, „abends“. `bare` nimmt auch „Abend“ allein, etwa
/// hinter „jeden Montag“. Sonst hieße „morgen“ hier morgens.
pub(super) fn part_phrase(w: &Words, i: usize, bare: bool) -> Option<(Part, usize)> {
    let lead = match (w.word(i), w.word(i + 1)) {
        ("in", "der" | "the") => 2,
        ("am" | "at" | "in", _) => 1,
        _ => 0,
    };
    let word = w.word(i + lead).trim_end_matches('e');
    let adverb = word.ends_with('s') || word == "früh";
    (lead > 0 || bare || adverb)
        .then(|| part(word))
        .flatten()
        .map(|part| (part, i + lead + 1))
}

fn day(raw: &str) -> Option<Day> {
    if let Some((_, day)) = SHORT.iter().find(|(name, _)| *name == raw) {
        return Some(Day {
            day: *day,
            part: None,
            habit: false,
            short: true,
        });
    }
    let word = raw.to_lowercase();
    NAMES.iter().find_map(|(name, day)| {
        let rest = word.strip_prefix(name)?;
        let part = part(rest);
        (rest.is_empty() || rest == "s" || part.is_some()).then_some(Day {
            day: *day,
            part,
            habit: rest.ends_with('s'),
            short: false,
        })
    })
}

pub(super) fn is_day(raw: &str) -> bool {
    day(raw).is_some()
}

/// Mehrere Tage am Stück: „Montag, Mittwoch und Freitag“, „Mo-Fr“.
#[derive(Debug, Clone, Default)]
pub(super) struct Group {
    pub days: Vec<u8>,
    pub part: Option<Part>,
    pub span: Span,
    /// „Montag oder Dienstag“, „am Wochenende“: Einer davon oder alle?
    pub either: bool,
    habit: bool,
    single: bool,
}

impl Group {
    fn of(days: &[u8], span: Span) -> Self {
        Self {
            days: days.to_vec(),
            span,
            ..Self::default()
        }
    }
}

fn list(w: &Words, start: usize) -> Option<Group> {
    let first = day(w.raw(start))?;
    let mut group = Group {
        part: first.part,
        habit: first.habit,
        single: true,
        ..Group::of(&[first.day], start..start + 1)
    };
    let (mut last, mut i) = (first.day, start + 1);
    loop {
        if first.short && w.word(i) == "." && w.glued(i) {
            i += 1;
        }
        group.span.end = i;
        let range = w.is(i, RANGE);
        let mut next = i;
        while w.is(
            next,
            &[",", "und", "and", "&", "/", "+", "sowie", "oder", "or"],
        ) || (range && next == i)
        {
            next += 1;
        }
        if next == i {
            break;
        }
        let either = (i..next).any(|at| w.is(at, &["oder", "or"]));
        if w.is(next, &["am", "on"]) || (!range && w.is(next, EVERY)) {
            next += 1;
        }
        let Some(found) = day(w.raw(next)) else { break };
        if range {
            let mut at = last;
            while at != found.day {
                at = (at + 1) % 7;
                group.days.push(at);
            }
        } else {
            group.days.push(found.day);
        }
        group.either |= either;
        group.habit |= found.habit;
        group.single = false;
        group.part = group.part.or(found.part);
        last = found.day;
        i = next + 1;
    }
    group.days.sort_unstable();
    group.days.dedup();
    // Ein einzelnes „So“ ist kein Tag.
    if first.short && group.single && !w.is(start.wrapping_sub(1), EVERY) {
        return None;
    }
    if let Some((part, end)) = part_phrase(w, group.span.end, true) {
        // „on Friday afternoons“
        group.habit |= w.word(group.span.end).ends_with("ings")
            || w.is(group.span.end, &["afternoons", "nights"]);
        group.part = Some(part);
        group.span.end = end;
    }
    Some(group)
}

/// Ein Rhythmus, den der Zeitplan nicht kennt.
#[derive(Debug, Clone)]
pub(super) struct Rhythm {
    /// Was dem am nächsten kommt.
    pub days: Vec<u8>,
    pub span: Span,
}

/// Alles, was im Satz nach Tagen aussieht.
#[derive(Debug, Default)]
pub(super) struct Found {
    /// „jeden Montag“, „montags“, „an Werktagen“
    pub firm: Vec<Group>,
    /// „täglich“: gilt nur, wenn sonst nichts dasteht.
    pub daily: Vec<Group>,
    /// „am Montag“, „Montag bis Freitag“
    pub casual: Vec<Group>,
    /// „nachts“ allein
    pub parts: Vec<Group>,
    pub weekend: Vec<Group>,
    pub weekly: Vec<Span>,
    pub rhythm: Vec<Rhythm>,
    /// „monatlich“: gilt nur, wenn sonst nichts dasteht.
    pub loose_rhythm: Vec<Rhythm>,
    pub except: Vec<Group>,
    /// Eine Ausnahme, die sich nicht in Wochentagen sagen lässt.
    pub odd_except: bool,
    /// „ab Januar“, „bis März“
    pub period: bool,
    /// „morgen“, „am 24.12.“
    pub once: Vec<Span>,
}

impl Found {
    pub fn scan(w: &Words) -> Self {
        let mut found = Self::default();
        let mut i = 0;
        while i < w.len() {
            i = found.step(w, i).max(i + 1);
        }
        // „Jede Woche am Mittwoch“ ist jeden Mittwoch.
        if !found.weekly.is_empty() && found.firm.is_empty() {
            found.firm = std::mem::take(&mut found.casual);
        }
        found
    }

    /// Schaut an einer Stelle nach und sagt, wo es weitergeht.
    fn step(&mut self, w: &Words, i: usize) -> usize {
        if w.is(i, EXCEPT) || w.is(i, NOT) {
            return self.exception(w, i);
        }
        if w.is(i, EVERY) || w.is(i, &["alle", "all"]) {
            return self.every(w, i);
        }
        if let Some(end) = self.counted(w, i) {
            return end;
        }
        // „am ersten Montag im Monat“. Ohne Monat ist „am letzten Freitag“ nur ein Tag.
        if w.is(i, &["am", "the"])
            && let Some((rhythm, true)) = nth(w, i, i + 1)
        {
            let end = rhythm.span.end;
            self.rhythm.push(rhythm);
            return end;
        }
        // „the daily report“ und „der tägliche Bericht“ sind keine Termine.
        let adjective = w.before(i).parse::<u8>().is_ok()
            || ["the", "a", "our", "my", "this", "your"].contains(&w.before(i));
        let one = i..i + 1;
        match w.word(i) {
            "täglich" | "tagtäglich" | "daily" if !adjective => {
                let mut group = Group::of(&ALL, one);
                if let Some((part, end)) = part_phrase(w, i + 1, false) {
                    group.part = Some(part);
                    group.span.end = end;
                }
                let end = group.span.end;
                self.daily.push(group);
                return end;
            }
            "wöchentlich" | "weekly" if !adjective => self.weekly.push(one),
            "stündlich" | "halbstündlich" | "hourly" if !adjective => {
                self.loose_rhythm.push(Rhythm {
                    days: ALL.to_vec(),
                    span: one,
                });
            }
            "monatsende" | "monatsanfang" | "quartalsende" | "jahresende" | "monatlich"
            | "jährlich" | "quartalsweise" | "vierteljährlich" | "monthly" | "yearly"
            | "annually" | "quarterly"
                if !adjective =>
            {
                self.loose_rhythm.push(Rhythm {
                    days: Vec::new(),
                    span: one,
                });
            }
            "zweiwöchentlich" | "vierzehntägig" | "biweekly" | "fortnightly" => {
                self.rhythm.push(Rhythm {
                    days: Vec::new(),
                    span: one,
                });
            }
            "werktags" | "wochentags" | "werktagen" | "arbeitstagen" | "wochentagen"
            | "weekdays" | "workdays" => {
                let mut group = Group::of(&WORK, led(w, i)..i + 1);
                if let Some((part, end)) = part_phrase(w, i + 1, false) {
                    group.part = Some(part);
                    group.span.end = end;
                }
                let end = group.span.end;
                self.firm.push(group);
                return end;
            }
            "nightly" if !adjective => self.parts.push(Group {
                part: Some(Part::Night),
                ..Group::of(&ALL, one)
            }),
            "ab" | "bis" | "from" | "until" | "till" | "starting" | "beginning" => {
                let skip = usize::from(w.is(i + 1, &["zum", "in", "from", "on"]));
                let next = w.word(i + 1 + skip);
                self.period |= MONTHS.contains(&next)
                    || [
                        "ende",
                        "anfang",
                        "mitte",
                        "end",
                        "nächster",
                        "nächste",
                        "nächsten",
                        "next",
                    ]
                    .contains(&next)
                    || (next.len() == 4 && next.starts_with("20") && number(next).is_none());
            }
            "am" | "den" if number(w.word(i + 1)).is_some() && w.word(i + 2) == "." => {
                self.once.push(i..i + 3);
                return i + 3;
            }
            "morgen" | "übermorgen" | "heute" | "tomorrow" | "today" | "tonight" => {
                self.once.push(one);
            }
            _ if w.is(i, WEEKEND) => {
                if w.is(i + 1, NOT) {
                    self.odd_except = true;
                    return i + 2;
                }
                self.weekend.push(Group {
                    either: true,
                    ..Group::of(&[5, 6], led(w, i)..i + 1)
                });
            }
            word => {
                if let Some(end) = self.days(w, i) {
                    return end;
                }
                if (word.ends_with('s') || word == "früh")
                    && let Some(part) = part(word)
                {
                    self.parts.push(Group {
                        part: Some(part),
                        ..Group::of(&ALL, one)
                    });
                }
            }
        }
        i + 1
    }

    fn days(&mut self, w: &Words, i: usize) -> Option<usize> {
        let mut group = list(w, i)?;
        let end = group.span.end;
        if w.is(end, NOT) {
            self.odd_except = true;
            return Some(end + 1);
        }
        group.span.start = led(w, i);
        let ago = [
            "seit", "since", "bis", "until", "by", "letzten", "letztem", "last", "vom", "vor",
            "before", "ab",
        ];
        if group.habit {
            self.firm.push(group);
        } else if !ago.contains(&w.before(i)) {
            self.casual.push(group);
        }
        Some(end)
    }

    /// „außer sonntags“, „aber nicht montags“
    fn exception(&mut self, w: &Words, i: usize) -> usize {
        let mut at = i + 1;
        while w.is(at, ARTICLES) || w.is(at, EVERY) || w.is(at, &["in", "im", "during"]) {
            at += 1;
        }
        let firm = w.is(i, EXCEPT);
        let start = if w.is(i.wrapping_sub(1), &["aber", "nur", "but"]) {
            i - 1
        } else {
            i
        };
        let group = if w.is(at, WEEKEND) {
            Some(Group::of(&[5, 6], start..at + 1))
        } else {
            list(w, at).map(|g| Group {
                span: start..g.span.end,
                ..g
            })
        };
        match group {
            Some(group) if firm => {
                let end = group.span.end;
                self.except.push(group);
                end
            }
            Some(group) => {
                self.odd_except = true;
                group.span.end
            }
            None => {
                let holidays = MONTHS.contains(&w.word(at))
                    || w.word(at).starts_with("feiertag")
                    || w.word(at).starts_with("ferien")
                    || w.word(at).contains("holiday");
                self.odd_except |= holidays;
                if holidays { at + 1 } else { i + 1 }
            }
        }
    }

    /// Hinter „jeden“, „alle“, „every“.
    fn every(&mut self, w: &Words, i: usize) -> usize {
        let many = w.is(i, &["alle", "all"]);
        let mut at = i + 1;
        if w.is(at, &["single", "einzelnen"]) {
            at += 1;
        }
        // „alle 2 Stunden“, „every 15 minutes“
        if !w.is(i, &["all"])
            && (number(w.word(at)).is_some()
                || w.word(at).parse::<u64>().is_ok()
                || w.is(at, &["paar", "few", "halbe"]))
            && let Some(often) = unit(w.word(at + 1))
        {
            let days = if often { ALL.to_vec() } else { Vec::new() };
            self.rhythm.push(Rhythm {
                days,
                span: i..at + 2,
            });
            return at + 2;
        }
        if many {
            return i + 1;
        }
        if let Some((rhythm, _)) = nth(w, i, at) {
            let end = rhythm.span.end;
            self.rhythm.push(rhythm);
            return end;
        }
        let firm = |days: &[u8], end: usize| Group::of(days, led(w, i)..end);
        let mut group = match w.word(at) {
            "tag" | "tags" | "day" => firm(&ALL, at + 1),
            "werktag" | "arbeitstag" | "wochentag" | "weekday" | "workday" => firm(&WORK, at + 1),
            "working" | "business" if w.word(at + 1) == "day" => firm(&WORK, at + 2),
            "wochenende" | "weekend" => Group {
                either: true,
                ..firm(&[5, 6], at + 1)
            },
            "woche" | "week" => {
                self.weekly.push(i..at + 1);
                return at + 1;
            }
            word if part(word).is_some() => Group {
                part: part(word),
                ..firm(&ALL, at + 1)
            },
            word => {
                if let Some(group) = list(w, at) {
                    group_from(group, led(w, i))
                } else if let Some(often) = unit(word) {
                    let days = if often { ALL.to_vec() } else { Vec::new() };
                    self.rhythm.push(Rhythm {
                        days,
                        span: i..at + 1,
                    });
                    return at + 1;
                } else {
                    return i + 1;
                }
            }
        };
        if group.part.is_none()
            && let Some((part, end)) = part_phrase(w, group.span.end, false)
        {
            group.part = Some(part);
            group.span.end = end;
        }
        let end = group.span.end;
        if w.is(end, NOT) {
            self.odd_except = true;
            return end + 1;
        }
        self.firm.push(group);
        end
    }

    /// „einmal täglich“, „zweimal am Tag“, „once a week“, „3 times a day“
    fn counted(&mut self, w: &Words, i: usize) -> Option<usize> {
        let (once, at) = match w.word(i) {
            "einmal" | "once" => (true, i + 1),
            "zweimal" | "dreimal" | "viermal" | "mehrmals" | "twice" => (false, i + 1),
            word if number(word).is_some() && w.is(i + 1, &["mal", "times", "x"]) => {
                (number(word) == Some(1), i + 2)
            }
            _ => return None,
        };
        let lead = match (w.word(at), w.word(at + 1)) {
            ("in", "der") => 2,
            (
                "am" | "pro" | "je" | "die" | "im" | "a" | "per" | "every" | "each" | "jeden"
                | "jede",
                _,
            ) => 1,
            _ => 0,
        };
        let end = at + lead + 1;
        match w.word(at + lead) {
            "täglich" | "tag" | "daily" | "day" if once => {
                self.daily.push(Group::of(&ALL, i..end));
            }
            "täglich" | "tag" | "daily" | "day" => {
                self.rhythm.push(Rhythm {
                    days: ALL.to_vec(),
                    span: i..end,
                });
            }
            "woche" | "wöchentlich" | "week" | "weekly" => self.weekly.push(i..end),
            word => {
                let often = unit(word).or(word.ends_with("lich").then_some(false))?;
                let days = if often { ALL.to_vec() } else { Vec::new() };
                self.rhythm.push(Rhythm { days, span: i..end });
            }
        }
        Some(end)
    }

    /// Beiläufig genannte Tage gleich neben der Uhrzeit: „Montag bis Freitag um 8“.
    pub fn beside(&self, times: &[Span]) -> Option<Group> {
        let mut near = self.casual.iter().filter(|g| {
            !g.single
                && times
                    .iter()
                    .any(|t| t.start == g.span.end || t.end == g.span.start)
        });
        near.next()
            .filter(|_| self.casual.len() == 1)
            .cloned()
            .map(|g| Group { habit: true, ..g })
    }
}

fn group_from(group: Group, start: usize) -> Group {
    Group {
        span: start..group.span.end,
        ..group
    }
}

/// Nimmt „an“, „von“ und Ähnliches davor mit.
fn led(w: &Words, i: usize) -> usize {
    let mut start = i;
    while start > 0
        && w.is(
            start - 1,
            &["am", "an", "on", "at", "the", "von", "from", "den"],
        )
    {
        start -= 1;
    }
    start
}

/// Eine Zeiteinheit: `true`, wenn sie kürzer ist als ein Tag.
fn unit(word: &str) -> Option<bool> {
    let often = [
        "stunde", "stunden", "minute", "minuten", "hour", "hours", "minutes", "h", "min",
        "sekunden", "seconds",
    ];
    let seldom = [
        "tage", "days", "woche", "wochen", "weeks", "monat", "monate", "monats", "month", "months",
        "quartal", "quartals", "quarter", "jahr", "jahre", "jahres", "year", "years",
    ];
    if often.contains(&word) {
        Some(true)
    } else {
        seldom.contains(&word).then_some(false)
    }
}

/// „jeden zweiten Montag“, „every other Friday“, „jeden ersten Montag im Monat“.
/// Dazu, ob der Monat dabeisteht.
fn nth(w: &Words, i: usize, at: usize) -> Option<(Rhythm, bool)> {
    let ordinal = [
        "ersten", "erste", "zweiten", "zweite", "zweites", "dritten", "dritte", "vierten",
        "vierte", "letzten", "letzte", "other", "first", "second", "third", "fourth", "last",
    ];
    let next = if w.is(at, &ordinal) {
        at + 1
    } else if number(w.word(at)).is_some() && w.word(at + 1) == "." {
        at + 2
    } else {
        return None;
    };
    let (days, mut end) = if let Some(group) = list(w, next) {
        (group.days, group.span.end)
    } else if w.is(next, &["tag", "day"]) || unit(w.word(next)).is_some() {
        (Vec::new(), next + 1)
    } else {
        return None;
    };
    let month = |at: usize| w.is(at, &["monat", "monats", "month"]);
    let mut monthly = false;
    if w.is(end, &["im", "des", "of", "in"]) {
        let to = if month(end + 1) { end + 1 } else { end + 2 };
        if month(to) {
            end = to + 1;
            monthly = true;
        }
    }
    Some((Rhythm { days, span: i..end }, monthly))
}
