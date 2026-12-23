//! Erkennt, dass ein Agent an einer Nutzungsgrenze seines Anbieters steht, und
//! ab wann er wieder arbeiten kann (ADR-0079).
//!
//! Claude Code nennt die Zeit in einem eigenen Ereignis. Alle anderen schreiben
//! sie nur in ihre Meldung, deshalb liest [`recognize`] die üblichen
//! Schreibweisen. Ist keine dabei, bleibt die Zeit offen: Raten hieße, einen
//! Lauf zur falschen Stunde zu starten.

use std::sync::LazyLock;

use chrono::{
    DateTime, Datelike, Days, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone,
};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};

/// Längere Texte handeln vom Projekt, nicht vom Konto.
const MAX_MESSAGE: usize = 600;
/// Weiter weg liegt keine echte Grenze, auch keine monatliche.
const MAX_AHEAD: i64 = 32 * 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Limit {
    /// Ab wann es weitergeht (Unix-Sekunden), falls der Agent es sagt.
    #[serde(default)]
    pub until: Option<i64>,
}

/// Ob eine Fehlermeldung von einer Nutzungsgrenze spricht.
pub fn is_limit(message: &str) -> bool {
    let text = message.to_lowercase();
    text.chars().count() <= MAX_MESSAGE
        && ([
            "usage limit",
            "session limit",
            "weekly limit",
            "rate limit",
            "rate_limit",
            "too many requests",
            "quota exceeded",
            "daily quota",
            "quota will reset",
            "exhausted your capacity",
            "hit your limit",
        ]
        .iter()
        .any(|w| text.contains(w))
            || (text.contains("reached your") && text.contains("limit")))
}

/// Die Nutzungsgrenze hinter der Meldung eines gescheiterten Laufs.
pub fn recognize(message: &str, now: i64) -> Option<Limit> {
    is_limit(message).then(|| Limit {
        until: Local
            .timestamp_opt(now, 0)
            .single()
            .and_then(|now| reset_time(message, now)),
    })
}

/// Eine Zeit aus einem Ereignis des Agenten, falls sie glaubhaft ist.
pub(super) fn plausible(until: i64, now: i64) -> Option<i64> {
    (until > now && until - now <= MAX_AHEAD).then_some(until)
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($text).expect("fester Ausdruck"));
    };
}

// „Claude AI usage limit reached|1798064955“
pattern!(STAMP, r"\|(\d{10})\b");
// „resets 11:29pm“, „resets Jan 3, 3pm“, „Try again at Feb 5th, 2026 3:05 PM“
pattern!(
    CLOCK,
    r"(?i)(?:resets?|try again)(?:\s+(?:at|on))?\s+(?:(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+(\d{1,2})(?:st|nd|rd|th)?(?:,?\s+(\d{4}))?,?\s+(?:at\s+)?)?(\d{1,2})(?::(\d{2}))?\s*(am|pm)\b"
);
// „try again in 2 days 3 hours“, „quota will reset after 3h12m5s“
pattern!(
    SPAN,
    r"(?i)(?:resets?|try again)\s+(?:in|after)\s+((?:\d+\s*(?:days?|hours?|minutes?|seconds?|mins?|secs?|[dhms])\b?[\s,]*(?:and\s+)?)+)"
);
pattern!(PART, r"(?i)(\d+)\s*([dhms])");

fn reset_time(message: &str, now: DateTime<Local>) -> Option<i64> {
    let until = if let Some(found) = STAMP.captures(message) {
        found[1].parse().ok()?
    } else if let Some(found) = SPAN.captures(message) {
        now.timestamp() + span(&found[1])?
    } else {
        clock(&CLOCK.captures(message)?, now)?.timestamp()
    };
    plausible(until, now.timestamp())
}

fn span(text: &str) -> Option<i64> {
    PART.captures_iter(text).try_fold(0i64, |sum, part| {
        let unit = match &part[2].to_ascii_lowercase()[..] {
            "d" => 24 * 60 * 60,
            "h" => 60 * 60,
            "m" => 60,
            _ => 1,
        };
        sum.checked_add(part[1].parse::<i64>().ok()?.checked_mul(unit)?)
    })
}

