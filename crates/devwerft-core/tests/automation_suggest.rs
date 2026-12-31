//! Automationen aus Wiederholungen (ADR-0159): vom Verlauf auf der Platte bis
//! zum Vorschlag. Die Uhr ist gestellt.

use std::path::{Path, PathBuf};

use chrono::{Duration, Local, NaiveDate, NaiveDateTime, TimeZone};
use devwerft_core::attachments::Selection;
use devwerft_core::automation::suggest::{Suggestion, Suggestions, rhythm, similar};
use devwerft_core::automation::{
    Automation, AutomationStore, Draft, Limits, Moment, Monthly, Times, Trigger,
};
use devwerft_core::flow::FlowRequest;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::history::{
    Archive, FlowRecord, FlowStore, HistoryStore, ItemRef, Kind, PRODUCT_RUN, SessionRecord,
};
use devwerft_core::inbox::{self, Reason, State, sources};

const REPORT: &str = "Schreib den Wochenbericht für das Team";

/// Juni 2026. Der 1. ist ein Montag.
fn at(day: i64, hour: u32, minute: u32) -> NaiveDateTime {
    let first = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
    first.and_hms_opt(hour, minute, 0).unwrap() + Duration::days(day - 1)
}

fn unix(local: NaiveDateTime) -> i64 {
    let time = Local.from_local_datetime(&local).earliest();
    time.unwrap().timestamp()
}

fn moment(local: NaiveDateTime) -> Moment {
    Moment::at(unix(local)).unwrap()
}

struct Desk {
    dir: tempfile::TempDir,
    projects: Vec<PathBuf>,
}

impl Desk {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            projects: vec!["/verein".into(), "/laden".into()],
        }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("automation-vorschlaege.json")
    }

    fn archive(&self) -> Archive {
        let dir = self.dir.path();
        Archive::new(dir, &dir.join("verlauf.sqlite"), &dir.join("verlauf.json"))
    }

    fn save(&self, record: &SessionRecord) {
        let store = HistoryStore::new(&self.dir.path().join("history"));
        store.save(record).unwrap();
    }

    fn session(&self, project: &str, when: NaiveDateTime, task: &str) -> SessionRecord {
        let id = format!("s{}", unix(when));
        let mut record = SessionRecord::new(&id, project.into(), HarnessKind::Claude, unix(when));
        record.begin_turn(task, unix(when));
        self.save(&record);
        record
    }

    /// Dreimal montags um kurz nach acht, in leicht anderen Worten.
    fn mondays(&self) {
        self.session(
            "/verein",
            at(1, 8, 10),
            "Erstelle den Wochenbericht fürs Team",
        );
        self.session(
            "/verein",
            at(8, 8, 20),
            "Bitte schreibe kurz den Wochenbericht für das Team!",
        );
        self.session("/verein", at(15, 8, 5), REPORT);
    }

    /// Jedes Mal frisch geöffnet, wie nach einem Neustart.
    fn book(&self) -> Suggestions {
        Suggestions::new(&self.file())
    }

    fn look(&self, now: NaiveDateTime, automations: &[Automation]) -> bool {
        self.book()
            .look(&self.archive(), &self.projects, automations, moment(now))
            .unwrap()
    }

    fn open(&self) -> Option<Suggestion> {
        self.book().open(&self.archive(), &[]).unwrap()
    }

    fn discard(&self, when: NaiveDateTime) {
        let item = ItemRef {
            kind: Kind::Session,
            id: format!("s{}", unix(when)),
        };
        self.archive().discard(&item).unwrap();
    }
}

fn weekly(days: &[u8], hour: u8, minute: u8) -> Trigger {
    Trigger::Schedule(Times {
        days: days.to_vec(),
        hour,
        minute,
    })
}

fn automation(project: &str, task: &str) -> Automation {
    let dir = tempfile::tempdir().unwrap();
    let draft = Draft {
        project: project.into(),
        name: String::new(),
        task: task.into(),
        trigger: weekly(&[0], 8, 0),
        harness: HarnessKind::Claude,
        autonomy: Autonomy::ReadOnly,
        limits: Limits::default(),
    };
    AutomationStore::new(&dir.path().join("a.json"))
        .create(draft, moment(at(1, 8, 0)))
        .unwrap()
}

