//! Zeitplan: täglich oder wöchentlich zu einer vollen Stunde, in Ortszeit.
//! Verpasste Termine (Rechner aus, Deckel zu) werden beim nächsten Blick nachgeholt.

use chrono::{Datelike, Duration, Local, NaiveDateTime, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};

use crate::harness::HarnessKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Frequency {
    Daily,
    #[default]
    Weekly,
}

/// Einstellungen des Autopiloten für ein Projekt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub frequency: Frequency,
    /// Wochentag bei wöchentlichem Lauf, 0 = Montag … 6 = Sonntag.
    pub weekday: u8,
    /// Volle Stunde in Ortszeit, 0–23.
    pub hour: u8,
    pub dependencies: bool,
    pub security: bool,
    pub branches: bool,
    pub triage: bool,
    /// Stimmen Befehle und Pfade in `AGENTS.md` und Co. noch?
    pub guide: bool,
    /// Kompatible Abhängigkeits-Updates als Pull Request vorschlagen.
    pub propose_updates: bool,
    /// Eigene Vorschläge nach grüner CI selbst zusammenführen (ADR-0124).
    pub merge_updates: bool,
    /// Eigene Vorschläge bei roter CI zerlegen und frisch halten (ADR-0156).
    pub mend_updates: bool,
    /// Eine neue Version als Vorschlag vorbereiten, sobald es sich lohnt (ADR-0160).
    pub prepare_versions: bool,
    /// Dieser Agent räumt einmal im Monat etwas Kleines auf (ADR-0161). Ab Werk
    /// keiner, denn ein Agent kostet.
    pub tidy: Option<HarnessKind>,
    /// Bei neuen Warnungen eine Benachrichtigung des Systems zeigen.
    pub notify: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            frequency: Frequency::Weekly,
            weekday: 0,
            hour: 9,
            dependencies: true,
            security: true,
            branches: true,
            triage: true,
            guide: true,
            propose_updates: true,
            merge_updates: false,
            mend_updates: true,
            prepare_versions: true,
            tidy: None,
            notify: true,
        }
    }
}

impl Settings {
    /// Darf der Autopilot hier eigene Vorschläge zusammenführen?
    pub fn merges(&self) -> bool {
        self.proposes() && self.merge_updates
    }

    /// Darf er eigene Vorschläge umbauen?
    pub fn mends(&self) -> bool {
        self.proposes() && self.mend_updates
    }

    /// Darf er neue Versionen vorbereiten?
    pub fn prepares(&self) -> bool {
        self.enabled && self.prepare_versions
    }

    /// Wer hier aufräumen darf.
    pub fn tidies(&self) -> Option<HarnessKind> {
        self.tidy.filter(|_| self.enabled)
    }

    fn proposes(&self) -> bool {
        self.enabled && self.dependencies && self.propose_updates
    }

    fn slot_on(&self, day: chrono::NaiveDate) -> Option<NaiveDateTime> {
        let fits = match self.frequency {
            Frequency::Daily => true,
            Frequency::Weekly => {
                day.weekday().num_days_from_monday() == u32::from(self.weekday % 7)
            }
        };
        fits.then(|| {
            day.and_time(
                NaiveTime::from_hms_opt(u32::from(self.hour % 24), 0, 0).unwrap_or_default(),
            )
        })
    }

    /// Letzter planmäßiger Termin bis einschließlich `now`.
    fn latest_slot(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        (0..8)
            .filter_map(|back| self.slot_on(now.date() - Duration::days(back)))
            .find(|slot| *slot <= now)
    }
}

/// Nächster Termin nach `now`, `None` wenn der Autopilot aus ist.
pub fn next_run(settings: &Settings, now: NaiveDateTime) -> Option<NaiveDateTime> {
    if !settings.enabled {
        return None;
    }
    (0..8)
        .filter_map(|ahead| settings.slot_on(now.date() + Duration::days(ahead)))
        .find(|slot| *slot > now)
}

