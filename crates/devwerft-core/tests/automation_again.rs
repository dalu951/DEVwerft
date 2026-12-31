//! Automationen nach einer Nutzungsgrenze (ADR-0152): Der Lauf beginnt genau
//! einmal neu, außer der nächste Termin kommt vorher. Die Uhr ist gestellt.

use std::path::Path;

use chrono::{Duration, NaiveDate, NaiveDateTime};
use devwerft_core::automation::brief::brief;
use devwerft_core::automation::events::{Batch, Seen, finished, releases};
use devwerft_core::automation::{
    Automation, AutomationStore, Cause, Claim, Draft, Hold, Limits, Moment, Outcome, Run,
    RunStatus, Times, Trigger, portable,
};
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::inbox::{Reason, sources};

/// Juni 2026. Der 1. ist ein Montag.
fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    let day = NaiveDate::from_ymd_opt(2026, 6, day).unwrap();
    day.and_hms_opt(hour, minute, 0).unwrap()
}

fn moment(local: NaiveDateTime) -> Moment {
    Moment {
        unix: local.and_utc().timestamp(),
        local,
    }
}

fn unix(local: NaiveDateTime) -> Option<i64> {
    Some(moment(local).unix)
}

fn on_days(days: &[u8], hour: u8) -> Trigger {
    Trigger::Schedule(Times {
        days: days.to_vec(),
        hour,
        minute: 0,
    })
}

fn mondays() -> Trigger {
    on_days(&[0], 8)
}

fn draft(trigger: Trigger) -> Draft {
    Draft {
        project: "/projekt".into(),
        name: "Wochenbericht".into(),
        task: "Fasse die Woche zusammen.".into(),
        trigger,
        harness: HarnessKind::Claude,
        autonomy: Autonomy::ReadOnly,
        limits: Limits {
            runs_per_day: 1,
            ..Limits::default()
        },
    }
}

struct Shelf {
    dir: tempfile::TempDir,
}

impl Shelf {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    /// Jedes Mal frisch geöffnet, wie nach einem Neustart.
    fn store(&self) -> AutomationStore {
        AutomationStore::new(&self.dir.path().join("automationen.json"))
    }

    fn on(&self, draft: Draft, now: NaiveDateTime) -> String {
        let id = self.store().create(draft, moment(now)).unwrap().id;
        self.store().set_enabled(&id, true, moment(now)).unwrap();
        id
    }

    fn get(&self, id: &str) -> Automation {
        self.store().get(id).unwrap()
    }

    fn slot(&self, id: &str, now: NaiveDateTime) -> Claim {
        self.store().claim_slot(id, moment(now)).unwrap()
    }

    fn again(&self, id: &str, now: NaiveDateTime) -> Claim {
        self.store().claim_again(id, moment(now)).unwrap().0
    }

    /// Der Lauf stößt an die Grenze.
    fn limit(&self, run: &Run, until: Option<i64>, now: NaiveDateTime) -> Automation {
        let outcome = Outcome {
            report: "You've hit your limit".into(),
            cost_usd: Some(0.5),
            worktree: Some("wochenbericht".into()),
            files: vec!["bericht.md".into()],
            ..Outcome::default()
        };
        self.store()
            .limited(&run.id, &[], until, outcome, moment(now))
            .unwrap()
    }

    /// Eingeschaltet am Sonntag, am Montag um 8 an der Grenze, frei ab 13 Uhr.
    fn resting(&self) -> (String, Run) {
        let id = self.on(draft(mondays()), at(7, 12, 0));
        let run = started(self.slot(&id, at(8, 8, 0)));
        self.limit(&run, unix(at(8, 13, 0)), at(8, 8, 5));
        (id, run)
    }

    fn done(&self, run: &Run, now: NaiveDateTime) -> Automation {
        self.store()
            .finish(&run.id, RunStatus::Done, Outcome::default(), moment(now))
            .unwrap()
    }
}

fn started(claim: Claim) -> Run {
    match claim {
        Claim::Run(_, run) => *run,
        other => panic!("kein Lauf: {other:?}"),
    }
}

// ----------------------------------------------------------- Zeitplan

