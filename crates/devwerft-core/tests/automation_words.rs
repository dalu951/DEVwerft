//! Automationen in eigenen Worten (ADR-0121): Die Listen hier sind die Zusage, welche
//! Sätze DEVwerft ohne Agenten versteht und wo es lieber fragt, statt zu raten.

use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;

use chrono::NaiveDate;
use devwerft_core::automation::words::{
    Answers, Ask, Clock, Kind, Question, Reading, Why, WordsError, ask_agent, understand,
};
use devwerft_core::automation::{CiResult, Filter, Monthly, ProductChange, Times, Trigger};
use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError};

const ALL: &[u8] = &[0, 1, 2, 3, 4, 5, 6];
const WORK: &[u8] = &[0, 1, 2, 3, 4];

type Schedule = (&'static str, &'static [u8], (u8, u8), &'static str);
type TimeQuestion = (&'static str, Why, &'static [(u8, u8)]);
type DayQuestion = (&'static str, Why, &'static [&'static [u8]]);

fn read(sentence: &str) -> Reading {
    understand(sentence, &Answers::default()).unwrap()
}

fn clock(hour: u8, minute: u8) -> Clock {
    Clock { hour, minute }
}

fn understood(sentence: &str) -> (Trigger, String) {
    match read(sentence) {
        Reading::Understood { trigger, task } => (trigger, task),
        other => panic!("„{sentence}“ führte zu {other:?}"),
    }
}

fn question(sentence: &str) -> (Ask, Why) {
    match read(sentence) {
        Reading::Question(Question { ask, why, .. }) => (ask, why),
        other => panic!("„{sentence}“ hätte eine Frage gebraucht, wurde aber {other:?}"),
    }
}

#[test]
fn uebliche_zeitangaben_fuehren_zum_richtigen_zeitplan() {
    let cases: &[Schedule] = &[
        // Deutsch
        (
            "Jeden Montag um 8 die offenen Fragen zusammenfassen",
            &[0],
            (8, 0),
            "Die offenen Fragen zusammenfassen",
        ),
        (
            "Fasse jeden Montag um 8 Uhr die offenen Fragen zusammen",
            &[0],
            (8, 0),
            "Fasse die offenen Fragen zusammen",
        ),
        (
            "Jeden Tag um 9:30 Uhr: Was hat sich geändert?",
            ALL,
            (9, 30),
            "Was hat sich geändert?",
        ),
        (
            "Täglich 9 Uhr offene Baustellen nennen",
            ALL,
            (9, 0),
            "Offene Baustellen nennen",
        ),
        (
            "Offene Baustellen nennen, täglich um 09:15",
            ALL,
            (9, 15),
            "Offene Baustellen nennen",
        ),
        (
            "Werktags um 7.45 Uhr den Stand zeigen",
            WORK,
            (7, 45),
            "Den Stand zeigen",
        ),
        (
            "An Werktagen um 7 Uhr 30 den Stand zeigen",
            WORK,
            (7, 30),
            "Den Stand zeigen",
        ),
        (
            "Montag bis Freitag um 17 Uhr einen Tagesbericht schreiben",
            WORK,
            (17, 0),
            "Einen Tagesbericht schreiben",
        ),
        ("Mo-Fr 17:00 Tagesbericht", WORK, (17, 0), "Tagesbericht"),
        (
            "Von Montag bis Donnerstag um 16 Uhr Bericht schreiben",
            &[0, 1, 2, 3],
            (16, 0),
            "Bericht schreiben",
        ),
        (
            "Freitag bis Montag um 10 Uhr nachsehen",
            &[0, 4, 5, 6],
            (10, 0),
            "Nachsehen",
        ),
        (
            "Montags und donnerstags um halb neun die Abhängigkeiten prüfen",
            &[0, 3],
            (8, 30),
            "Die Abhängigkeiten prüfen",
        ),
        (
            "Jeden Montag, Mittwoch und Freitag um 12 Uhr aufräumen",
            &[0, 2, 4],
            (12, 0),
            "Aufräumen",
        ),
        (
            "Jeden Montag und jeden Donnerstag um 6 Uhr aufräumen",
            &[0, 3],
            (6, 0),
            "Aufräumen",
        ),
        (
            "Jeden Abend um 8 zusammenfassen, was heute geschah",
            ALL,
            (20, 0),
            "Zusammenfassen, was heute geschah",
        ),
        (
            "Jeden Morgen um acht sagen, was ansteht",
            ALL,
            (8, 0),
            "Sagen, was ansteht",
        ),
        (
            "Jede Nacht um 2 die Tests durchsehen",
            ALL,
            (2, 0),
            "Die Tests durchsehen",
        ),
        (
            "Jede Nacht um 11 die Tests durchsehen",
            ALL,
            (23, 0),
            "Die Tests durchsehen",
        ),
        (
            "Jeden Freitagabend um 6 die Woche zusammenfassen",
            &[4],
            (18, 0),
            "Die Woche zusammenfassen",
        ),
        (
            "Freitags um 5 Uhr nachmittags die Woche zusammenfassen",
            &[4],
            (17, 0),
            "Die Woche zusammenfassen",
        ),
        (
            "Jeden Sonntag am Abend um 7 die Woche planen",
            &[6],
            (19, 0),
            "Die Woche planen",
        ),
        (
            "Jeden Dienstag um Viertel nach acht aufräumen",
            &[1],
            (8, 15),
            "Aufräumen",
        ),
        (
            "Jeden Dienstag um Viertel vor neun aufräumen",
            &[1],
            (8, 45),
            "Aufräumen",
        ),
        (
            "Jeden Dienstag um zehn vor 9 aufräumen",
            &[1],
            (8, 50),
            "Aufräumen",
        ),
        (
            "Jeden Dienstag um dreiviertel acht aufräumen",
            &[1],
            (7, 45),
            "Aufräumen",
        ),
        (
            "Jeden Tag außer Sonntag um 9 Uhr nachsehen",
            &[0, 1, 2, 3, 4, 5],
            (9, 0),
            "Nachsehen",
        ),
        (
            "Täglich außer am Wochenende um 9 Uhr nachsehen",
            WORK,
            (9, 0),
            "Nachsehen",
        ),
        (
            "Jede Woche am Mittwoch um 14 Uhr nachsehen",
            &[2],
            (14, 0),
            "Nachsehen",
        ),
        (
            "Einmal täglich um 23 Uhr nachsehen",
            ALL,
            (23, 0),
            "Nachsehen",
        ),
        ("Täglich um Mitternacht nachsehen", ALL, (0, 0), "Nachsehen"),
        ("Jeden Montag um 03:00 nachsehen", &[0], (3, 0), "Nachsehen"),
        ("Jeden Montag um 0 Uhr nachsehen", &[0], (0, 0), "Nachsehen"),
        ("JEDEN MONTAG UM 8 UHR NACHSEHEN", &[0], (8, 0), "NACHSEHEN"),
        // Tage und Zeiten im Auftrag selbst
        (
            "Jeden Montag um 8 zusammenfassen, was seit Freitag passiert ist",
            &[0],
            (8, 0),
            "Zusammenfassen, was seit Freitag passiert ist",
        ),
        (
            "Jeden Montag um 8 sagen, was am Wochenende passiert ist",
            &[0],
            (8, 0),
            "Sagen, was am Wochenende passiert ist",
        ),
        (
            "Jeden Montag um 8 den täglichen Bericht der Nacht-Builds lesen",
            &[0],
            (8, 0),
            "Den täglichen Bericht der Nacht-Builds lesen",
        ),
        (
            "Jeden Montag um 8 Issues mit 3 Kommentaren nennen",
            &[0],
            (8, 0),
            "Issues mit 3 Kommentaren nennen",
        ),
        (
            "Jeden Montag um 8 schauen, ob es neue Issues gibt",
            &[0],
            (8, 0),
            "Schauen, ob es neue Issues gibt",
        ),
        (
            "Jeden Abend um 18 Uhr sagen, was morgen ansteht",
            ALL,
            (18, 0),
            "Sagen, was morgen ansteht",
        ),
        // Englisch
        (
            "Every Monday at 8am summarise the open questions",
            &[0],
            (8, 0),
            "Summarise the open questions",
        ),
        (
            "Summarise the open questions every Monday at 8 a.m.",
            &[0],
            (8, 0),
            "Summarise the open questions",
        ),
        (
            "Every day at 17:00 list what changed",
            ALL,
            (17, 0),
            "List what changed",
        ),
        (
            "Every weekday at 9:30 am list what changed",
            WORK,
            (9, 30),
            "List what changed",
        ),
        (
            "On weekdays at 5 pm list what changed",
            WORK,
            (17, 0),
            "List what changed",
        ),
        (
            "Every morning at 8 tell me what is next",
            ALL,
            (8, 0),
            "Tell me what is next",
        ),
        (
            "Every evening at half past eight tell me what is next",
            ALL,
            (20, 30),
            "Tell me what is next",
        ),
        (
            "Every night at 11 check the builds",
            ALL,
            (23, 0),
            "Check the builds",
        ),
        (
            "On Mondays and Thursdays at noon check the dependencies",
            &[0, 3],
            (12, 0),
            "Check the dependencies",
        ),
        (
            "Monday to Friday at 4 in the afternoon write a report",
            WORK,
            (16, 0),
            "Write a report",
        ),
        (
            "Every Tuesday at quarter to nine in the morning tidy up",
            &[1],
            (8, 45),
            "Tidy up",
        ),
        (
            "Every day except Sunday at 9 am tidy up",
            &[0, 1, 2, 3, 4, 5],
            (9, 0),
            "Tidy up",
        ),
        (
            "Every week on Wednesday at 2 pm tidy up",
            &[2],
            (14, 0),
            "Tidy up",
        ),
        ("Daily at 08:00 tidy up", ALL, (8, 0), "Tidy up"),
        (
            "Every Monday at 9 am write the daily report",
            &[0],
            (9, 0),
            "Write the daily report",
        ),
        ("Every day at midnight tidy up", ALL, (0, 0), "Tidy up"),
        // Aus einer Gegenprobe mit fremden Sätzen
        (
            "Kannst du bitte jeden Morgen um halb 9 die neuen Issues ansehen?",
            ALL,
            (8, 30),
            "Kannst du bitte die neuen Issues ansehen?",
        ),
        ("Nur montags um 8 Uhr aufräumen", &[0], (8, 0), "Aufräumen"),
        ("Täglich 18h aufräumen", ALL, (18, 0), "Aufräumen"),
        ("Jeden Tag um 18h30 aufräumen", ALL, (18, 30), "Aufräumen"),
        (
            "Jeden Montag um 8 Uhr sagen, was am letzten Freitag geschah",
            &[0],
            (8, 0),
            "Sagen, was am letzten Freitag geschah",
        ),
        (
            "Jeden Freitag um 16 Uhr die Arbeit von Montag bis Freitag zusammenfassen",
            &[4],
            (16, 0),
            "Die Arbeit von Montag bis Freitag zusammenfassen",
        ),
        (
            "On Friday afternoons at 4 write release notes",
            &[4],
            (16, 0),
            "Write release notes",
        ),
        (
            "Please check the dependencies on Tuesdays at 14:00.",
            &[1],
            (14, 0),
            "Please check the dependencies.",
        ),
    ];
    let mut wrong = Vec::new();
    for (sentence, days, (hour, minute), task) in cases {
        let expected = Reading::Understood {
            trigger: Trigger::Schedule(Times {
                days: days.to_vec(),
                hour: *hour,
                minute: *minute,
            }),
            task: task.to_string(),
        };
        let found = read(sentence);
        if found != expected {
            wrong.push(format!("{sentence}\n   {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn mehrdeutige_uhrzeiten_fuehren_zu_einer_frage() {
    let cases: &[TimeQuestion] = &[
        (
            "Jeden Montag die offenen Fragen zusammenfassen",
            Why::Missing,
            &[(8, 0), (12, 0), (18, 0)],
        ),
        (
            "Every Monday summarise the open questions",
            Why::Missing,
            &[(8, 0), (12, 0), (18, 0)],
        ),
        (
            "Jeden Morgen sagen, was ansteht",
            Why::Vague,
            &[(7, 0), (8, 0), (9, 0)],
        ),
        (
            "Jeden Montag abends aufräumen",
            Why::Vague,
            &[(18, 0), (19, 0), (20, 0)],
        ),
        (
            "Every Friday afternoon tidy up",
            Why::Vague,
            &[(14, 0), (15, 0), (16, 0)],
        ),
        (
            "Nachts die Tests durchsehen",
            Why::Vague,
            &[(22, 0), (2, 0), (4, 0)],
        ),
        // Nachts oder nachmittags?
        (
            "Jeden Montag um 3 aufräumen",
            Why::HalfDay,
            &[(3, 0), (15, 0)],
        ),
        (
            "Jeden Montag um halb fünf aufräumen",
            Why::HalfDay,
            &[(4, 30), (16, 30)],
        ),
        (
            "Every Monday at 8 summarise the open questions",
            Why::HalfDay,
            &[(8, 0), (20, 0)],
        ),
        (
            "Every Monday at 9:30 tidy up",
            Why::HalfDay,
            &[(9, 30), (21, 30)],
        ),
        (
            "Every Monday at 12 tidy up",
            Why::HalfDay,
            &[(0, 0), (12, 0)],
        ),
        // Ungefähr, Zeiträume und Widersprüche
        ("Jeden Montag gegen 8 Uhr aufräumen", Why::Vague, &[(8, 0)]),
        ("Jeden Montag vor 9 Uhr aufräumen", Why::Vague, &[(9, 0)]),
        (
            "Jeden Montag zwischen 8 und 10 Uhr aufräumen",
            Why::Vague,
            &[(8, 0), (10, 0)],
        ),
        (
            "Every Monday between 8 and 10 am tidy up",
            Why::Vague,
            &[(8, 0), (10, 0)],
        ),
        (
            "Jeden Tag 8-10 Uhr aufräumen",
            Why::Vague,
            &[(8, 0), (10, 0)],
        ),
        (
            "Jeden Montag um kurz vor acht aufräumen",
            Why::Vague,
            &[(8, 0)],
        ),
        (
            "Jeden Montag um viertel acht aufräumen",
            Why::Vague,
            &[(7, 15), (8, 15)],
        ),
        (
            "Every Monday morning at 8 pm tidy up",
            Why::Vague,
            &[(20, 0)],
        ),
        (
            "Jeden Abend um 8 Uhr morgens aufräumen",
            Why::Vague,
            &[(8, 0), (20, 0)],
        ),
        // Mehr als eine
        (
            "Täglich um 8 und 20 Uhr aufräumen",
            Why::Several,
            &[(8, 0), (20, 0)],
        ),
        (
            "Täglich um 8 Uhr und um 20 Uhr aufräumen",
            Why::Several,
            &[(8, 0), (20, 0)],
        ),
        (
            "Täglich um 9 Uhr prüfen, ob die Sicherung um 3 Uhr lief",
            Why::Several,
            &[(3, 0), (9, 0), (15, 0)],
        ),
        // Gehört die Mitternacht noch zum Montag?
        (
            "Jeden Montag um Mitternacht aufräumen",
            Why::Midnight,
            &[(0, 0), (23, 59)],
        ),
        (
            "Jeden Montag um 24 Uhr aufräumen",
            Why::Midnight,
            &[(0, 0), (23, 59)],
        ),
        (
            "Every Monday at 12 am tidy up",
            Why::Midnight,
            &[(0, 0), (23, 59)],
        ),
        (
            "Jeden Montag um 8 Prozent reduzieren",
            Why::Missing,
            &[(8, 0), (12, 0), (18, 0)],
        ),
        (
            "Jeden Montag um 25 Uhr aufräumen",
            Why::Missing,
            &[(8, 0), (12, 0), (18, 0)],
        ),
    ];
    let mut wrong = Vec::new();
    for (sentence, why, times) in cases {
        let times: Vec<Clock> = times.iter().map(|(h, m)| clock(*h, *m)).collect();
        let found = read(sentence);
        let fits = matches!(&found, Reading::Question(Question { ask: Ask::Time, why: w, times: t, .. }) if w == why && *t == times);
        if !fits {
            wrong.push(format!("{sentence}\n   {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn unklare_tage_fuehren_zu_einer_frage() {
    let cases: &[DayQuestion] = &[
        ("Fasse die offenen Fragen zusammen", Why::Missing, &[]),
        (
            "Zu Beginn der Arbeitswoche um 8 Uhr aufräumen",
            Why::Missing,
            &[],
        ),
        ("Jede Woche um 8 Uhr aufräumen", Why::Missing, &[]),
        ("Einmal pro Woche aufräumen", Why::Missing, &[]),
        ("Wöchentlich um 8 Uhr aufräumen", Why::Missing, &[]),
        ("Weekly at 8 am tidy up", Why::Missing, &[]),
        (
            "Um 8 Uhr zusammenfassen, was seit Freitag passiert ist",
            Why::Missing,
            &[],
        ),
        // Einmal oder jede Woche?
        ("Am Montag um 8 Uhr aufräumen", Why::Once, &[&[0]]),
        ("On Monday at 8 am tidy up", Why::Once, &[&[0]]),
        ("Morgen um 8 Uhr aufräumen", Why::Once, &[]),
        ("Tomorrow at 8 am tidy up", Why::Once, &[]),
        ("Am 24.12. um 8 Uhr aufräumen", Why::Once, &[]),
        (
            "Fasse um 8 Uhr die Arbeit von Montag bis Freitag zusammen",
            Why::Once,
            &[WORK],
        ),
        (
            "Jedes Wochenende um 10 Uhr aufräumen",
            Why::Several,
            &[&[5], &[6], &[5, 6]],
        ),
        (
            "Am Wochenende um 10 Uhr aufräumen",
            Why::Several,
            &[&[5], &[6], &[5, 6]],
        ),
        (
            "Jeden Montag oder Dienstag um 10 Uhr aufräumen",
            Why::Several,
            &[&[0], &[1], &[0, 1]],
        ),
        (
            "Montags um 8 Uhr und freitags um 16 Uhr aufräumen",
            Why::Several,
            &[&[0], &[4], &[0, 4]],
        ),
        // Was der Zeitplan nicht kann
        (
            "Alle zwei Wochen montags um 8 Uhr aufräumen",
            Why::Rhythm,
            &[&[0]],
        ),
        (
            "Jeden zweiten Montag um 8 Uhr aufräumen",
            Why::Rhythm,
            &[&[0]],
        ),
        (
            "Jeden ersten Montag im Monat um 8 Uhr aufräumen",
            Why::Rhythm,
            &[&[0]],
        ),
        ("Every other Monday at 8 am tidy up", Why::Rhythm, &[&[0]]),
        ("Every second Friday at 8 am tidy up", Why::Rhythm, &[&[4]]),
        ("Alle zwei Monate um 8 Uhr aufräumen", Why::Rhythm, &[]),
        ("Vierteljährlich um 8 Uhr aufräumen", Why::Rhythm, &[]),
        (
            "Every last Friday of the month at 5 pm write the report",
            Why::Rhythm,
            &[&[4]],
        ),
        ("Alle 2 Stunden nachsehen", Why::Rhythm, &[ALL]),
        ("Stündlich nachsehen", Why::Rhythm, &[ALL]),
        ("Every 15 minutes check the build", Why::Rhythm, &[ALL]),
        ("Zweimal täglich nachsehen", Why::Rhythm, &[ALL]),
        ("Twice a day check the build", Why::Rhythm, &[ALL]),
        // Ausnahmen und Zeiträume
        (
            "Täglich um 8 Uhr, am Wochenende nicht, aufräumen",
            Why::Except,
            &[ALL],
        ),
        (
            "Täglich um 8 Uhr aufräumen, aber nicht montags",
            Why::Except,
            &[ALL],
        ),
        (
            "Täglich außer an Feiertagen um 8 Uhr aufräumen",
            Why::Except,
            &[ALL],
        ),
        (
            "Ab Januar jeden Montag um 8 Uhr aufräumen",
            Why::Period,
            &[&[0]],
        ),
        (
            "Every Monday at 8 am until March tidy up",
            Why::Period,
            &[&[0]],
        ),
        (
            "Jeden Montag um 8 Uhr, außer in den Ferien, aufräumen",
            Why::Except,
            &[&[0]],
        ),
        (
            "Jeden Montag um 8, aber nicht im Dezember, aufräumen",
            Why::Except,
            &[&[0]],
        ),
        (
            "Every Monday at 8am except in December tidy up",
            Why::Except,
            &[&[0]],
        ),
        (
            "Am ersten Montag im Monat um 8 Uhr aufräumen",
            Why::Rhythm,
            &[&[0]],
        ),
        ("Alle 8h nachsehen", Why::Rhythm, &[ALL]),
    ];
    let mut wrong = Vec::new();
    for (sentence, why, days) in cases {
        let days: Vec<Vec<u8>> = days.iter().map(|d| d.to_vec()).collect();
        let found = read(sentence);
        let fits = matches!(&found, Reading::Question(Question { ask: Ask::Days, why: w, days: d, .. }) if w == why && *d == days);
        if !fits {
            wrong.push(format!("{sentence}\n   {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn tage_im_monat() {
    let cases = [
        (
            "Am 1. jedes Monats um 8 Uhr aufräumen",
            1,
            (8, 0),
            "Aufräumen",
        ),
        (
            "Am ersten des Monats um 8 Uhr aufräumen",
            1,
            (8, 0),
            "Aufräumen",
        ),
        (
            "Jeden Monat am 15. um 9 Uhr aufräumen",
            15,
            (9, 0),
            "Aufräumen",
        ),
        (
            "Jeden 31. im Monat um 9 Uhr aufräumen",
            31,
            (9, 0),
            "Aufräumen",
        ),
        ("Monatlich am 3. um 9 Uhr aufräumen", 3, (9, 0), "Aufräumen"),
        (
            "Am letzten Tag des Monats um 18 Uhr abrechnen",
            31,
            (18, 0),
            "Abrechnen",
        ),
        (
            "Am letzten Tag im Monat um 18 Uhr abrechnen",
            31,
            (18, 0),
            "Abrechnen",
        ),
        (
            "Am Monatsende um 18 Uhr abrechnen",
            31,
            (18, 0),
            "Abrechnen",
        ),
        (
            "Rechne am Ende jeden Monats um 18 Uhr ab",
            31,
            (18, 0),
            "Rechne ab",
        ),
        ("Immer am Monatsanfang um 9 Uhr planen", 1, (9, 0), "Planen"),
        (
            "On the 1st of every month at 8 am tidy up",
            1,
            (8, 0),
            "Tidy up",
        ),
        (
            "Every month on the 15th at 5 pm tidy up",
            15,
            (17, 0),
            "Tidy up",
        ),
        (
            "On the last day of the month at 6 pm close the books",
            31,
            (18, 0),
            "Close the books",
        ),
        (
            "At the end of each month at 6 pm close the books",
            31,
            (18, 0),
            "Close the books",
        ),
        (
            "Tidy up at 08:00 on the first day of the month",
            1,
            (8, 0),
            "Tidy up",
        ),
    ];
    let mut wrong = Vec::new();
    for (sentence, day, (hour, minute), task) in cases {
        let expected = Reading::Understood {
            trigger: Trigger::Monthly(Monthly { day, hour, minute }),
            task: task.into(),
        };
        let found = read(sentence);
        if found != expected {
            wrong.push(format!("{sentence}\n   {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn unklare_tage_im_monat_fuehren_zu_einer_frage() {
    for (sentence, why, days) in [
        ("Einmal im Monat aufräumen", Why::Missing, &[1, 15, 31][..]),
        ("Monatlich um 8 Uhr aufräumen", Why::Missing, &[1, 15, 31]),
        ("Monthly at 8 am tidy up", Why::Missing, &[1, 15, 31]),
        (
            "Am 1. und 15. jedes Monats um 8 aufräumen",
            Why::Several,
            &[1, 15],
        ),
        (
            "Ab Januar am 1. jedes Monats um 8 aufräumen",
            Why::Period,
            &[1],
        ),
        (
            "Am 1. jedes Monats um 8, außer im Dezember, aufräumen",
            Why::Except,
            &[1],
        ),
    ] {
        let Reading::Question(q) = read(sentence) else {
            panic!("„{sentence}“ hätte eine Frage gebraucht");
        };
        assert_eq!(
            (q.ask, q.why, &q.month_days[..]),
            (Ask::MonthDay, why, days),
            "{sentence}"
        );
    }

    let sentence = "Einmal im Monat aufräumen";
    let mut answers = Answers {
        month_day: Some(31),
        ..Answers::default()
    };
    let Reading::Question(q) = understand(sentence, &answers).unwrap() else {
        panic!("Die Uhrzeit fehlt");
    };
    assert_eq!((q.ask, q.known_day, q.known), (Ask::Time, Some(31), None));
    answers.time = Some(clock(9, 0));
    assert_eq!(
        understand(sentence, &answers).unwrap(),
        Reading::Understood {
            trigger: Trigger::Monthly(Monthly {
                day: 31,
                hour: 9,
                minute: 0
            }),
            task: "Aufräumen".into(),
        }
    );
}

/// Der Monat steht oft nur im Auftrag.
#[test]
fn monate_im_auftrag_sind_kein_zeitplan() {
    for (sentence, days) in [
        (
            "Jeden Montag um 8 die Zahlen des letzten Monats zeigen",
            &[0][..],
        ),
        (
            "Jeden Montag um 8 sagen, was bis Monatsende offen ist",
            &[0],
        ),
        (
            "Täglich um 9 Uhr die Kosten seit dem 1. des Monats zeigen",
            ALL,
        ),
        ("Every Monday at 8 am send the monthly report", &[0]),
    ] {
        let (trigger, _) = understood(sentence);
        assert!(
            matches!(&trigger, Trigger::Schedule(t) if t.days == days),
            "{sentence}: {trigger:?}"
        );
    }
}

#[test]
fn neue_ereignisse_werden_erkannt() {
    let any = Filter::default;
    let product = |on| Trigger::Product { on };
    use ProductChange::{Any, Down, Up};
    let cases = [
        (
            "Wenn ein Pull Request zusammengeführt wird, prüfe die Doku",
            Trigger::Merged(any()),
        ),
        (
            "Wenn ein PR gemergt wurde, prüfe die Doku",
            Trigger::Merged(any()),
        ),
        (
            "Sobald ich einen PR merge, prüfe die Doku",
            Trigger::Merged(any()),
        ),
        ("Nach jedem Merge die Doku prüfen", Trigger::Merged(any())),
        (
            "When a pull request is merged, check the docs",
            Trigger::Merged(any()),
        ),
        (
            "After every merged pull request check the docs",
            Trigger::Merged(any()),
        ),
        (
            "Wenn ein Merge Request von mir gemergt wird, prüfe die Doku",
            Trigger::Merged(Filter {
                contains: String::new(),
                mine_only: true,
            }),
        ),
        (
            "Wenn eine neue Version erscheint, schreib einen Beitrag",
            Trigger::Release,
        ),
        (
            "Wenn es eine neue Version von meinem Projekt gibt, schreib sie auf",
            Trigger::Release,
        ),
        (
            "Bei jeder neuen Version einen Beitrag schreiben",
            Trigger::Release,
        ),
        (
            "Nach jedem Release die Neuigkeiten zusammenfassen",
            Trigger::Release,
        ),
        (
            "When a new version is published, write a post",
            Trigger::Release,
        ),
        (
            "Wenn mein Produkt ausfällt, suche die Ursache",
            product(Down),
        ),
        (
            "Wenn die Seite nicht mehr erreichbar ist, suche die Ursache",
            product(Down),
        ),
        (
            "Suche die Ursache, sobald die Webseite offline ist",
            product(Down),
        ),
        ("Bei einer Störung die Ursache suchen", product(Down)),
        ("When my site goes down, find out why", product(Down)),
        (
            "When the website isn't reachable, find out why",
            product(Down),
        ),
        (
            "Wenn die Seite wieder erreichbar ist, schreib einen Bericht",
            product(Up),
        ),
        ("When the site is back online, write a report", product(Up)),
        (
            "Wenn das Produkt ausfällt oder wieder da ist, sag Bescheid",
            product(Any),
        ),
        (
            "Wenn die Repo-Pflege fertig ist, erkläre mir die Befunde",
            Trigger::Care,
        ),
        ("Nach jeder Pflege die Befunde erklären", Trigger::Care),
        (
            "When repo care is finished, explain the findings",
            Trigger::Care,
        ),
    ];
    let mut wrong = Vec::new();
    for (sentence, trigger) in cases {
        let found = read(sentence);
        let expected = Reading::Understood {
            trigger,
            task: sentence.to_string(),
        };
        if found != expected {
            wrong.push(format!("{sentence}\n   {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    for (sentence, ask) in [
        (
            "Wenn die Automation „Bericht“ fertig ist, fass zusammen",
            Ask::After,
        ),
        ("Nach der Automation „Bericht“ zusammenfassen", Ask::After),
        ("When another automation is done, summarise it", Ask::After),
        ("Nach jedem Ausfall einen Bericht schreiben", Ask::Product),
        // Das ist die Version eines anderen.
        (
            "Wenn eine neue Version von Svelte erscheint, prüfe sie",
            Ask::Trigger,
        ),
        ("Wenn eine Automation scheitert, sag Bescheid", Ask::Trigger),
        (
            "Bei jedem neuen Merge Request die Tests lesen",
            Ask::Trigger,
        ),
        // Davon weiß DEVwerft nichts.
        ("Wenn die Seite langsam lädt, suche die Ursache", Ask::Days),
        ("Wenn die App fertig ist, schreib eine Anleitung", Ask::Days),
        (
            "Fasse zusammen, was für die neue Version noch fehlt",
            Ask::Days,
        ),
    ] {
        assert_eq!(question(sentence).0, ask, "{sentence}");
    }

    let answers = Answers {
        after: Some("17".into()),
        ..Answers::default()
    };
    let read = understand("Nach der Automation „Bericht“ zusammenfassen", &answers).unwrap();
    let Reading::Understood { trigger, .. } = read else {
        panic!("Alles beantwortet");
    };
    let automation = "17".into();
    assert_eq!(trigger, Trigger::After { automation });
}

#[test]
fn ereignisse_behalten_den_ganzen_satz_als_auftrag() {
    let any = Filter::default;
    let bug = || Filter {
        contains: "bug".into(),
        mine_only: false,
    };
    let mine = || Filter {
        contains: String::new(),
        mine_only: true,
    };
    let cases = [
        (
            "Wenn ein neues Issue kommt, ordne es ein",
            Trigger::Issue(any()),
        ),
        (
            "Bei jedem neuen Issue die betroffenen Stellen nennen",
            Trigger::Issue(any()),
        ),
        (
            "Ordne jedes Issue ein, sobald es neu eröffnet wird",
            Trigger::Issue(any()),
        ),
        (
            "Wenn ein neues Issue mit dem Label „bug“ kommt, suche die Ursache",
            Trigger::Issue(bug()),
        ),
        (
            "Wenn ein neues Issue von mir kommt, schreib einen Plan",
            Trigger::Issue(mine()),
        ),
        (
            "Wenn jemand ein Issue aufmacht, begrüße ihn",
            Trigger::Issue(any()),
        ),
        (
            "Every time an issue is opened, label it",
            Trigger::Issue(any()),
        ),
        (
            "When a new issue is opened, assess it",
            Trigger::Issue(any()),
        ),
        (
            "For every new issue name the affected code",
            Trigger::Issue(any()),
        ),
        (
            "Wenn jemand einen neuen Kommentar schreibt, fasse ihn zusammen",
            Trigger::Comment(any()),
        ),
        (
            "Bei neuen Kommentaren kurz sagen, worum es geht",
            Trigger::Comment(any()),
        ),
        (
            "Whenever a new comment arrives, summarise it",
            Trigger::Comment(any()),
        ),
        (
            "Wenn die CI rot wird, erkläre warum",
            Trigger::Ci { on: CiResult::Red },
        ),
        (
            "Sobald der Build fehlschlägt, erkläre warum",
            Trigger::Ci { on: CiResult::Red },
        ),
        (
            "Erkläre mir die Ursache, wenn die Pipeline scheitert",
            Trigger::Ci { on: CiResult::Red },
        ),
        (
            "When the build fails, explain why",
            Trigger::Ci { on: CiResult::Red },
        ),
        (
            "Wenn die CI grün ist, schreib eine kurze Notiz",
            Trigger::Ci {
                on: CiResult::Green,
            },
        ),
        (
            "When CI passes, write a short note",
            Trigger::Ci {
                on: CiResult::Green,
            },
        ),
        (
            "Nach jedem CI-Lauf das Ergebnis zusammenfassen",
            Trigger::Ci { on: CiResult::Any },
        ),
        (
            "After every CI run summarise the result",
            Trigger::Ci { on: CiResult::Any },
        ),
    ];
    for (sentence, expected) in cases {
        assert_eq!(
            understood(sentence),
            (expected, sentence.to_string()),
            "{sentence}"
        );
    }
}

#[test]
fn unklare_ereignisse_fuehren_zu_einer_frage() {
    for (sentence, ask, why) in [
        (
            "Wenn die CI nicht grün ist, erkläre warum",
            Ask::Ci,
            Why::Missing,
        ),
        (
            "Wenn sich bei der CI etwas tut, sag Bescheid",
            Ask::Ci,
            Why::Missing,
        ),
        (
            "Wenn ein Issue geschlossen wird, räume auf",
            Ask::Trigger,
            Why::Event,
        ),
        (
            "Wenn ein neuer Pull Request kommt, prüfe ihn",
            Ask::Trigger,
            Why::Event,
        ),
        (
            "Nach jedem Commit die Doku prüfen",
            Ask::Trigger,
            Why::Event,
        ),
        (
            "When someone opens a pull request, review it",
            Ask::Trigger,
            Why::Event,
        ),
        (
            "Jeden Montag um 8: Wenn ein neues Issue da ist, ordne es ein",
            Ask::Trigger,
            Why::Several,
        ),
    ] {
        assert_eq!(question(sentence), (ask, why), "{sentence}");
    }
}

#[test]
fn antworten_fuellen_genau_die_luecke() {
    let sentence = "Jeden zweiten Montag um 3 aufräumen";
    let mut answers = Answers {
        days: Some(vec![0]),
        ..Answers::default()
    };
    let Reading::Question(Question {
        ask, times, known, ..
    }) = understand(sentence, &answers).unwrap()
    else {
        panic!("Die Uhrzeit ist noch offen");
    };
    assert_eq!((ask, times), (Ask::Time, vec![clock(3, 0), clock(15, 0)]));
    assert_eq!(
        known,
        Some(vec![0]),
        "Die Tage stehen fest und lassen sich zeigen"
    );
    answers.time = Some(clock(15, 0));
    assert_eq!(
        understand(sentence, &answers).unwrap(),
        Reading::Understood {
            trigger: Trigger::Schedule(Times {
                days: vec![0],
                hour: 15,
                minute: 0
            }),
            // Den Rhythmus kennt der Plan nicht, im Auftrag würde er den Agenten verwirren.
            task: "Aufräumen".into(),
        }
    );

    // Von zwei Zeiten bleibt die andere im Auftrag stehen.
    let answers = Answers {
        time: Some(clock(9, 0)),
        ..Answers::default()
    };
    let read = understand(
        "Täglich um 9 Uhr prüfen, ob die Sicherung um 3 Uhr lief",
        &answers,
    )
    .unwrap();
    assert_eq!(
        read,
        Reading::Understood {
            trigger: Trigger::Schedule(Times {
                days: ALL.to_vec(),
                hour: 9,
                minute: 0
            }),
            task: "Prüfen, ob die Sicherung um 3 Uhr lief".into(),
        }
    );

    let answers = Answers {
        ci: Some(CiResult::Red),
        ..Answers::default()
    };
    let read = understand("Wenn die CI nicht grün ist, erkläre warum", &answers).unwrap();
    assert!(matches!(
        read,
        Reading::Understood {
            trigger: Trigger::Ci { on: CiResult::Red },
            ..
        }
    ));

    // Plan oder Ereignis: beides geht.
    let both = "Jeden Montag um 8: Wenn ein neues Issue da ist, ordne es ein";
    for (kind, is_event) in [(Kind::Schedule, false), (Kind::Issue, true)] {
        let answers = Answers {
            kind: Some(kind),
            ..Answers::default()
        };
        let Reading::Understood { trigger, .. } = understand(both, &answers).unwrap() else {
            panic!("{kind:?} ist gewählt");
        };
        assert_eq!(trigger.is_event(), is_event);
    }
}

#[test]
fn seltsame_eingaben_stuerzen_nicht_ab() {
    let long = "jeden Montag um 8 ".repeat(400);
    for sentence in [
        "um",
        "jeden",
        "jeden um",
        "um 8",
        "8",
        ":",
        "Jeden Montag um 8",
        "alle",
        "außer",
        "um 8:",
        "um 99:99",
        "İSTANBUL jeden Montag um 8 ẞ",
        "um halb",
        "viertel vor",
        "zwischen 8 und",
        "wenn",
        "„",
        "Mo-",
        "jeden Mo.",
        "um 8.",
        "am 1",
        "🚀 jeden Tag um 9 Uhr 🚀",
        "um 99999999999999999999 Uhr",
        &long,
    ] {
        understand(sentence, &Answers::default()).unwrap();
    }
    assert_eq!(
        understand("  \n ", &Answers::default()),
        Err(WordsError::Empty)
    );
    let huge = "a".repeat(8001);
    assert_eq!(
        understand(&huge, &Answers::default()),
        Err(WordsError::TooLong)
    );
}

#[test]
fn die_naechsten_termine_folgen_aufeinander() {
    let (Trigger::Schedule(times), _) = understood("Montags und donnerstags um 8 Uhr aufräumen")
    else {
        panic!("Zeitplan erwartet");
    };
    // 1. Juni 2026 ist ein Montag.
    let at = |day: u32, hour: u32| {
        NaiveDate::from_ymd_opt(2026, 6, day)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
    };
    assert_eq!(
        Trigger::Schedule(times).upcoming(at(1, 9), 3),
        vec![at(4, 8), at(8, 8), at(11, 8)]
    );
    assert!(
        Trigger::Schedule(Times {
            days: vec![],
            hour: 8,
            minute: 0
        })
        .upcoming(at(1, 9), 3)
        .is_empty()
    );
}

// ------------------------------------------------------------------ Agent

struct Scripted {
    replies: VecDeque<&'static str>,
    prompts: Vec<String>,
}

impl Agent for Scripted {
    fn run(
        &mut self,
        step: &AgentStep,
        _activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        assert!(step.read_only, "Zum Verstehen ändert niemand etwas");
        self.prompts.push(step.prompt.clone());
        let summary = self.replies.pop_front().expect("zu viele Schritte").into();
        Ok(AgentReply {
            success: true,
            summary,
        })
    }
}

fn asked(sentence: &str, replies: &[&'static str]) -> (Result<Answers, WordsError>, Vec<String>) {
    let mut agent = Scripted {
        replies: replies.iter().copied().collect(),
        prompts: Vec::new(),
    };
    let found = ask_agent(&mut agent, sentence, &AtomicBool::new(false));
    (found, agent.prompts)
}

#[test]
fn der_agent_schlaegt_eine_uhrzeit_nur_vor() {
    let sentence = "Zu Beginn der Arbeitswoche in aller Frühe die offenen Fragen zusammenfassen";
    let reply = r#"```json
{"kind":"schedule","days":[0],"times":["07:00","quatsch"],"ci":null,"task":"Die offenen Fragen zusammenfassen"}
```"#;
    let (answers, prompts) = asked(sentence, &[reply]);
    let mut answers = answers.unwrap();
    assert!(prompts[0].contains(sentence));
    assert_eq!(
        answers.time, None,
        "Eine Uhrzeit setzt nur der Mensch oder sein Satz"
    );
    let Reading::Question(Question {
        ask, times, known, ..
    }) = understand(sentence, &answers).unwrap()
    else {
        panic!("Die Uhrzeit fehlt");
    };
    assert_eq!(
        (ask, times, known),
        (Ask::Time, vec![clock(7, 0)], Some(vec![0]))
    );
    answers.time = Some(clock(7, 0));
    assert_eq!(
        understand(sentence, &answers).unwrap(),
        Reading::Understood {
            trigger: Trigger::Schedule(Times {
                days: vec![0],
                hour: 7,
                minute: 0
            }),
            task: "Die offenen Fragen zusammenfassen".into(),
        }
    );
}

#[test]
fn der_agent_erkennt_auch_ereignisse_oder_gibt_zu_dass_nichts_dasteht() {
    let (answers, _) = asked(
        "Kümmere dich um rote Läufe",
        &[r#"{"kind":"ci","ci":"red","days":[],"times":[],"task":""}"#],
    );
    let answers = answers.unwrap();
    let read = understand("Kümmere dich um rote Läufe", &answers).unwrap();
    assert_eq!(
        read,
        Reading::Understood {
            trigger: Trigger::Ci { on: CiResult::Red },
            task: "Kümmere dich um rote Läufe".into(),
        }
    );

    for (reply, ask) in [
        (
            r#"{"kind":"monthly","month_day":31,"times":["18:00"]}"#,
            Some(Ask::Time),
        ),
        (r#"{"kind":"monthly","month_day":40}"#, Some(Ask::MonthDay)),
        (r#"{"kind":"product","product":"down"}"#, None),
        (r#"{"kind":"after"}"#, Some(Ask::After)),
    ] {
        let (answers, _) = asked("Kümmere dich darum", &[reply]);
        let read = understand("Kümmere dich darum", &answers.unwrap()).unwrap();
        let found = match read {
            Reading::Question(q) => Some(q.ask),
            Reading::Understood { .. } => None,
        };
        assert_eq!(found, ask, "{reply}");
    }

    let (nothing, prompts) = asked("Irgendwas", &["Keine Ahnung.", r#"{"kind":"unknown"}"#]);
    assert_eq!(nothing, Err(WordsError::NotFound));
    assert_eq!(prompts.len(), 2, "Einmal darf er nachbessern");
    let (broken, _) = asked("Irgendwas", &["Keine Ahnung.", "Immer noch nicht."]);
    assert_eq!(broken, Err(WordsError::NotFound));
    // Unsinnige Tage zählen nicht.
    let (odd, _) = asked(
        "Irgendwas",
        &[r#"{"kind":"schedule","days":[9],"times":["25:00"]}"#],
    );
    assert_eq!(odd, Err(WordsError::NotFound));
}