/// Die nächste Stelle, an der die Uhr diese Zeit zeigt. Die Agenten nennen sie
/// in der Zeitzone des Rechners.
fn clock(found: &Captures<'_>, now: DateTime<Local>) -> Option<DateTime<Local>> {
    let hour: u32 = found[4].parse().ok().filter(|h| (1..=12).contains(h))?;
    let minute = found.get(5).map_or(Some(0), |m| m.as_str().parse().ok())?;
    let evening = found[6].eq_ignore_ascii_case("pm");
    let time = NaiveTime::from_hms_opt(hour % 12 + if evening { 12 } else { 0 }, minute, 0)?;
    let today = now.date_naive();
    let later = |day: NaiveDate| local(day.and_time(time)).filter(|t| *t > now);
    let Some(month) = found.get(1) else {
        return later(today).or_else(|| later(today.checked_add_days(Days::new(1))?));
    };
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let month = MONTHS
        .iter()
        .position(|m| month.as_str().eq_ignore_ascii_case(m))? as u32
        + 1;
    let day = found[2].parse().ok()?;
    let on = |year| later(NaiveDate::from_ymd_opt(year, month, day)?);
    match found.get(3) {
        Some(year) => on(year.as_str().parse().ok()?),
        None => on(today.year()).or_else(|| on(today.year() + 1)),
    }
}

/// In der Stunde, die bei der Umstellung auf Sommerzeit fehlt, gilt die nächste.
fn local(time: NaiveDateTime) -> Option<DateTime<Local>> {
    Local.from_local_datetime(&time).latest().or_else(|| {
        Local
            .from_local_datetime(&(time + TimeDelta::hours(1)))
            .latest()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Local> {
        local(NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()).unwrap()
    }

    fn until(message: &str) -> Option<String> {
        let limit = recognize(message, at("2026-12-23 20:15").timestamp()).expect(message);
        limit.until.map(|t| {
            let time = Local.timestamp_opt(t, 0).unwrap();
            time.format("%Y-%m-%d %H:%M").to_string()
        })
    }

    #[test]
    fn liest_die_uhrzeit_aus_den_meldungen_der_agenten() {
        for (message, expected) in [
            // Claude Code 2.1.357
            (
                "You've hit your limit · resets 11:29pm (Europe/Berlin)",
                "2026-12-23 23:29",
            ),
            (
                "You've hit your session limit · resets 3am",
                "2026-12-24 03:00",
            ),
            (
                "You've hit your weekly limit · resets Dec 28, 12pm (Europe/Berlin)",
                "2026-12-28 12:00",
            ),
            (
                "You've hit your weekly limit · resets Jan 3 at 9am",
                "2027-01-03 09:00",
            ),
            // Codex
            (
                "You've hit your usage limit. Try again at 11:05 PM.",
                "2026-12-23 23:05",
            ),
            (
                "You've hit your usage limit. Try again at Dec 25th, 2026 12:05 AM.",
                "2026-12-25 00:05",
            ),
            (
                "You've hit your usage limit. Try again in 1 day 3 hours 5 minutes.",
                "2026-12-24 23:20",
            ),
            // Gemini CLI
            (
                "You have exhausted your capacity on this model. Your quota will reset after 3h10m0s.",
                "2026-12-23 23:25",
            ),
        ] {
            assert_eq!(until(message).as_deref(), Some(expected), "{message}");
        }
    }

    #[test]
    fn ohne_glaubhafte_zeit_bleibt_sie_offen() {
        for message in [
            "You've reached your 5-hour usage limit. Your quota will reset when the current 5-hour window ends.",
            "You've hit your usage limit. Try again later.",
            "API Error: Request rejected (429) · This request would exceed your account's rate limit. Please try again later.",
            "Usage limit reached. Try again in 400 days.",
            "Usage limit reached, resets 25pm",
            "Claude AI usage limit reached|1000000000",
        ] {
            assert_eq!(until(message), None, "{message}");
        }
        let now = at("2026-12-23 20:15").timestamp();
        let stamp = format!("Claude AI usage limit reached|{}", now + 60);
        assert_eq!(recognize(&stamp, now).unwrap().until, Some(now + 60));
    }

    #[test]
    fn andere_fehler_sind_keine_nutzungsgrenze() {
        for message in [
            "Tests scheitern: recursion limit reached",
            "Context limit reached · /compact to continue",
            "Invalid API key · Please run /login",
            "Der Agent wurde mit Code 1 beendet.",
            "",
        ] {
            assert_eq!(recognize(message, 0), None, "{message}");
        }
        let long = format!("rate limit für die Anmeldung gebaut {}", "x".repeat(700));
        assert_eq!(recognize(&long, 0), None);
    }
}