#[test]
fn der_wochenbericht_kommt_nach_der_grenze_genau_einmal() {
    let shelf = Shelf::new();
    let (id, first) = shelf.resting();
    let a = shelf.get(&id);
    assert_eq!(a.resumes(), unix(at(8, 13, 1)));
    assert_eq!(a.runs[0].status, RunStatus::Postponed);
    // Vertagt ist nicht fertig, und Halbfertiges bleibt in seiner Kopie.
    assert!(sources::automation(&a, &a.runs[0]).is_none());
    assert_eq!(a.runs[0].outcome.worktree.as_deref(), Some("wochenbericht"));

    assert_eq!(shelf.slot(&id, at(8, 13, 0)), Claim::Nothing);
    assert_eq!(shelf.again(&id, at(8, 13, 0)), Claim::Nothing);
    // Der eine Lauf für heute ist verbraucht. Die Wiederholung darf trotzdem.
    let run = started(shelf.again(&id, at(8, 13, 1)));
    assert!(run.again);
    assert_eq!((run.cause, run.slot), (Cause::Schedule, first.slot));
    assert_ne!(run.id, first.id);
    assert_eq!(shelf.again(&id, at(8, 13, 2)), Claim::Nothing);

    let a = shelf.done(&run, at(8, 13, 20));
    assert_eq!(a.resumes(), None);
    assert_eq!(a.tally(moment(at(8, 13, 20))).runs, 1);
    assert_eq!(shelf.again(&id, at(8, 14, 0)), Claim::Nothing);
    assert_eq!(shelf.slot(&id, at(8, 14, 0)), Claim::Nothing);
    // Nächste Woche ganz normal, samt neuer Wiederholung.
    let next = started(shelf.slot(&id, at(15, 8, 0)));
    assert!(!next.again);
    let a = shelf.limit(&next, unix(at(15, 9, 0)), at(15, 8, 1));
    assert_eq!(a.resumes(), unix(at(15, 9, 1)));
}

#[test]
fn eine_zweite_grenze_wiederholt_nichts_mehr() {
    let shelf = Shelf::new();
    let (id, _) = shelf.resting();
    let run = started(shelf.again(&id, at(8, 13, 1)));
    let a = shelf.limit(&run, unix(at(8, 18, 0)), at(8, 13, 5));
    assert_eq!(a.resumes(), None);
    assert_eq!(a.runs[0].status, RunStatus::Failed);
    let item = sources::automation(&a, &a.runs[0]).unwrap();
    assert_eq!(item.reason, Reason::Failed);
    assert_eq!(shelf.again(&id, at(8, 18, 1)), Claim::Nothing);
}

#[test]
fn liegt_der_naechste_termin_davor_faellt_die_wiederholung_weg() {
    let shelf = Shelf::new();
    let every_day: Vec<u8> = (0..7).collect();
    let id = shelf.on(draft(on_days(&every_day, 8)), at(7, 12, 0));
    let run = started(shelf.slot(&id, at(8, 8, 0)));
    // Die Wochengrenze endet erst am Donnerstag.
    let a = shelf.limit(&run, unix(at(11, 9, 0)), at(8, 8, 5));
    assert_eq!(a.resumes(), None);
    assert_eq!(a.runs[0].status, RunStatus::Failed);

    // Genau zur selben Minute: Ein Lauf genügt.
    let run = started(shelf.slot(&id, at(9, 8, 0)));
    let a = shelf.limit(&run, unix(at(10, 7, 59)), at(9, 8, 5));
    assert_eq!(a.resumes(), None);

    // Während des langen Laufs wurde der nächste Termin schon fällig.
    let run = started(shelf.slot(&id, at(10, 8, 0)));
    let a = shelf.limit(&run, unix(at(11, 8, 20)), at(11, 8, 10));
    assert_eq!(a.resumes(), None);
}

#[test]
fn ein_faelliger_termin_geht_vor() {
    let shelf = Shelf::new();
    let (id, _) = shelf.resting();
    // Der Rechner war bis zum nächsten Montag aus.
    assert_eq!(shelf.again(&id, at(15, 8, 0)), Claim::Nothing);
    assert_eq!(
        shelf.store().expire(&id, moment(at(15, 8, 0))).unwrap(),
        None
    );
    let run = started(shelf.slot(&id, at(15, 8, 0)));
    assert!(!run.again);
    assert_eq!(shelf.get(&id).resumes(), None);
}

