//! Liest aus einem Satz, wann eine Automation laufen soll und was sie tun soll (ADR-0121).
//!
//! „Jeden Montag um 8 die offenen Fragen zusammenfassen“ versteht DEVwerft ohne Agenten. Was
//! zwei Lesarten hat, wird eine Frage mit Vorschlägen, nie eine geratene Uhrzeit. [`ask_agent`]
//! läuft nur auf Klick.

mod agent;
mod clock;
mod days;
mod events;
mod text;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use self::clock::{Meaning, Mention, full};
use self::days::{Found, Group, Part};
use self::events::Event;
use self::text::{Span, Words};
use super::{CiResult, Filter, MAX_TASK, Times, Trigger};
use crate::flow::FlowError;

pub use agent::ask_agent;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WordsError {
    #[error("Beschreibe, was die Automation tun soll.")]
    Empty,
    #[error("Der Auftrag ist zu lang (höchstens 8000 Zeichen).")]
    TooLong,
    #[error("Auch der Agent hat nicht erkannt, wann das laufen soll. Stelle es selbst ein.")]
    NotFound,
    /// Warum der Agent nicht antworten konnte.
    #[error("{0}")]
    Agent(String),
}

impl From<FlowError> for WordsError {
    fn from(err: FlowError) -> Self {
        Self::Agent(err.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Clock {
    pub hour: u8,
    pub minute: u8,
}

impl Clock {
    fn parse(text: &str) -> Option<Self> {
        let (hour, minute) = text.trim().split_once(':')?;
        let clock = Self {
            hour: hour.parse().ok()?,
            minute: minute.parse().ok()?,
        };
        (clock.hour < 24 && clock.minute < 60).then_some(clock)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Schedule,
    Issue,
    Comment,
    Ci,
}

/// Was der Mensch auf Rückfragen geantwortet hat, oder ein Agent herausfand. Es geht dem Satz vor.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Answers {
    pub kind: Option<Kind>,
    pub days: Option<Vec<u8>>,
    pub time: Option<Clock>,
    pub ci: Option<CiResult>,
    /// Uhrzeiten, die der Agent vorschlägt. Festgelegt ist damit nichts.
    pub likely: Vec<Clock>,
    pub task: Option<String>,
}

/// Was noch fehlt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ask {
    /// Zeitplan oder welches Ereignis?
    Trigger,
    Days,
    Time,
    Ci,
}

/// Warum DEVwerft fragt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// Es steht nicht da.
    Missing,
    /// Es steht nur ungefähr da oder widerspricht sich.
    Vague,
    /// Vor oder nach Mittag?
    HalfDay,
    /// Gehört Mitternacht noch zum Tag davor?
    Midnight,
    Several,
    /// Einmal oder jede Woche?
    Once,
    /// „alle zwei Wochen“ kennt der Zeitplan nicht.
    Rhythm,
    /// Eine Ausnahme, die sich nicht in Wochentagen sagen lässt.
    Except,
    /// „ab Januar“ kennt der Zeitplan nicht.
    Period,
    /// Auf dieses Ereignis kann keine Automation warten.
    Event,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum Reading {
    Understood { trigger: Trigger, task: String },
    Question(Question),
}

/// Eine Rückfrage mit Vorschlägen zum Anklicken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Question {
    pub ask: Ask,
    pub why: Why,
    pub times: Vec<Clock>,
    pub days: Vec<Vec<u8>>,
    pub kinds: Vec<Kind>,
    /// Tage, die schon feststehen.
    pub known: Option<Vec<u8>>,
}

impl Question {
    fn new(ask: Ask, why: Why) -> Self {
        Self {
            ask,
            why,
            times: Vec::new(),
            days: Vec::new(),
            kinds: Vec::new(),
            known: None,
        }
    }