#[test]
fn a_repeated_order_becomes_one_suggestion() {
    let desk = Desk::new();
    desk.mondays();
    desk.session("/verein", at(9, 14, 0), "Baue eine Seite für den Vorstand");
    desk.session("/verein", at(10, 14, 0), "Baue eine Seite für die Termine");
    desk.session("/verein", at(11, 14, 0), "Baue eine Seite für die Anfahrt");

    assert!(desk.look(at(16, 9, 0), &[]));
    let found = desk.open().unwrap();
    assert_eq!(found.task, REPORT, "im Wortlaut des letzten Mals");
    assert_eq!(found.project, Path::new("/verein"));
    assert_eq!(found.trigger, weekly(&[0], 8, 0));
    assert_eq!((found.days, found.harness), (3, HarnessKind::Claude));
    assert!(
        !desk.look(at(16, 9, 5), &[]),
        "derselbe kommt nicht noch einmal"
    );
    assert_eq!(desk.open().unwrap().id, found.id);
}

#[test]
fn different_orders_lead_to_nothing() {
    let desk = Desk::new();
    for (day, task) in [
        (1, "Baue eine Seite für Kontakt"),
        (2, "Baue eine Seite für Impressum"),
        (3, "Baue eine Seite für Preise"),
        (4, "Behebe den Fehler"),
        (5, "Behebe den Fehler"),
        (6, "Behebe den Fehler"),
        (7, "Mach weiter"),
        (8, "Mach weiter"),
        (9, "Mach weiter"),
        (10, "Arbeite Issue #12 ab"),
        (11, "Arbeite Issue #14 ab"),
        (12, "Arbeite Issue #15 ab"),
    ] {
        desk.session("/verein", at(day, 9, 0), task);
    }
    assert!(!desk.look(at(13, 9, 0), &[]));
    assert_eq!(desk.open(), None);
    assert!(
        !desk.file().exists(),
        "Ohne Vorschlag gibt es nichts zu merken"
    );
}

#[test]
fn three_times_on_two_days_are_no_habit() {
    let desk = Desk::new();
    desk.session("/verein", at(1, 8, 0), REPORT);
    desk.session("/verein", at(1, 12, 0), REPORT);
    desk.session("/verein", at(8, 8, 0), REPORT);
    // In einem anderen Projekt zählt es nicht dazu, außerhalb der Liste gar nicht.
    desk.session("/laden", at(9, 8, 0), REPORT);
    for day in [1, 2, 3] {
        desk.session("/fremd", at(day, 7, 0), REPORT);
    }
    assert!(!desk.look(at(10, 9, 0), &[]));
}

#[test]
fn an_old_habit_does_not_hide_a_new_one() {
    let desk = Desk::new();
    for day in [-60, -59, -58, -57] {
        desk.session("/verein", at(day, 8, 0), REPORT);
    }
    assert!(!desk.look(at(1, 9, 0), &[]));
    for day in [1, 2, 3] {
        desk.session("/verein", at(day, 17, 0), "Räume den Ordner Entwürfe auf");
    }
    assert!(desk.look(at(3, 18, 0), &[]));
    let found = desk.open().unwrap();
    assert_eq!(found.task, "Räume den Ordner Entwürfe auf");
    assert_eq!(found.trigger, weekly(&[0, 1, 2, 3, 4], 17, 0));
}

#[test]
fn at_most_one_a_week_and_declined_ones_stay_away() {
    let desk = Desk::new();
    desk.mondays();
    for day in [13, 14, 15, 16] {
        desk.session(
            "/laden",
            at(day, 18, 0),
            "Prüfe, ob neue Bestellungen offen sind",
        );
    }
    assert!(desk.look(at(16, 19, 0), &[]));
    let first = desk.open().unwrap();
    assert_eq!(first.project, Path::new("/laden"), "die häufigste zuerst");
    assert_eq!(first.trigger, weekly(&[0, 1, 2, 3, 4, 5, 6], 18, 0));

    desk.book().settle("unbekannt").unwrap();
    assert!(desk.open().is_some());
    desk.book().settle(&first.id).unwrap();
    assert_eq!(desk.open(), None);
    assert!(!desk.look(at(22, 19, 0), &[]), "noch keine Woche vorbei");
    assert!(desk.look(at(23, 19, 0), &[]));
    let second = desk.open().unwrap();
    assert_eq!(second.project, Path::new("/verein"));
    desk.book().settle(&second.id).unwrap();

    // Auch in anderen Worten kommt Abgelehntes nicht wieder.
    for day in [22, 29, 36] {
        desk.session(
            "/verein",
            at(day, 8, 0),
            "Erstelle den Wochenbericht für unser Team",
        );
    }
    assert!(!desk.look(at(37, 9, 0), &[]));
}