#[test]
fn ohne_bekannte_zeit_geht_es_in_einer_stunde_weiter() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(mondays()), at(7, 12, 0));
    let run = started(shelf.slot(&id, at(8, 8, 0)));
    let a = shelf.limit(&run, None, at(8, 8, 5));
    assert_eq!(a.resumes(), unix(at(8, 9, 5)));
}

#[test]
fn nach_langer_pause_startet_nichts_und_der_mensch_erfaehrt_es() {
    let shelf = Shelf::new();
    let (id, first) = shelf.resting();
    assert_eq!(
        shelf.store().expire(&id, moment(at(9, 1, 1))).unwrap(),
        None
    );
    let late = at(9, 1, 2);
    assert_eq!(shelf.again(&id, late), Claim::Nothing);
    let (a, run) = shelf.store().expire(&id, moment(late)).unwrap().unwrap();
    assert_eq!(a.resumes(), None);
    assert_eq!((&run.id, run.status), (&first.id, RunStatus::Failed));
    let item = sources::automation(&a, &run).unwrap();
    assert!(
        item.detail.contains("nicht mehr wiederholt"),
        "{}",
        item.detail
    );
    assert_eq!(shelf.store().expire(&id, moment(late)).unwrap(), None);
}

#[test]
fn das_eigene_budget_haelt_auch_die_wiederholung_auf() {
    let shelf = Shelf::new();
    let mut tight = draft(mondays());
    tight.limits.monthly_usd = Some(0.5);
    let id = shelf.on(tight, at(7, 12, 0));
    let run = started(shelf.slot(&id, at(8, 8, 0)));
    shelf.limit(&run, unix(at(8, 13, 0)), at(8, 8, 5));
    assert_eq!(shelf.again(&id, at(8, 13, 1)), Claim::Held(Hold::Budget));
    // Der Versuch ist damit nicht verbraucht.
    assert!(shelf.get(&id).resumes().is_some());
}

#[test]
fn absagen_ausschalten_und_anderer_ausloeser_beenden_das_warten() {
    type Stop = fn(&AutomationStore, &str, Moment);
    let stops: [Stop; 3] = [
        |store, id, _| drop(store.skip_again(id).unwrap()),
        |store, id, now| drop(store.set_enabled(id, false, now).unwrap()),
        |store, id, now| drop(store.edit(id, draft(on_days(&[2], 9)), now).unwrap()),
    ];
    for stop in stops {
        let shelf = Shelf::new();
        let (id, _) = shelf.resting();
        stop(&shelf.store(), &id, moment(at(8, 10, 0)));
        let a = shelf.get(&id);
        assert_eq!(a.resumes(), None);
        assert_eq!(a.runs[0].status, RunStatus::Cancelled);
        assert_eq!(shelf.again(&id, at(8, 13, 1)), Claim::Nothing);
    }
}

#[test]
fn andere_worte_gelten_auch_fuer_die_wiederholung() {
    let shelf = Shelf::new();
    let (id, _) = shelf.resting();
    let mut other = draft(mondays());
    other.task = "Fasse dich kurz.".into();
    let now = moment(at(8, 10, 0));
    shelf.store().edit(&id, other, now).unwrap();
    let Claim::Run(a, _) = shelf.again(&id, at(8, 13, 1)) else {
        panic!("kein Lauf");
    };
    assert_eq!(a.draft.task, "Fasse dich kurz.");
}

#[test]
fn waehrend_eines_laufs_und_nach_einem_absturz_startet_nichts_doppelt() {
    let shelf = Shelf::new();
    let (id, _) = shelf.resting();
    let store = shelf.store();
    let trial = started(store.claim_trial(&id, None, moment(at(8, 13, 0))).unwrap());
    assert_eq!(shelf.again(&id, at(8, 13, 1)), Claim::Nothing);
    // Der Probelauf stößt selbst an die Grenze: Davor saß ein Mensch.
    let a = shelf.limit(&trial, unix(at(8, 14, 0)), at(8, 13, 2));
    assert_eq!(a.runs[0].status, RunStatus::Failed);
    assert_eq!(a.resumes(), unix(at(8, 13, 1)));

    started(shelf.again(&id, at(8, 13, 3)));
    // Mittendrin endet die App.
    shelf.store().recover(moment(at(8, 13, 4))).unwrap();
    assert_eq!(shelf.get(&id).runs[0].status, RunStatus::Interrupted);
    assert_eq!(shelf.again(&id, at(8, 13, 5)), Claim::Nothing);
}

