//! „Heute Nacht bauen“ und feste Arbeitszeiten (ADR-0149).

use std::path::Path;

use chrono::{Local, NaiveDate, TimeZone, Timelike};
use chrono_tz::Europe::Berlin;
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    Hours, Journey, JourneyStore, LATE, LogKind, Need, NewJourney, ProductPicture, Stage, Status,
    TimeOfDay, WaitReason, should_run,
};

fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    let day = NaiveDate::from_ymd_opt(year, month, day).unwrap();
    let wall = day.and_hms_opt(hour, minute, 0).unwrap();
    Berlin
        .from_local_datetime(&wall)
        .earliest()
        .unwrap()
        .timestamp()
}

fn shown(at: i64) -> String {
    let time = Berlin.timestamp_opt(at, 0).unwrap();
    time.format("%d.%m. %H:%M").to_string()
}

fn confirmed(now: i64) -> Journey {
    let new = NewJourney {
        project: "/p".into(),
        name: "Rezepte".into(),
        idea: "Rezeptbuch".into(),
        harness: HarnessKind::Claude,
        language: "de".into(),
        trust: false,
        hooks: false,
        helper: None,
    };
    let mut journey = Journey::new(new, "main", now);
    journey.confirm(ProductPicture::default(), now);
    journey.status = Status::Paused;
    journey
}

const ELEVEN: TimeOfDay = TimeOfDay {
    hour: 23,
    minute: 0,
};

#[test]
fn heute_nacht_ist_das_naechste_mal() {
    let next = |time: TimeOfDay, now| shown(time.next(now, &Berlin).unwrap());
    let evening = at(2026, 12, 31, 18, 0);
    assert_eq!(next(ELEVEN, evening), "31.12. 23:00");
    assert_eq!(next(TimeOfDay::new(2, 30), evening), "01.01. 02:30");
    // Genau jetzt ist vorbei, sonst begänne es sofort statt morgen.
    assert_eq!(next(TimeOfDay::new(18, 0), evening), "01.01. 18:00");
}

#[test]
fn die_zeitumstellung_verschiebt_und_verdoppelt_nichts() {
    // Am 28.3.2027 springt die Uhr von 2 auf 3, am 31.10.2027 von 3 auf 2.
    let spring = at(2027, 3, 27, 18, 0);
    let autumn = at(2027, 10, 30, 18, 0);
    let six = TimeOfDay::new(6, 0);
    assert_eq!(six.next(spring, &Berlin).unwrap() - spring, 11 * 3600);
    assert_eq!(six.next(autumn, &Berlin).unwrap() - autumn, 13 * 3600);
    let half_past = TimeOfDay::new(2, 30);
    let skipped = half_past.next(spring, &Berlin).unwrap();
    assert_eq!(shown(skipped), "28.03. 03:00");
    let first = half_past.next(autumn, &Berlin).unwrap();
    assert_eq!(first - autumn, 8 * 3600 + 1800);
    // Eine Stunde später zeigt die Uhr noch einmal halb drei. Es bleibt bei einem Mal.
    assert_eq!(
        shown(half_past.next(first, &Berlin).unwrap()),
        "01.11. 02:30"
    );
}

#[test]
fn der_bau_beginnt_zur_gewaehlten_zeit() {
    let now = at(2026, 12, 31, 18, 0);
    let start = at(2026, 12, 31, 23, 0);
    let mut journey = confirmed(now);
    journey.stage = Stage::Confirm;
    let picture = ProductPicture::default();
    journey.confirm_for(picture, ELEVEN, now, &Berlin).unwrap();
    assert_eq!(journey.stage, Stage::Plan);
    let status = Status::Waiting {
        until: start,
        reason: WaitReason::Tonight,
    };
    assert_eq!(journey.status, status);
    assert!(journey.awaits_start());
    assert!(!should_run(&journey, start - 1));
    // Ein Neustart ändert daran nichts, und zu früh fragt niemand.
    let dir = tempfile::tempdir().unwrap();
    let store = JourneyStore::new(&dir.path().join("journeys.json"));
    store.put(&journey).unwrap();
    let mut journey = store.get(Path::new("/p")).unwrap().unwrap();
    assert!(!journey.oversleep(start + LATE));
    assert!(should_run(&journey, start));
}

