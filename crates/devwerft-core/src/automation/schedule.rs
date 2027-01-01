//! Termine nach Wochentag oder Tag im Monat und Uhrzeit. Gerechnet wird mit der Uhr an der Wand:
//! „täglich um neun“ bleibt neun Uhr, auch nach der Zeitumstellung oder auf
//! Reisen.

use chrono::{Datelike, Duration, Months, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Times {
    /// Wochentage, 0 = Montag … 6 = Sonntag.
    pub days: Vec<u8>,
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
}

impl Times {
    fn on(&self, day: NaiveDate) -> Option<NaiveDateTime> {
        let weekday = day.weekday().num_days_from_monday() as u8;
        self.days
            .contains(&weekday)
            .then(|| day.and_hms_opt(self.hour.into(), self.minute.into(), 0))
            .flatten()
    }

    /// Letzter Termin bis einschließlich `now`.
    fn latest(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        (0..8)
            .filter_map(|back| self.on(now.date() - Duration::days(back)))
            .find(|slot| *slot <= now)
    }

    /// Nächster Termin nach `now`.
    pub fn next(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        (0..8)
            .filter_map(|ahead| self.on(now.date() + Duration::days(ahead)))
            .find(|slot| *slot > now)
    }

    /// Der fällige Termin. `last` ist der letzte vergebene oder der Zeitpunkt
    /// des Einschaltens. Es ist immer nur der jüngste: Wer zwei Wochen aus war,
    /// holt einen Lauf nach, nicht vierzehn.
    pub fn due(&self, last: NaiveDateTime, now: NaiveDateTime) -> Option<NaiveDateTime> {
        self.latest(now).filter(|slot| *slot > last)
    }
}

/// Einmal im Monat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monthly {
    /// Tag im Monat, 1 bis 31. Kürzere Monate nehmen ihren letzten Tag, 31 heißt
    /// deshalb immer „am letzten“.
    pub day: u8,
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
}

impl Monthly {
    /// Der Termin in dem Monat, der `first` als Ersten hat.
    fn within(&self, first: NaiveDate) -> Option<NaiveDateTime> {
        let last = u32::from(first.num_days_in_month());
        first.with_day(u32::from(self.day).min(last))?.and_hms_opt(
            self.hour.into(),
            self.minute.into(),
            0,
        )
    }

    /// Letzter Termin bis einschließlich `now`.
    fn latest(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let first = now.date().with_day(1)?;
        [Some(first), first.checked_sub_months(Months::new(1))]
            .into_iter()
            .filter_map(|month| self.within(month?))
            .find(|slot| *slot <= now)
    }

    /// Nächster Termin nach `now`.
    pub fn next(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        let first = now.date().with_day(1)?;
        [Some(first), first.checked_add_months(Months::new(1))]
            .into_iter()
            .filter_map(|month| self.within(month?))
            .find(|slot| *slot > now)
    }

    /// Der fällige Termin, siehe [`Times::due`].
    pub fn due(&self, last: NaiveDateTime, now: NaiveDateTime) -> Option<NaiveDateTime> {
        self.latest(now).filter(|slot| *slot > last)
    }
}

/// Stand die Uhr einmal weit in der Zukunft, würde sonst lange nichts laufen.
/// Eine Reise über die Datumsgrenze verschiebt sie höchstens um gut einen Tag.
pub(super) fn plausible(last: NaiveDateTime, now: NaiveDateTime) -> bool {
    last - now <= Duration::hours(27)
}