/// Fällig, wenn seit `last` (letzter Lauf oder Zeitpunkt des Einschaltens)
/// ein Termin verstrichen ist.
pub fn is_due(settings: &Settings, last: NaiveDateTime, now: NaiveDateTime) -> bool {
    settings.enabled && settings.latest_slot(now).is_some_and(|slot| slot > last)
}

/// Unix-Zeit in Ortszeit.
pub fn local_time(unix: i64) -> NaiveDateTime {
    Local
        .timestamp_opt(unix, 0)
        .single()
        .map(|t| t.naive_local())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    fn weekly_monday_nine() -> Settings {
        Settings {
            enabled: true,
            ..Settings::default()
        }
    }

    #[test]
    fn aus_ist_nie_faellig() {
        let s = Settings::default();
        assert!(!is_due(&s, at(2026, 12, 1, 0, 0), at(2026, 12, 31, 0, 0)));
        assert_eq!(next_run(&s, at(2026, 12, 19, 8, 0)), None);
    }

    #[test]
    fn woechentlich_am_montag_um_neun() {
        let s = weekly_monday_nine();
        // 19.12.2026 ist ein Samstag, der nächste Montag ist der 21.12.
        assert_eq!(
            next_run(&s, at(2026, 12, 19, 8, 0)),
            Some(at(2026, 12, 21, 9, 0))
        );
        // Genau um neun ist der Termin vorbei, der nächste liegt eine Woche später.
        assert_eq!(
            next_run(&s, at(2026, 12, 21, 9, 0)),
            Some(at(2026, 12, 28, 9, 0))
        );
    }

    #[test]
    fn verpasster_termin_wird_nachgeholt() {
        let s = weekly_monday_nine();
        let last = at(2026, 12, 14, 9, 5);
        assert!(!is_due(&s, last, at(2026, 12, 21, 8, 59)));
        assert!(is_due(&s, last, at(2026, 12, 21, 9, 0)));
        // Rechner war Montag aus, am Mittwoch wird nachgeholt.
        assert!(is_due(&s, last, at(2026, 12, 23, 14, 0)));
        // Nach dem Nachholen ist bis zum nächsten Montag Ruhe.
        assert!(!is_due(
            &s,
            at(2026, 12, 23, 14, 1),
            at(2026, 12, 27, 23, 0)
        ));
    }

    #[test]
    fn taeglich_zur_vollen_stunde() {
        let s = Settings {
            enabled: true,
            frequency: Frequency::Daily,
            hour: 7,
            ..Settings::default()
        };
        assert_eq!(
            next_run(&s, at(2026, 12, 19, 8, 0)),
            Some(at(2026, 12, 20, 7, 0))
        );
        assert_eq!(
            next_run(&s, at(2026, 12, 19, 6, 0)),
            Some(at(2026, 12, 19, 7, 0))
        );
        // Eingeschaltet um 8 Uhr: erst am nächsten Morgen fällig.
        assert!(!is_due(&s, at(2026, 12, 19, 8, 0), at(2026, 12, 19, 23, 0)));
        assert!(is_due(&s, at(2026, 12, 19, 8, 0), at(2026, 12, 20, 7, 0)));
    }

    #[test]
    fn unsinnige_werte_werden_begrenzt() {
        let s = Settings {
            enabled: true,
            weekday: 13,
            hour: 30,
            ..Settings::default()
        };
        // 13 % 7 = 6 (Sonntag), 30 % 24 = 6 Uhr.
        assert_eq!(
            next_run(&s, at(2026, 12, 19, 8, 0)),
            Some(at(2026, 12, 20, 6, 0))
        );
    }

    #[test]
    fn alte_einstellungen_ohne_neue_felder_laden() {
        let s: Settings = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(s.enabled && s.dependencies && s.notify);
        assert!(!s.merges(), "zusammenführen nur nach dem Einschalten");
    }
}