#[test]
fn what_already_runs_is_not_suggested() {
    let desk = Desk::new();
    desk.mondays();
    let own = [automation(
        "/verein",
        "Erstelle jetzt den Wochenbericht fürs Team",
    )];
    assert!(!desk.look(at(16, 9, 0), &own));
    // In einem anderen Projekt hilft sie nicht.
    assert!(desk.look(at(16, 9, 0), &[automation("/laden", REPORT)]));

    // Wer sie selbst anlegt, hat geantwortet.
    assert_eq!(desk.book().open(&desk.archive(), &own).unwrap(), None);
    assert!(!desk.look(at(17, 9, 0), &own));
    assert_eq!(desk.open(), None);
}

#[test]
fn deleted_history_takes_its_suggestion_along() {
    let desk = Desk::new();
    desk.mondays();
    assert!(desk.look(at(16, 9, 0), &[]));
    let kept = std::fs::read_to_string(desk.file()).unwrap();
    assert!(!kept.contains(REPORT), "Der Wortlaut bleibt im Verlauf");

    desk.discard(at(8, 8, 20));
    assert_eq!(desk.open(), None);
    assert!(!desk.look(at(17, 9, 0), &[]));
    // Es war keine Ablehnung: Kommt der Auftrag wieder, zählt er.
    desk.session("/verein", at(22, 8, 0), REPORT);
    assert!(desk.look(at(24, 9, 0), &[]));
}

#[test]
fn an_unanswered_suggestion_makes_room_after_four_weeks() {
    let desk = Desk::new();
    desk.mondays();
    assert!(desk.look(at(16, 9, 0), &[]));
    for day in [41, 42, 43] {
        desk.session(
            "/laden",
            at(day, 18, 0),
            "Prüfe, ob neue Bestellungen offen sind",
        );
    }
    assert!(!desk.look(at(43, 19, 0), &[]));
    assert!(desk.look(at(45, 9, 0), &[]));
    assert_eq!(desk.open().unwrap().project, Path::new("/laden"));
}

#[test]
fn a_project_taken_off_the_list_loses_its_suggestion() {
    let mut desk = Desk::new();
    desk.mondays();
    assert!(desk.look(at(16, 9, 0), &[]));
    desk.projects.remove(0);
    assert!(!desk.look(at(17, 9, 0), &[]));
    assert_eq!(desk.open(), None);
}

#[test]
fn only_orders_that_stand_alone_count() {
    let desk = Desk::new();
    for day in [1, 2, 3] {
        // Mit Anhang wäre der Auftrag ohne ihn sinnlos.
        let mut record = desk.session(
            "/verein",
            at(day, 8, 0),
            "Trage die Zahlen aus dem Foto ein",
        );
        record.attach(&Selection {
            set: "satz".into(),
            files: vec!["foto.png".into()],
        });
        desk.save(&record);
        // Schritte aus „Mein Produkt“ hat niemand getippt.
        desk.flow(&format!("{PRODUCT_RUN}{day}"), at(day, 9, 0), None);
        // Bei einer Aufgabe aus der Roadmap steht der Auftrag dort.
        desk.flow(&format!("r{day}"), at(day, 10, 0), Some("T1"));
    }
    assert!(!desk.look(at(4, 9, 0), &[]));

    for day in [1, 2, 3] {
        desk.flow(&format!("f{day}"), at(day, 11, 0), None);
    }
    assert!(desk.look(at(4, 9, 0), &[]));
    assert_eq!(
        desk.open().unwrap().task,
        "Aktualisiere alle Abhängigkeiten"
    );
}

