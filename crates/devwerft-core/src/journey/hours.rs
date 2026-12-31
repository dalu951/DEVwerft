//! Wann von selbst gebaut wird (ADR-0149): einmal zu einer gewählten Zeit
//! („Heute Nacht“) oder nur innerhalb fester Arbeitszeiten. Uhrzeiten meinen
//! immer die Uhr an der Wand, auch in der Nacht der Zeitumstellung.

use chrono::{Days, Duration, NaiveDate, NaiveTime, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

use super::model::{Journey, LogKind, Need, Stage, Status, WaitReason};
use super::picture::ProductPicture;

/// So viel später beginnt ein vorgemerkter Bau noch von selbst. Danach könnte
/// der Mensch schon wieder am Rechner sitzen und wird gefragt.
pub const LATE: i64 = 2 * 60 * 60;

/// Eine Uhrzeit ohne Tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
}

impl TimeOfDay {
    pub fn new(hour: u8, minute: u8) -> Self {
        Self { hour, minute }
    }

    fn wall(self) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(self.hour.into(), self.minute.into(), 0)
    }

    pub fn check(self) -> Result<Self, String> {
        self.wall()
            .map(|_| self)
            .ok_or_else(|| "Das ist keine Uhrzeit.".into())
    }

    /// Das nächste Mal nach `now`, dass die Uhr diese Zeit zeigt.
    pub fn next<Tz: TimeZone>(self, now: i64, zone: &Tz) -> Option<i64> {
        let today = zone.timestamp_opt(now, 0).single()?.date_naive();
        (0..3)
            .filter_map(|ahead| self.on(today + Days::new(ahead), zone))
            .find(|at| *at > now)
    }

    /// Zeigt die Uhr die Zeit im Herbst zweimal, gilt das erste Mal. Überspringt
    /// sie die Zeit im Frühjahr, geht es kurz danach los.
    fn on<Tz: TimeZone>(self, day: NaiveDate, zone: &Tz) -> Option<i64> {
        let wall = day.and_time(self.wall()?);
        (0..5)
            .filter_map(|halves| {
                let shown = wall + Duration::minutes(30 * halves);
                zone.from_local_datetime(&shown).earliest()
            })
            .map(|at| at.timestamp())
            .next()
    }
}

/// Feste Arbeitszeiten, auch über Mitternacht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hours {
    pub from: TimeOfDay,
    pub to: TimeOfDay,
}

impl Hours {
    pub fn check(self) -> Result<Self, String> {
        self.from.check()?;
        self.to.check()?;
        if self.from == self.to {
            return Err("Anfang und Ende der Arbeitszeit müssen verschieden sein.".into());
        }
        Ok(self)
    }

    /// Außerhalb der Arbeitszeit: wann sie wieder beginnt.
    pub fn closed_until<Tz: TimeZone>(self, now: i64, zone: &Tz) -> Option<i64> {
        let shown = zone.timestamp_opt(now, 0).single()?.time();
        let minutes = |time: NaiveTime| time.hour() * 60 + time.minute();
        let (from, to) = (minutes(self.from.wall()?), minutes(self.to.wall()?));
        let time = minutes(shown);
        let open = if from < to {
            (from..to).contains(&time)
        } else {
            time >= from || time < to
        };
        if open {
            return None;
        }
        self.from.next(now, zone)
    }
}

impl Journey {
    /// Das Bild ist bestätigt, gebaut wird aber erst zur Uhrzeit `at`.
    pub fn confirm_for<Tz: TimeZone>(
        &mut self,
        picture: ProductPicture,
        at: TimeOfDay,
        now: i64,
        zone: &Tz,
    ) -> Result<(), String> {
        at.check()?;
        self.confirm(picture, now);
        self.status = Status::Paused;
        self.plan_start(at, now, zone)
    }

    /// Merkt den Bau für die nächste Uhrzeit `at` vor.
    pub fn plan_start<Tz: TimeZone>(
        &mut self,
        at: TimeOfDay,
        now: i64,
        zone: &Tz,
    ) -> Result<(), String> {
        let resting = matches!(
            self.status,
            Status::Paused
                | Status::Waiting { .. }
                | Status::NeedsYou {
                    need: Need::Overslept
                }
        );
        if !resting || matches!(self.stage, Stage::Picture | Stage::Confirm) {
            return Err("Gerade gibt es nichts vorzumerken.".into());
        }
        let at = at.check()?;
        let until = at.next(now, zone).ok_or("Das ist keine Uhrzeit.")?;
        // Wie „Weiter“, nur später.
        self.resume();
        self.status = Status::Waiting {
            until,
            reason: WaitReason::Tonight,
        };
        Ok(())
    }

    /// Schlief der Rechner zur vorgemerkten Zeit, fragt DEVwerft, statt mitten am
    /// Tag loszulegen. `true`, wenn das gerade so kam.
    pub fn oversleep(&mut self, now: i64) -> bool {
        let Status::Waiting {
            until,
            reason: WaitReason::Tonight,
        } = self.status
        else {
            return false;
        };
        if now - until <= LATE {
            return false;
        }
        self.status = Status::NeedsYou {
            need: Need::Overslept,
        };
        self.note(now, LogKind::Overslept, "");
        true
    }

    /// Setzt oder entfernt die Arbeitszeiten. Eine Pause ihretwegen endet dann
    /// passend zu den neuen.
    pub fn set_hours<Tz: TimeZone>(&mut self, hours: Option<Hours>, now: i64, zone: &Tz) {
        self.hours = hours;
        if let Status::Waiting {
            until,
            reason: WaitReason::Hours,
        } = &mut self.status
        {
            *until = hours
                .and_then(|hours| hours.closed_until(now, zone))
                .unwrap_or(now);
        }
    }

    /// „Jetzt weiter“: Der Mensch will es sofort, auch außerhalb der
    /// Arbeitszeiten. Ab dem nächsten Beginn gelten sie wieder.
    pub fn resume_now(&mut self) {
        self.resume();
        self.overtime = self.hours.is_some();
    }

    /// Wann die nächste Arbeitszeit beginnt, wenn gerade keine ist.
    pub(super) fn off_duty(&self, now: i64) -> Option<i64> {
        if self.overtime {
            return None;
        }
        self.hours?.closed_until(now, &chrono::Local)
    }

    /// Darf hier jetzt etwas von selbst geschehen?
    pub fn on_duty(&self, now: i64) -> bool {
        self.off_duty(now).is_none()
    }

    /// Hat die Arbeitszeit begonnen, sind die Überstunden vorbei.
    pub(super) fn clock_in(&mut self, now: i64) {
        let closed = |hours: Hours| hours.closed_until(now, &chrono::Local).is_some();
        self.overtime = self.overtime && self.hours.is_some_and(closed);
    }

    /// Hier beginnt ein Bau später von selbst. Schliefe der Rechner vorher ein,
    /// käme es nicht dazu.
    pub fn awaits_start(&self) -> bool {
        self.stage != Stage::Live
            && matches!(
                self.status,
                Status::Waiting {
                    reason: WaitReason::Tonight | WaitReason::Hours,
                    ..
                }
            )
    }
}