#[test]
fn wer_verschlaeft_wird_gefragt_statt_ueberrascht() {
    let now = at(2026, 12, 31, 18, 0);
    let morning = at(2027, 1, 1, 8, 0);
    let mut journey = confirmed(now);
    journey.plan_start(ELEVEN, now, &Berlin).unwrap();
    assert!(journey.oversleep(morning));
    assert_eq!(journey.needs(), Some(&Need::Overslept));
    assert_eq!(journey.log[0].kind, LogKind::Overslept);
    assert!(!should_run(&journey, i64::MAX) && !journey.awaits_start());
    assert!(!journey.oversleep(morning), "nur einmal fragen");
    assert!(journey.can_continue().is_ok(), "auch vom Handy");
    // Auf die nächste Nacht verschieben geht gleich dort.
    journey.plan_start(ELEVEN, morning, &Berlin).unwrap();
    assert!(journey.awaits_start());
    // Andere Pausen verschläft niemand.
    journey.status = Status::Waiting {
        until: now,
        reason: WaitReason::Limit,
    };
    assert!(!journey.oversleep(morning) && should_run(&journey, morning));
}

#[test]
fn vormerken_geht_nur_wenn_etwas_zu_bauen_ist() {
    let now = at(2026, 12, 31, 18, 0);
    let mut journey = confirmed(now);
    let mut refused = |status: Status, stage: Stage| {
        (journey.status, journey.stage) = (status, stage);
        journey.plan_start(ELEVEN, now, &Berlin).is_err()
    };
    assert!(refused(Status::Working, Stage::Build));
    assert!(refused(Status::Idle, Stage::Live));
    let need = Need::Confirm;
    assert!(refused(Status::NeedsYou { need }, Stage::Confirm));
    let bad = TimeOfDay::new(24, 0);
    let mut journey = confirmed(now);
    assert!(journey.plan_start(bad, now, &Berlin).is_err());
    assert_eq!(journey.status, Status::Paused);
}

#[test]
fn arbeitszeiten_gehen_auch_ueber_mitternacht() {
    let night = Hours {
        from: TimeOfDay::new(22, 0),
        to: TimeOfDay::new(6, 0),
    };
    let closed = |hours: Hours, hour, minute| {
        let now = at(2026, 12, 30, hour, minute);
        hours.closed_until(now, &Berlin).map(shown)
    };
    assert_eq!(closed(night, 22, 0), None);
    assert_eq!(closed(night, 5, 59), None);
    assert_eq!(closed(night, 6, 0).unwrap(), "30.12. 22:00");
    let noon = Hours {
        from: TimeOfDay::new(12, 0),
        to: TimeOfDay::new(13, 30),
    };
    assert_eq!(closed(noon, 13, 29), None);
    assert_eq!(closed(noon, 13, 30).unwrap(), "31.12. 12:00");
    assert!(night.check().is_ok());
    let (from, to) = (ELEVEN, ELEVEN);
    assert!(Hours { from, to }.check().is_err());
}

#[test]
fn neue_arbeitszeiten_gelten_auch_fuer_die_laufende_pause() {
    let now = at(2026, 12, 30, 12, 0);
    let until_night = Hours {
        from: ELEVEN,
        to: TimeOfDay::new(6, 0),
    };
    let mut journey = confirmed(now);
    journey.status = Status::Waiting {
        until: i64::MAX,
        reason: WaitReason::Hours,
    };
    journey.set_hours(Some(until_night), now, &Berlin);
    let waits = |until| Status::Waiting {
        until,
        reason: WaitReason::Hours,
    };
    assert_eq!(journey.status, waits(at(2026, 12, 30, 23, 0)));
    journey.set_hours(None, now, &Berlin);
    assert!(should_run(&journey, now));
}

#[test]
fn die_arbeitszeiten_lassen_sich_waehrend_des_bauens_aendern() {
    let dir = tempfile::tempdir().unwrap();
    let store = JourneyStore::new(&dir.path().join("journeys.json"));
    let mut running = confirmed(0);
    running.status = Status::Working;
    store.put(&running).unwrap();
    let hour = Local::now().hour() as u8;
    let hours = Hours {
        from: TimeOfDay::new(hour, 0),
        to: TimeOfDay::new((hour + 8) % 24, 0),
    };
    store
        .update(Path::new("/p"), |j| j.set_hours(Some(hours), 0, &Local))
        .unwrap();
    store.sync(&mut running).unwrap();
    assert_eq!(running.hours, Some(hours));
}