impl Desk {
    fn flow(&self, id: &str, when: NaiveDateTime, task: Option<&str>) {
        let goal = "Aktualisiere alle Abhängigkeiten";
        let request: FlowRequest = serde_json::from_value(serde_json::json!({
            "workdir": "/verein", "goal": goal, "task": task,
            "harness": "claude", "autonomy": "careful", "publish": false,
        }))
        .unwrap();
        let record = FlowRecord::new(id, &request, goal, unix(when));
        let store = FlowStore::new(&self.dir.path().join("flows"));
        store.save(&record).unwrap();
    }
}

#[test]
fn wording_may_differ_but_not_the_matter() {
    for (a, b) in [
        (
            "Fasse die Änderungen der Woche zusammen",
            "Fass bitte kurz alle Änderungen dieser Woche zusammen",
        ),
        (
            "Prüfe die Links auf der Startseite",
            "Kannst du mal die Links auf der Startseite prüfen?",
        ),
        (
            "Check the links on the start page",
            "Please review all links on the start page again",
        ),
        (
            "Update the dependencies",
            "Can you update our dependencies?",
        ),
    ] {
        assert!(similar(a, b), "{a} / {b}");
        assert!(similar(b, a), "{b} / {a}");
    }
    for (a, b) in [
        (
            "Füge auf der Startseite einen großen blauen Knopf für Kontakt ein",
            "Füge auf der Startseite einen großen blauen Knopf für Preise ein",
        ),
        (
            "Lösche alte Einträge aus der Liste",
            "Lösche keine alten Einträge aus der Liste",
        ),
        (
            "Schreib den Bericht für Version 2 fertig",
            "Schreib den Bericht für Version 3 fertig",
        ),
        (
            "Baue die Suche",
            "Baue die Suche mit Filtern, Sortierung und Vorschau",
        ),
        ("Fix the bug", "Fix the bug"),
        ("", ""),
    ] {
        assert!(!similar(a, b), "{a} / {b}");
    }
}

#[test]
fn the_schedule_follows_the_habit() {
    let monthly = |day, hour, minute| Trigger::Monthly(Monthly { day, hour, minute });
    for (times, expected) in [
        (
            vec![at(1, 9, 0), at(31, 9, 40), at(61, 9, 20)],
            monthly(1, 9, 15),
        ),
        // Einmal am Dienstag nachgeholt, sonst montags.
        (
            vec![at(1, 8, 0), at(9, 8, 0), at(15, 8, 0)],
            weekly(&[0], 8, 0),
        ),
        (
            vec![at(1, 8, 0), at(2, 8, 0), at(5, 8, 0)],
            weekly(&[0, 1, 2, 3, 4], 8, 0),
        ),
        (
            vec![at(5, 8, 0), at(6, 8, 0), at(7, 23, 59)],
            weekly(&[0, 1, 2, 3, 4, 5, 6], 8, 0),
        ),
    ] {
        assert_eq!(rhythm(&times), Some(expected));
    }
    assert_eq!(rhythm(&[]), None);
}

#[test]
fn the_inbox_shows_it_without_ringing() {
    let desk = Desk::new();
    desk.mondays();
    desk.look(at(16, 9, 0), &[]);
    let item = sources::suggestion(&desk.open().unwrap());
    assert_eq!(
        (item.reason, item.subject.as_str()),
        (Reason::Repeated, REPORT)
    );

    let mut state = State::default();
    assert!(state.settings.repeats, "von Haus aus an");
    state.settings.push.enabled = true;
    state.settings.push.address = "https://ntfy.sh/x".into();
    let now = item.at;
    let view = state.view(vec![item.clone()], now);
    assert_eq!(view.open.len(), 1);
    assert!(state.announce(&view.open, false).is_empty());
    assert!(!state.push_due(&view.open, now + 3600));

    // Abgehakt bleibt er im Posteingang weg, beantwortet wird er bei den Automationen.
    state.dismiss(&item).unwrap();
    assert!(state.view(vec![item.clone()], now + 60).open.is_empty());
    let notice = inbox::notices(&[item], "en");
    assert!(notice[0].body.contains("automation"));
}