    fn trigger(why: Why, kinds: &[Kind]) -> Self {
        Self {
            kinds: kinds.to_vec(),
            ..Self::new(Ask::Trigger, why)
        }
    }
}

/// Liest den Satz. Gleiche Eingabe, gleiches Ergebnis: Hier rät und lernt nichts.
pub fn understand(sentence: &str, answers: &Answers) -> Result<Reading, WordsError> {
    let sentence = sentence.trim();
    if sentence.is_empty() {
        return Err(WordsError::Empty);
    }
    if sentence.chars().count() > MAX_TASK {
        return Err(WordsError::TooLong);
    }
    let w = Words::new(sentence);
    let found = Found::scan(&w);
    let times = clock::scan(&w);
    let event = events::scan(&w);

    let planned = !(found.firm.is_empty()
        && found.daily.is_empty()
        && found.rhythm.is_empty()
        && times.is_empty());
    let kind = match (answers.kind, &event) {
        (Some(kind), _) => kind,
        (None, Some(Event::Unsupported)) if !planned => {
            let all = [Kind::Schedule, Kind::Issue, Kind::Comment, Kind::Ci];
            return Ok(Reading::Question(Question::trigger(Why::Event, &all)));
        }
        (None, Some(Event::Unsupported) | None) => Kind::Schedule,
        (None, Some(event)) => {
            let kind = match event {
                Event::Issue(_) => Kind::Issue,
                Event::Comment(_) => Kind::Comment,
                _ => Kind::Ci,
            };
            if planned {
                let both = Question::trigger(Why::Several, &[Kind::Schedule, kind]);
                return Ok(Reading::Question(both));
            }
            kind
        }
    };

    let trigger = match (kind, event) {
        (Kind::Schedule, _) => return Ok(schedule(&w, &found, &times, answers)),
        (Kind::Issue, Some(Event::Issue(filter))) => Trigger::Issue(filter),
        (Kind::Issue, _) => Trigger::Issue(Filter::default()),
        (Kind::Comment, Some(Event::Comment(filter))) => Trigger::Comment(filter),
        (Kind::Comment, _) => Trigger::Comment(Filter::default()),
        (Kind::Ci, event) => {
            let said = match event {
                Some(Event::Ci(on)) => on,
                _ => None,
            };
            match answers.ci.or(said) {
                Some(on) => Trigger::Ci { on },
                None => return Ok(Reading::Question(Question::new(Ask::Ci, Why::Missing))),
            }
        }
    };
    // Bei Ereignissen bleibt der Satz ganz: „mit Fehlermeldung“ ist eine Bedingung, die nur der
    // Agent prüfen kann.
    Ok(Reading::Understood {
        trigger,
        task: sentence.to_string(),
    })
}

/// Die Tage und welche Stellen im Satz sie nennen.
struct Chosen {
    days: Vec<u8>,
    part: Option<Part>,
    spans: Vec<Span>,
}

fn schedule(w: &Words, found: &Found, times: &[Mention], answers: &Answers) -> Reading {
    let chosen = match which_days(found, times, answers) {
        Ok(chosen) => chosen,
        Err((why, options)) => {
            return Reading::Question(Question {
                days: options,
                ..Question::new(Ask::Days, why)
            });
        }
    };
    let time = match which_time(times, &chosen, answers) {
        Ok(time) => time,
        Err((why, options)) => {
            return Reading::Question(Question {
                times: options,
                known: Some(chosen.days),
                ..Question::new(Ask::Time, why)
            });
        }
    };
    let mut spans = chosen.spans;
    let fits = |m: &&Mention| m.meaning(chosen.part).options().contains(&time) || times.len() == 1;
    spans.extend(times.iter().filter(fits).map(|m| m.span.clone()));
    let task = answers.task.clone().unwrap_or_else(|| w.without(&spans));
    Reading::Understood {
        trigger: Trigger::Schedule(Times {
            days: chosen.days,
            hour: time.hour,
            minute: time.minute,
        }),
        task,
    }
}

type Doubt<T> = (Why, Vec<T>);

fn which_days(
    found: &Found,
    times: &[Mention],
    answers: &Answers,
) -> Result<Chosen, Doubt<Vec<u8>>> {
    let near: Vec<Span> = times.iter().map(|m| m.span.clone()).collect();
    let beside = found.beside(&near);
    let groups: &[Group] = if !found.firm.is_empty() {
        &found.firm
    } else if !found.daily.is_empty() {
        &found.daily
    } else if !found.weekend.is_empty() {
        &found.weekend
    } else if let Some(group) = &beside {
        std::slice::from_ref(group)
    } else if found.casual.is_empty() && found.loose_rhythm.is_empty() {
        &found.parts
    } else {
        &[]
    };
    let mut rhythms = found.rhythm.iter().collect::<Vec<_>>();
    if groups.is_empty() {
        rhythms.extend(&found.loose_rhythm);
    }
    // Was die Tage nennt, gehört nicht in den Auftrag.
    let mut spans: Vec<Span> = found.weekly.clone();
    spans.extend(rhythms.iter().map(|r| r.span.clone()));
    spans.extend(found.except.iter().map(|g| g.span.clone()));

    if let Some(days) = &answers.days {
        let said = if groups.is_empty() {
            &found.casual[..]
        } else {
            groups
        };
        let fits = |g: &&Group| said.len() == 1 || g.days.iter().all(|d| days.contains(d));
        spans.extend(said.iter().filter(fits).map(|g| g.span.clone()));
        if said.is_empty() {
            spans.extend(found.once.iter().take(1).cloned());
        }
        return Ok(Chosen {
            days: days.clone(),
            part: said.iter().find_map(|g| g.part),
            spans,
        });
    }

    let own: Vec<Vec<u8>> = groups.iter().map(|g| g.days.clone()).collect();
    if let Some(rhythm) = rhythms.first() {
        let options = if rhythm.days.is_empty() {
            own
        } else {
            vec![rhythm.days.clone()]
        };
        return Err((Why::Rhythm, options));
    }
    let Some(first) = groups.first() else {
        if !found.casual.is_empty() {
            let days = found.casual.iter().map(|g| g.days.clone()).collect();
            return Err((Why::Once, days));
        }
        let soon =
            |s: &Span| s.start == 0 || near.iter().any(|t| t.start == s.end || t.end == s.start);
        let why = if found.weekly.is_empty() && found.once.iter().any(soon) {
            Why::Once
        } else {
            Why::Missing
        };
        return Err((why, Vec::new()));
    };
    if found.odd_except {
        return Err((Why::Except, own));
    }
    if found.period {
        return Err((Why::Period, own));
    }
    let same = groups.iter().all(|g| g.days == first.days);
    if first.either || !same {
        let mut options = own;
        if let [only] = &options[..] {
            options = only.iter().map(|day| vec![*day]).collect();
        }
        let mut all: Vec<u8> = options.concat();
        all.sort_unstable();
        all.dedup();
        options.push(all);
        options.dedup();
        return Err((Why::Several, options));
    }
    let without: Vec<u8> = found.except.iter().flat_map(|g| g.days.clone()).collect();
    let days: Vec<u8> = first
        .days
        .iter()
        .copied()
        .filter(|d| !without.contains(d))
        .collect();
    if days.is_empty() {
        return Err((Why::Except, Vec::new()));
    }
    spans.extend(groups.iter().map(|g| g.span.clone()));
    Ok(Chosen {
        days,
        part: first.part,
        spans,
    })
}

fn which_time(
    times: &[Mention],
    chosen: &Chosen,
    answers: &Answers,
) -> Result<Clock, Doubt<Clock>> {
    if let Some(time) = answers.time {
        return Ok(time);
    }
    let meanings: Vec<Meaning> = times.iter().map(|m| m.meaning(chosen.part)).collect();
    let Some(first) = meanings.first() else {
        return Err(if !answers.likely.is_empty() {
            (Why::Vague, answers.likely.clone())
        } else if let Some(part) = chosen.part {
            (Why::Vague, part.usual())
        } else {
            (Why::Missing, full(&[8, 12, 18]))
        });
    };
    if times.iter().any(Mention::several) || meanings.iter().any(|m| m != first) {
        let mut all: Vec<Clock> = meanings.iter().flat_map(Meaning::options).collect();
        all.sort_unstable();
        all.dedup();
        return Err((Why::Several, all));
    }
    match first {
        Meaning::One(clock) => Ok(*clock),
        Meaning::Midnight if chosen.days == days::ALL => Ok(Clock { hour: 0, minute: 0 }),
        // Um 0 Uhr beginnt der Tag, kurz davor endet er.
        Meaning::Midnight => {
            let ends = [
                Clock { hour: 0, minute: 0 },
                Clock {
                    hour: 23,
                    minute: 59,
                },
            ];
            Err((Why::Midnight, ends.to_vec()))
        }
        Meaning::HalfDay(options) => Err((Why::HalfDay, options.clone())),
        Meaning::Vague(options) => Err((Why::Vague, options.clone())),
    }
}