// --------------------------------------------------------- Ereignisse

fn tags(seen: Option<&Seen>, tags: &[&str]) -> Batch {
    releases(tags.iter().copied(), seen)
}

fn look(shelf: &Shelf, id: &str, names: &[&str], now: NaiveDateTime) -> Claim {
    let known = shelf.get(id);
    let batch = tags(known.marks.events.as_ref(), names);
    let store = shelf.store();
    store.claim_events(&known, &batch, moment(now)).unwrap()
}

#[test]
fn die_wiederholung_kennt_ihren_anlass_auch_nach_einem_neustart() {
    let shelf = Shelf::new();
    let mut free = draft(Trigger::Release);
    free.limits.runs_per_day = 5;
    let id = shelf.on(free, at(1, 9, 0));
    look(&shelf, &id, &["v1.0.0"], at(1, 9, 0));
    let known = shelf.get(&id);
    let mut batch = tags(known.marks.events.as_ref(), &["v1.0.0", "v1.1.0"]);
    batch.events[0].body = "Neu: Suche. ".repeat(1000);
    let store = shelf.store();
    let run = started(
        store
            .claim_events(&known, &batch, moment(at(1, 9, 5)))
            .unwrap(),
    );
    let first = brief(&known, run.cause, &batch.events);
    store
        .limited(
            &run.id,
            &batch.events,
            unix(at(1, 12, 0)),
            Outcome::default(),
            moment(at(1, 9, 6)),
        )
        .unwrap();

    // Neues wartet so lange, statt an dieselbe Grenze zu stoßen, und geht nicht verloren.
    let all = ["v1.0.0", "v1.1.0", "v1.2.0"];
    assert_eq!(look(&shelf, &id, &all, at(1, 10, 0)), Claim::Nothing);

    let (claim, events) = shelf
        .store()
        .claim_again(&id, moment(at(1, 12, 1)))
        .unwrap();
    let again = started(claim);
    assert_eq!((again.cause, &again.subjects), (run.cause, &run.subjects));
    assert_eq!(brief(&shelf.get(&id), again.cause, &events), first);
    shelf.done(&again, at(1, 12, 10));

    let next = started(look(&shelf, &id, &all, at(1, 12, 15)));
    assert_eq!(next.subjects.len(), 1);
    assert!(next.subjects[0].contains("v1.2.0"));
}

#[test]
fn die_naechste_in_der_kette_wartet_auf_die_wiederholung() {
    let shelf = Shelf::new();
    let (id, first) = shelf.resting();
    let before = finished(&shelf.get(&id), None);
    assert!(before.events.is_empty());
    let run = started(shelf.again(&id, at(8, 13, 1)));
    shelf.done(&run, at(8, 13, 5));
    let batch = finished(&shelf.get(&id), Some(&before.seen));
    assert_eq!(batch.events.len(), 1);
    assert_ne!(first.id, run.id);
}

#[test]
fn eine_sicherung_nimmt_kein_warten_mit() {
    let shelf = Shelf::new();
    let (id, _) = shelf.resting();
    let file = shelf.dir.path().join("automationen.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, portable(&text).unwrap()).unwrap();
    assert_eq!(shelf.get(&id).resumes(), None);
    assert!(shelf.get(&id).draft.project == Path::new("/projekt"));
}

#[test]
fn was_zu_weit_weg_ist_bleibt_gescheitert() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(Trigger::Care), at(1, 9, 0));
    let known = shelf.get(&id);
    let batch = tags(
        Some(&Seen::Releases {
            known: Default::default(),
        }),
        &["v1.0.0"],
    );
    let store = shelf.store();
    let run = started(
        store
            .claim_events(&known, &batch, moment(at(1, 9, 0)))
            .unwrap(),
    );
    let far = at(1, 9, 0) + Duration::days(40);
    let a = shelf.limit(&run, unix(far), at(1, 9, 1));
    assert_eq!(a.resumes(), None);
    assert_eq!(a.runs[0].status, RunStatus::Failed);
}
