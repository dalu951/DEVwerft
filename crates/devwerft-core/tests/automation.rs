//! Eigene Automationen (ADR-0077): Termine, Ereignisse, Grenzen und eine Woche
//! mit simulierter Uhr. Kein Test wartet wirklich und keiner startet Agenten.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{Duration, NaiveDate, NaiveDateTime};
use devwerft_core::automation::brief::brief;
use devwerft_core::automation::events::{Batch, CiLook, Seen, ci, ci_example, example, poll};
use devwerft_core::automation::work::{Desk, SECRET_SCAN, change, read};
use devwerft_core::automation::{
    Automation, AutomationError, AutomationStore, Cause, CiResult, Claim, Draft, Filter, Hold,
    Limits, Moment, Outcome, Run, RunStatus, Times, Trigger, portable,
};
use devwerft_core::ciwatch::FailedCheck;
use devwerft_core::copies::{Copies, CopySettings, SetupRun};
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, CONFLICT_MARKERS, Check, CheckKind, CheckOutcome, CheckResult,
    Checker, FlowError,
};
use devwerft_core::forge::{
    CiState, Forge, ForgeError, ForgeRepo, ForgeUser, Issue, Landing, Listing, NewPullRequest,
    PrState, PullRequest, RepoComment, Since, Talks,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind, Tokens};

// ---------------------------------------------------------------- Hilfen

fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
    // 1. Juni 2026 ist ein Montag.
    NaiveDate::from_ymd_opt(2026, 6, day)
        .unwrap()
        .and_hms_opt(hour, minute, 0)
        .unwrap()
}

/// Hier gehen Weltuhr und Wanduhr gleich.
fn moment(local: NaiveDateTime) -> Moment {
    Moment {
        unix: local.and_utc().timestamp(),
        local,
    }
}

fn daily(hour: u8, minute: u8) -> Trigger {
    Trigger::Schedule(Times {
        days: (0..7).collect(),
        hour,
        minute,
    })
}

fn issues() -> Trigger {
    Trigger::Issue(Filter::default())
}

fn comments() -> Trigger {
    Trigger::Comment(Filter::default())
}

fn draft(trigger: Trigger) -> Draft {
    Draft {
        project: "/projekt".into(),
        name: "Aufräumen".into(),
        task: "Sieh nach, was liegen geblieben ist.".into(),
        trigger,
        harness: HarnessKind::Claude,
        autonomy: Autonomy::ReadOnly,
        limits: Limits::default(),
    }
}

struct Shelf {
    dir: tempfile::TempDir,
    store: AutomationStore,
}

impl Shelf {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = AutomationStore::new(&dir.path().join("sub/automationen.json"));
        Self { dir, store }
    }

    fn file(&self) -> PathBuf {
        self.dir.path().join("sub/automationen.json")
    }

    /// Angelegt und eingeschaltet.
    fn on(&self, draft: Draft, now: NaiveDateTime) -> String {
        let id = self.store.create(draft, moment(now)).unwrap().id;
        self.store.set_enabled(&id, true, moment(now)).unwrap();
        id
    }

    fn get(&self, id: &str) -> Automation {
        self.store.get(id).unwrap()
    }

    fn finish(&self, run: &Run, now: NaiveDateTime) {
        self.finish_with(run, Outcome::default(), now);
    }

    fn finish_with(&self, run: &Run, outcome: Outcome, now: NaiveDateTime) {
        self.store
            .finish(&run.id, RunStatus::Done, outcome, moment(now))
            .unwrap();
    }

    fn slot(&self, id: &str, now: NaiveDateTime) -> Claim {
        self.store.claim_slot(id, moment(now)).unwrap()
    }

    fn look(&self, id: &str, forge: &Host, now: NaiveDateTime) -> Claim {
        let known = self.get(id);
        let batch = self.batch(&known, forge, now);
        self.store
            .claim_events(&known, &batch, moment(now))
            .unwrap()
    }

    fn batch(&self, known: &Automation, forge: &Host, now: NaiveDateTime) -> Batch {
        poll(
            forge,
            "ich/projekt",
            &known.draft.trigger,
            known.marks.events.as_ref(),
            moment(now).unix,
        )
        .unwrap()
        .unwrap()
    }
}

fn started(claim: Claim) -> Run {
    match claim {
        Claim::Run(_, run) => *run,
        other => panic!("kein Lauf: {other:?}"),
    }
}

/// Ein Git-Dienst im Speicher.
#[derive(Default)]
struct Host {
    issues: RefCell<Vec<Issue>>,
    comments: RefCell<Vec<RepoComment>>,
    offline: Cell<bool>,
    more: Cell<bool>,
}

fn issue(number: u64, title: &str, author: &str) -> Issue {
    Issue {
        number,
        title: title.into(),
        body: String::new(),
        labels: Vec::new(),
        author: author.into(),
        updated_at: String::new(),
        comments: 0,
        is_pull_request: false,
        draft: false,
        html_url: format!("https://example.org/issues/{number}"),
    }
}

fn comment(id: u64, time: NaiveDateTime, body: &str) -> RepoComment {
    RepoComment {
        id,
        on: "#1".into(),
        author: "gast".into(),
        body: body.into(),
        created_at: time.and_utc().to_rfc3339(),
        html_url: String::new(),
    }
}

impl Host {
    fn issue(&self, number: u64) {
        self.issues
            .borrow_mut()
            .push(issue(number, "Suche fehlt", "gast"));
    }

    fn comment(&self, id: u64, time: NaiveDateTime, body: &str) {
        self.comments.borrow_mut().push(comment(id, time, body));
    }

    fn answer<T: Clone>(&self, items: &RefCell<Vec<T>>) -> Result<Listing<T>, ForgeError> {
        if self.offline.get() {
            return Err(ForgeError::Network("offline".into()));
        }
        Ok(Listing {
            items: items.borrow().clone(),
            truncated: self.more.get(),
        })
    }
}

impl Talks for Host {}

impl Landing for Host {}

impl Forge for Host {
    fn current_user(&self) -> Result<ForgeUser, ForgeError> {
        Ok(ForgeUser {
            login: "Ich".into(),
            name: None,
        })
    }
    fn load_repos(&self, _: usize) -> Result<Listing<ForgeRepo>, ForgeError> {
        unreachable!()
    }
    fn load_pull_requests(
        &self,
        _: &str,
        _: PrState,
        _: usize,
    ) -> Result<Listing<PullRequest>, ForgeError> {
        unreachable!()
    }
    fn create_pull_request(&self, _: &str, _: &NewPullRequest) -> Result<PullRequest, ForgeError> {
        unreachable!()
    }
    fn newest_issues(&self, _: &str, _: usize) -> Result<Listing<Issue>, ForgeError> {
        self.answer(&self.issues)
    }
    fn recent_comments(
        &self,
        _: &str,
        _: Since,
        _: usize,
    ) -> Result<Listing<RepoComment>, ForgeError> {
        self.answer(&self.comments)
    }
}

// ---------------------------------------------------------------- Woche

/// Eine Woche in Minutenschritten: jeden Tag um neun und bei jedem neuen Issue.
/// Dazwischen schläft der Rechner zweimal, einmal über mehrere Termine hinweg,
/// und die App startet neu, einmal mitten in einem Lauf.
#[test]
fn eine_woche_ohne_doppelstart_und_mit_hoechstens_einem_nachgeholten_lauf() {
    let shelf = Shelf::new();
    let host = Host::default();
    host.issue(1);
    let begin = at(1, 8, 0);
    let every_day = shelf.on(draft(daily(9, 0)), begin);
    let on_issue = shelf.on(draft(issues()), begin);

    let asleep = |t: NaiveDateTime| {
        // Eine Nacht über den Termin hinweg und später gut zwei Tage.
        (at(2, 23, 0)..at(3, 10, 30)).contains(&t) || (at(4, 20, 0)..at(6, 13, 0)).contains(&t)
    };
    let new_issues: BTreeMap<NaiveDateTime, Vec<u64>> = [
        (at(1, 12, 2), vec![2]),
        (at(2, 9, 0), vec![3, 4]),
        // Beide kommen, während der Rechner schläft.
        (at(5, 7, 0), vec![5]),
        (at(5, 19, 0), vec![6]),
        (at(7, 15, 0), vec![7]),
    ]
    .into();

    let mut store = AutomationStore::new(&shelf.file());
    let mut open: Vec<(Run, NaiveDateTime)> = Vec::new();
    let mut slots: Vec<(NaiveDateTime, NaiveDateTime)> = Vec::new();
    let mut handled: Vec<Vec<String>> = Vec::new();
    let mut crashed = false;
    let mut now = begin;
    while now < at(8, 8, 0) {
        for number in new_issues.get(&now).into_iter().flatten() {
            host.issue(*number);
        }
        now += Duration::minutes(1);
        if asleep(now) {
            continue;
        }
        // Am Sonntag stürzt die App ab, während beide Läufe arbeiten könnten.
        if now >= at(7, 9, 5) && !crashed {
            crashed = true;
            assert_eq!(open.len(), 1, "der Tageslauf arbeitet gerade");
            open.clear();
            store = AutomationStore::new(&shelf.file());
            assert_eq!(store.recover(moment(now)).unwrap().len(), 1);
        }
        open.retain(|(run, until)| {
            let busy = now < *until;
            if !busy {
                shelf.finish(run, now);
            }
            busy
        });
        // Zweimal je Minute, wie ein ungeduldiger Wächter.
        for _ in 0..2 {
            if let Claim::Run(_, run) = store.claim_slot(&every_day, moment(now)).unwrap() {
                slots.push((run.slot.unwrap(), now));
                open.push((*run, now + Duration::minutes(20)));
            }
            if let Claim::Run(_, run) = shelf.look(&on_issue, &host, now) {
                handled.push(run.subjects.clone());
                open.push((*run, now + Duration::minutes(20)));
            }
        }
    }

    // Jeder Termin höchstens einmal. Donnerstag und Freitag fielen in den langen
    // Schlaf, davon bleibt ein nachgeholter Lauf.
    let days: Vec<u32> = slots
        .iter()
        .map(|(slot, _)| chrono::Datelike::day(slot))
        .collect();
    assert_eq!(days, [1, 2, 3, 4, 6, 7]);
    let late: Vec<_> = slots
        .iter()
        .filter(|(slot, ran)| *ran - *slot > Duration::minutes(1))
        .collect();
    assert_eq!(
        late,
        [&(at(3, 9, 0), at(3, 10, 30)), &(at(6, 9, 0), at(6, 13, 0))],
        "je Schlaf ein nachgeholter Lauf"
    );
    // Jedes Issue genau einmal, das alte gar nicht, die verschlafenen zusammen.
    let numbers: Vec<Vec<&str>> = handled
        .iter()
        .map(|run| run.iter().map(|s| s.split(' ').next().unwrap()).collect())
        .collect();
    assert_eq!(
        numbers,
        [vec!["#2"], vec!["#3", "#4"], vec!["#5", "#6"], vec!["#7"]]
    );
    let runs = shelf.get(&every_day).runs;
    assert_eq!(runs.len(), 6);
    assert_eq!(runs[0].status, RunStatus::Interrupted, "nicht wiederholt");
    assert!(runs[1..].iter().all(|r| r.status == RunStatus::Done));
}

// ---------------------------------------------------------------- Termine

#[test]
fn termine_nur_an_den_gewaehlten_tagen() {
    let times = Times {
        days: vec![0, 4],
        hour: 7,
        minute: 45,
    };
    assert_eq!(times.next(at(1, 7, 44)), Some(at(1, 7, 45)));
    assert_eq!(times.next(at(1, 7, 45)), Some(at(5, 7, 45)));
    assert_eq!(times.due(at(1, 7, 0), at(1, 7, 44)), None);
    assert_eq!(times.due(at(1, 7, 0), at(4, 0, 0)), Some(at(1, 7, 45)));
    assert_eq!(times.due(at(1, 7, 45), at(4, 0, 0)), None);
    let never = Times {
        days: vec![],
        ..times
    };
    assert_eq!(never.next(at(1, 0, 0)), None);
}

#[test]
fn die_zeitumstellung_verdoppelt_nichts_und_laesst_nichts_aus() {
    // Im Oktober gibt es 02:30 zweimal, im März gar nicht.
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(2, 30)), at(1, 12, 0));
    let first = started(shelf.slot(&id, at(2, 2, 30)));
    shelf.finish(&first, at(2, 2, 40));
    assert_eq!(shelf.slot(&id, at(2, 2, 0)), Claim::Nothing);
    assert_eq!(shelf.slot(&id, at(2, 2, 30)), Claim::Nothing);
    assert_eq!(shelf.slot(&id, at(3, 1, 59)), Claim::Nothing);
    let run = started(shelf.slot(&id, at(3, 3, 0)));
    assert_eq!(run.slot, Some(at(3, 2, 30)));
}

#[test]
fn reise_nach_westen_startet_nicht_noch_einmal() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(9, 0)), at(1, 8, 0));
    let run = started(shelf.slot(&id, at(1, 9, 0)));
    shelf.finish(&run, at(1, 9, 10));
    // Neun Stunden zurückgestellt: Es wird ein zweites Mal neun Uhr.
    assert_eq!(shelf.slot(&id, at(1, 1, 0)), Claim::Nothing);
    assert_eq!(shelf.slot(&id, at(1, 9, 0)), Claim::Nothing);
    started(shelf.slot(&id, at(2, 9, 0)));
}

#[test]
fn eine_uhr_die_weit_vorging_haelt_die_automation_nicht_auf() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(9, 0)), at(20, 8, 0));
    assert_eq!(shelf.slot(&id, at(1, 12, 0)), Claim::Nothing);
    assert_eq!(shelf.slot(&id, at(1, 12, 1)), Claim::Nothing);
    started(shelf.slot(&id, at(2, 9, 0)));
}

#[test]
fn ausgeschaltet_und_waehrend_eines_laufs_startet_nichts() {
    let shelf = Shelf::new();
    let id = shelf
        .store
        .create(draft(daily(9, 0)), moment(at(1, 8, 0)))
        .unwrap()
        .id;
    assert!(!shelf.get(&id).enabled, "neu heißt ausgeschaltet");
    assert_eq!(shelf.get(&id).next_slot(at(1, 8, 0)), None);
    assert_eq!(shelf.slot(&id, at(5, 9, 0)), Claim::Nothing);
    // Einschalten holt nichts nach.
    shelf
        .store
        .set_enabled(&id, true, moment(at(5, 10, 0)))
        .unwrap();
    assert_eq!(shelf.get(&id).next_slot(at(5, 10, 0)), Some(at(6, 9, 0)));
    assert_eq!(shelf.slot(&id, at(5, 10, 1)), Claim::Nothing);
    let run = started(shelf.slot(&id, at(6, 9, 0)));
    // Der Lauf dauert länger als einen Tag: Der nächste wartet auf sein Ende.
    assert_eq!(shelf.slot(&id, at(7, 9, 0)), Claim::Nothing);
    shelf.finish(&run, at(7, 11, 0));
    started(shelf.slot(&id, at(7, 11, 0)));
}

// ---------------------------------------------------------------- Ereignisse

#[test]
fn der_erste_blick_nimmt_nur_den_stand_auf() {
    let shelf = Shelf::new();
    let host = Host::default();
    host.issue(4);
    host.comment(9, at(1, 7, 0), "alt");
    let now = at(1, 8, 0);
    let on_issue = shelf.on(draft(issues()), now);
    let on_comment = shelf.on(draft(comments()), now);
    for id in [&on_issue, &on_comment] {
        assert_eq!(shelf.look(id, &host, now), Claim::Nothing);
        assert_eq!(shelf.look(id, &host, at(1, 8, 5)), Claim::Nothing);
    }
    host.issue(5);
    host.comment(10, at(1, 8, 10), "neu\nzweite Zeile");
    let run = started(shelf.look(&on_issue, &host, at(1, 8, 11)));
    assert_eq!(run.cause, Cause::Issue);
    assert_eq!(run.subjects, ["#5 Suche fehlt"]);
    let run = started(shelf.look(&on_comment, &host, at(1, 8, 11)));
    assert_eq!(run.subjects, ["#1 neu zweite Zeile"]);
    assert_eq!(shelf.look(&on_comment, &host, at(1, 8, 12)), Claim::Nothing);
}

#[test]
fn bearbeitete_alte_kommentare_zaehlen_nicht() {
    let shelf = Shelf::new();
    let host = Host::default();
    let id = shelf.on(draft(comments()), at(1, 8, 0));
    shelf.look(&id, &host, at(1, 8, 0));
    // Der Dienst liefert nach dem Zeitpunkt der letzten Änderung.
    host.comment(3, at(1, 6, 0), "gerade bearbeitet");
    assert_eq!(shelf.look(&id, &host, at(1, 8, 5)), Claim::Nothing);
}

#[test]
fn bei_vielen_kommentaren_beginnt_der_naechste_blick_beim_letzten() {
    let shelf = Shelf::new();
    let host = Host::default();
    let id = shelf.on(draft(comments()), at(1, 8, 0));
    shelf.look(&id, &host, at(1, 8, 0));
    host.comment(3, at(1, 9, 0), "eins");
    host.more.set(true);
    let batch = shelf.batch(&shelf.get(&id), &host, at(1, 12, 0));
    let Seen::Comments { since, last, .. } = batch.seen else {
        panic!()
    };
    assert_eq!((since, last), (moment(at(1, 9, 0)).unix, 3));
}

#[test]
fn der_filter_sieht_sichtbaren_text_und_den_autor() {
    let shelf = Shelf::new();
    let host = Host::default();
    let start = at(1, 8, 0);
    let filtered = |contains: &str, mine_only| {
        let trigger = Trigger::Issue(Filter {
            contains: contains.into(),
            mine_only,
        });
        let id = shelf.on(draft(trigger), start);
        shelf.look(&id, &host, start);
        id
    };
    let bug = filtered(" BUG ", false);
    let mine = filtered("", true);
    let mut labelled = issue(1, "Absturz", "ich");
    labelled.labels = vec!["bug".into()];
    let mut hidden = issue(2, "Harmlos", "gast");
    hidden.body = "Text <!-- bug --> Ende".into();
    host.issues.borrow_mut().extend([labelled, hidden]);
    for id in [&bug, &mine] {
        let run = started(shelf.look(id, &host, at(1, 8, 5)));
        assert_eq!(run.subjects, ["#1 Absturz"]);
        // Auch was nicht passt, ist jetzt bekannt.
        assert_eq!(shelf.look(id, &host, at(1, 8, 6)), Claim::Nothing);
    }
}

#[test]
fn ist_der_dienst_nicht_erreichbar_geht_nichts_verloren() {
    let shelf = Shelf::new();
    let host = Host::default();
    let id = shelf.on(draft(issues()), at(1, 8, 0));
    shelf.look(&id, &host, at(1, 8, 0));
    host.issue(1);
    host.offline.set(true);
    let known = shelf.get(&id);
    let seen = known.marks.events.as_ref();
    let err = poll(&host, "ich/projekt", &known.draft.trigger, seen, 0).unwrap_err();
    shelf.store.trouble(&id, &err.to_string()).unwrap();
    shelf.store.trouble(&id, &err.to_string()).unwrap();
    assert!(shelf.get(&id).problem.unwrap().contains("Netzwerkfehler"));
    host.offline.set(false);
    started(shelf.look(&id, &host, at(1, 9, 0)));
    assert_eq!(shelf.get(&id).problem, None);
}

#[test]
fn die_meldung_verschwindet_auch_ohne_neues() {
    let shelf = Shelf::new();
    let host = Host::default();
    let id = shelf.on(draft(issues()), at(1, 8, 0));
    shelf.look(&id, &host, at(1, 8, 0));
    shelf.store.trouble(&id, "offline").unwrap();
    assert_eq!(shelf.look(&id, &host, at(1, 8, 5)), Claim::Nothing);
    assert_eq!(shelf.get(&id).problem, None);
}

#[test]
fn ein_veralteter_blick_startet_nichts() {
    let shelf = Shelf::new();
    let host = Host::default();
    let id = shelf.on(draft(issues()), at(1, 8, 0));
    shelf.look(&id, &host, at(1, 8, 0));
    host.issue(1);
    let known = shelf.get(&id);
    let batch = shelf.batch(&known, &host, at(1, 8, 5));
    let claim = |known: &Automation| {
        shelf
            .store
            .claim_events(known, &batch, moment(at(1, 8, 6)))
            .unwrap()
    };
    // Zwei Blicke mit demselben Ausgangspunkt: Nur einer bekommt den Lauf.
    let run = started(claim(&known));
    shelf.finish(&run, at(1, 8, 6));
    assert_eq!(claim(&known), Claim::Nothing);
    // Inzwischen aus- und wieder eingeschaltet.
    let known = shelf.get(&id);
    for on in [false, true] {
        shelf
            .store
            .set_enabled(&id, on, moment(at(1, 9, 0)))
            .unwrap();
        assert_eq!(claim(&known), Claim::Nothing);
    }
}

fn look<'a>(sha: &'a str, committed: i64, state: CiState) -> CiLook<'a> {
    CiLook {
        branch: Some("main"),
        sha,
        committed,
        state,
        url: Some("https://example.org/ci"),
        failures: &[],
    }
}

#[test]
fn ci_laeufe_zaehlen_einmal_je_ergebnis() {
    let next = |seen: &Seen, look: &CiLook<'_>, on| {
        let batch = ci(Some(look), on, Some(seen), 0);
        (batch.events.len(), batch.seen)
    };
    let red = |sha, time| look(sha, time, CiState::Failure);
    let green = |sha, time| look(sha, time, CiState::Success);
    // Beim Einschalten ist die CI schon rot: bekannt.
    let first = ci(Some(&red("a", 50)), CiResult::Any, None, 100);
    assert!(first.events.is_empty());
    let (count, seen) = next(&first.seen, &red("a", 50), CiResult::Any);
    assert_eq!(count, 0);
    // Ein neuer Commit: erst läuft sie, dann ist sie grün.
    let (count, seen) = next(&seen, &look("b", 200, CiState::Pending), CiResult::Any);
    assert_eq!(count, 0);
    let (count, seen) = next(&seen, &green("b", 200), CiResult::Any);
    assert_eq!(count, 1);
    // Ein anderer Branch und zurück zählt nicht noch einmal.
    let (count, seen) = next(&seen, &red("alt", 20), CiResult::Any);
    assert_eq!(count, 0, "alter Commit, dessen CI niemand laufen sah");
    let (count, seen) = next(&seen, &green("b", 200), CiResult::Any);
    assert_eq!(count, 0);
    // Alter Commit, aber sie lief vor unseren Augen.
    let (_, seen) = next(&seen, &look("c", 20, CiState::Pending), CiResult::Any);
    let (count, seen) = next(&seen, &red("c", 20), CiResult::Any);
    assert_eq!(count, 1);
    assert_eq!(next(&seen, &red("d", 300), CiResult::Green).0, 0);
    assert_eq!(next(&seen, &green("d", 300), CiResult::Green).0, 1);
    assert_eq!(next(&seen, &green("d", 300), CiResult::Red).0, 0);
    assert_eq!(next(&seen, &red("d", 300), CiResult::Red).0, 1);
    assert_eq!(
        next(&seen, &look("e", 300, CiState::None), CiResult::Any).0,
        0
    );
    // Der Dienst kennt den Commit nicht.
    assert_eq!(ci(None, CiResult::Any, Some(&seen), 0).seen, seen);
}

#[test]
fn die_liste_gesehener_ci_ergebnisse_waechst_nicht_endlos() {
    let mut seen = ci(None, CiResult::Any, None, 0).seen;
    for n in 0..80 {
        let sha = format!("s{n}");
        seen = ci(
            Some(&look(&sha, 1, CiState::Success)),
            CiResult::Any,
            Some(&seen),
            0,
        )
        .seen;
    }
    let Seen::Ci { done, .. } = seen else {
        panic!()
    };
    assert_eq!(done.len(), 50);
    assert_eq!(done[49], "s79:green");
}

#[test]
fn der_probelauf_bekommt_das_juengste_passende_beispiel() {
    let host = Host::default();
    let find = |trigger: &Trigger| example(&host, "ich/projekt", trigger, 0).unwrap();
    assert_eq!(find(&issues()), None);
    host.issue(8);
    host.issue(9);
    host.issue(3);
    assert_eq!(find(&issues()).unwrap().title, "#9 Suche fehlt");
    host.comment(1, at(1, 1, 0), "eins");
    host.comment(2, at(1, 2, 0), "zwei");
    let only_one = Trigger::Comment(Filter {
        contains: "eins".into(),
        mine_only: false,
    });
    assert_eq!(find(&only_one).unwrap().title, "#1 eins");
    assert_eq!(find(&daily(9, 0)), None);
    assert!(ci_example(&look("abcdefghi", 0, CiState::Pending)).is_none());
    let event = ci_example(&look("abcdefghi", 0, CiState::Failure)).unwrap();
    assert_eq!(event.title, "CI failed: abcdefg (main)");
}

// ---------------------------------------------------------------- Grenzen

#[test]
fn die_tagesgrenze_verschiebt_statt_zu_verlieren() {
    let shelf = Shelf::new();
    let host = Host::default();
    let mut limited = draft(issues());
    limited.limits.runs_per_day = 1;
    let id = shelf.on(limited, at(1, 8, 0));
    shelf.look(&id, &host, at(1, 8, 0));
    host.issue(1);
    let run = started(shelf.look(&id, &host, at(1, 9, 0)));
    shelf.finish(&run, at(1, 9, 5));
    host.issue(2);
    host.issue(3);
    assert_eq!(
        shelf.look(&id, &host, at(1, 10, 0)),
        Claim::Held(Hold::RunsPerDay)
    );
    let held = shelf.get(&id);
    assert_eq!(held.hold(moment(at(1, 10, 0))), Some(Hold::RunsPerDay));
    assert_eq!(held.hold(moment(at(2, 0, 0))), None);
    let run = started(shelf.look(&id, &host, at(2, 0, 1)));
    assert_eq!(run.subjects.len(), 2);
}

#[test]
fn das_eigene_budget_gilt_je_monat_und_auch_fuer_probelaeufe() {
    let shelf = Shelf::new();
    let mut limited = draft(daily(9, 0));
    limited.limits = Limits {
        monthly_usd: Some(1.0),
        monthly_tokens: Some(100),
        ..Limits::default()
    };
    let id = shelf.on(limited, at(1, 8, 0));
    let spend = |usd, input| Outcome {
        cost_usd: usd,
        tokens: Some(Tokens { input, output: 0 }),
        ..Outcome::default()
    };
    let run = started(shelf.slot(&id, at(1, 9, 0)));
    shelf.finish_with(&run, spend(Some(0.6), 10), at(1, 9, 5));
    let trial = started(
        shelf
            .store
            .claim_trial(&id, None, moment(at(1, 10, 0)))
            .unwrap(),
    );
    shelf.finish_with(&trial, spend(Some(0.6), 10), at(1, 10, 5));
    let tally = shelf.get(&id).tally(moment(at(1, 11, 0)));
    assert_eq!((tally.runs, tally.tokens), (1, 20), "Probelauf zählt extra");
    assert_eq!(shelf.slot(&id, at(2, 9, 0)), Claim::Held(Hold::Budget));
    let trial = shelf.store.claim_trial(&id, None, moment(at(2, 9, 0)));
    assert_eq!(trial.unwrap(), Claim::Held(Hold::Budget));
    // Im neuen Monat genau ein Lauf, nicht einer je verpasstem Tag.
    let july = NaiveDate::from_ymd_opt(2026, 7, 1)
        .unwrap()
        .and_hms_opt(0, 1, 0)
        .unwrap();
    let run = started(shelf.slot(&id, july));
    assert_eq!(run.slot, Some(at(30, 9, 0)));
    // Ohne Kosten zählen die Tokens.
    shelf.finish_with(&run, spend(None, 100), july);
    assert_eq!(shelf.get(&id).hold(moment(july)), Some(Hold::Budget));
}

#[test]
fn ein_probelauf_verbraucht_keinen_termin_und_kein_ereignis() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(9, 0)), at(1, 8, 0));
    let trial = |now| shelf.store.claim_trial(&id, None, moment(now));
    let run = started(trial(at(1, 8, 59)).unwrap());
    assert_eq!(run.cause, Cause::Trial);
    assert_eq!(trial(at(1, 9, 0)), Err(AutomationError::Busy));
    assert_eq!(shelf.slot(&id, at(1, 9, 0)), Claim::Nothing);
    shelf.finish(&run, at(1, 9, 10));
    started(shelf.slot(&id, at(1, 9, 10)));
}

// ---------------------------------------------------------------- Verwaltung

#[test]
fn unsinnige_angaben_werden_abgelehnt() {
    let shelf = Shelf::new();
    let refused = |change: &dyn Fn(&mut Draft)| {
        let mut d = draft(daily(9, 0));
        change(&mut d);
        matches!(
            shelf.store.create(d, moment(at(1, 8, 0))),
            Err(AutomationError::Invalid(_))
        )
    };
    let times = |days: Vec<u8>, hour, minute| Trigger::Schedule(Times { days, hour, minute });
    assert!(refused(&|d| d.task = "  ".into()));
    assert!(refused(&|d| d.task = "x".repeat(8001)));
    assert!(refused(&|d| d.trigger = times(vec![], 9, 0)));
    assert!(refused(&|d| d.trigger = times(vec![7], 9, 0)));
    assert!(refused(&|d| d.trigger = times(vec![1], 24, 0)));
    assert!(refused(&|d| d.trigger = times(vec![1], 9, 60)));
    for wrap in [Trigger::Issue, Trigger::Merged] {
        assert!(refused(&|d| d.trigger = wrap(Filter {
            contains: "x".repeat(101),
            mine_only: false
        })));
    }
    assert!(refused(&|d| d.limits.runs_per_day = 0));
    assert!(refused(&|d| d.limits.monthly_usd = Some(0.0)));
    assert!(refused(&|d| d.limits.monthly_usd = Some(f64::NAN)));
    assert!(refused(&|d| d.limits.monthly_tokens = Some(0)));
    assert!(shelf.store.list().unwrap().is_empty());
}

/// Kimi Code kann jetzt nur lesen (ADR-0082). Ob es ohne Aufsicht starten darf,
/// hängt an der Anmeldung und entscheidet sich vor jedem Lauf (ADR-0081).
#[test]
fn kimi_code_steht_zur_wahl() {
    let shelf = Shelf::new();
    let mut kimi = draft(daily(9, 0));
    kimi.harness = HarnessKind::Kimi;
    assert!(shelf.store.create(kimi, moment(at(1, 8, 0))).is_ok());
}

#[test]
fn fremde_texte_bekommen_nie_freie_hand() {
    let shelf = Shelf::new();
    let mut free = draft(daily(9, 0));
    free.autonomy = Autonomy::Autonomous;
    let id = shelf
        .store
        .create(free.clone(), moment(at(1, 8, 0)))
        .unwrap()
        .id;
    for trigger in [issues(), comments(), Trigger::Ci { on: CiResult::Red }] {
        free.trigger = trigger;
        let now = moment(at(1, 8, 0));
        assert!(shelf.store.create(free.clone(), now).is_err());
        // Auch nicht über den Umweg einer Änderung.
        assert!(shelf.store.edit(&id, free.clone(), now).is_err());
    }
}

#[test]
fn aendern_loeschen_und_unbekanntes() {
    let shelf = Shelf::new();
    let host = Host::default();
    host.issue(1);
    let id = shelf.on(draft(issues()), at(1, 8, 0));
    let second = shelf.on(draft(issues()), at(1, 8, 0));
    assert_ne!(id, second, "gleichzeitig angelegt, trotzdem verschieden");
    shelf.look(&id, &host, at(1, 8, 0));
    let edit = |d: Draft| shelf.store.edit(&id, d, moment(at(1, 9, 0)));

    // Ein neuer Name lässt den Stand in Ruhe, das Projekt bleibt immer.
    let mut renamed = draft(issues());
    renamed.name = String::new();
    renamed.project = "/anderswo".into();
    let edited = edit(renamed).unwrap();
    assert_eq!(edited.draft.name, "Sieh nach, was liegen geblieben ist.");
    assert_eq!(edited.draft.project, Path::new("/projekt"));
    assert!(edited.marks.events.is_some());
    // Ein anderer Auslöser fängt von vorn an.
    let edited = edit(draft(daily(8, 0))).unwrap();
    assert!(edited.enabled && edited.marks.events.is_none());
    assert_eq!(shelf.slot(&id, at(1, 9, 1)), Claim::Nothing);

    let run = started(shelf.slot(&id, at(2, 8, 0)));
    assert_eq!(edit(draft(issues())).unwrap_err(), AutomationError::Busy);
    assert_eq!(shelf.store.remove(&id), Err(AutomationError::Busy));
    shelf.finish(&run, at(2, 8, 1));
    shelf.store.remove(&id).unwrap();
    for gone in [id.as_str(), "gibt-es-nicht"] {
        assert_eq!(shelf.store.get(gone), Err(AutomationError::Unknown));
        assert_eq!(shelf.store.remove(gone), Err(AutomationError::Unknown));
    }
    assert_eq!(shelf.store.list().unwrap().len(), 1);
}

#[test]
fn eine_kaputte_datei_liegt_beiseite_und_nichts_laeuft_los() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(9, 0)), at(1, 8, 0));
    std::fs::write(shelf.file(), "{kaputt").unwrap();
    let now = moment(at(2, 9, 0));
    assert!(shelf.store.list().unwrap().is_empty());
    assert!(shelf.store.claim_slot(&id, now).is_err());
    assert!(shelf.store.recover(now).unwrap().is_empty());
    shelf.store.create(draft(daily(9, 0)), now).unwrap();
    assert_eq!(shelf.store.list().unwrap().len(), 1);
    let kept = devwerft_core::damaged::list(&[shelf.file().parent().unwrap().into()]);
    assert_eq!(std::fs::read_to_string(&kept[0].copy).unwrap(), "{kaputt");
}

#[test]
fn alte_laeufe_verschwinden_irgendwann() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(9, 0)), at(1, 8, 0));
    for _ in 0..35 {
        let now = moment(at(1, 8, 0));
        let run = started(shelf.store.claim_trial(&id, None, now).unwrap());
        shelf.finish(&run, at(1, 8, 0));
    }
    let runs = shelf.get(&id).runs;
    assert_eq!(runs.len(), 30);
    assert_eq!(runs[0].id, format!("{id}-35"));
    assert!(shelf.store.recover(moment(at(1, 9, 0))).unwrap().is_empty());
}

#[test]
fn die_sicherung_enthaelt_keine_berichte_und_nichts_eingeschaltetes() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(9, 0)), at(1, 8, 0));
    let run = started(shelf.slot(&id, at(1, 9, 0)));
    let secret = Outcome {
        report: "vertraulich".into(),
        ..Outcome::default()
    };
    shelf.finish_with(&run, secret, at(1, 9, 5));
    let text = portable(&std::fs::read_to_string(shelf.file()).unwrap()).unwrap();
    assert!(!text.contains("vertraulich"));
    std::fs::write(shelf.file(), text).unwrap();
    let back = shelf.get(&id);
    assert!(!back.enabled && back.runs.is_empty());
    assert_eq!(back.draft, shelf.get(&id).draft);
    assert_eq!(portable("{kaputt"), None);
}

// ---------------------------------------------------------------- Auftrag

#[test]
fn der_auftrag_nennt_worte_grenzen_und_ereignisse() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(daily(9, 0)), at(1, 8, 0));
    let mut a = shelf.get(&id);
    let text = brief(&a, Cause::Schedule, &[]);
    assert!(text.contains("<job>\nSieh nach, was liegen geblieben ist.\n</job>"));
    assert!(text.contains("You may only read"));
    assert!(!text.contains("untrusted-data"));
    a.draft.autonomy = Autonomy::Careful;
    let text = brief(&a, Cause::Schedule, &[]);
    assert!(text.contains("Do not commit, push, merge"));
    let text = brief(&a, Cause::Trial, &[]);
    assert!(text.contains("rehearsal") && !text.contains("separate copy"));

    let host = Host::default();
    for number in 1..=60 {
        host.issue(number);
        host.issues.borrow_mut().last_mut().unwrap().body = "lang ".repeat(1000);
    }
    let start = Seen::Issues { last: 0 };
    let batch = poll(&host, "a/b", &issues(), Some(&start), 0)
        .unwrap()
        .unwrap();
    let text = brief(&a, Cause::Issue, &batch.events);
    assert!(text.contains("New issues since the last run"));
    assert!(text.contains("#50 Suche fehlt") && !text.contains("#51 Suche fehlt"));
    assert!(text.contains("10 more are not listed"));
    assert!(text.chars().count() < 40_000, "{}", text.chars().count());
    let red = FailedCheck {
        name: "Tests".into(),
        excerpt: Some("assertion failed".into()),
        ..FailedCheck::default()
    };
    let failures = [red];
    let event = ci_example(&CiLook {
        failures: &failures,
        ..look("abc", 0, CiState::Failure)
    });
    let text = brief(&a, Cause::Ci, &[event.unwrap()]);
    assert!(text.contains("Failed check: Tests\nassertion failed"));
}

// ---------------------------------------------------------------- Ausführung

type Step = Box<dyn FnMut(&Path) -> Result<AgentReply, FlowError>>;

/// Arbeitet vorbereitete Schritte ab.
struct Script {
    dir: PathBuf,
    steps: Vec<Step>,
    prompts: Vec<(String, bool)>,
}

impl Script {
    fn new(dir: &Path, steps: Vec<Step>) -> Self {
        Self {
            dir: dir.into(),
            steps,
            prompts: Vec::new(),
        }
    }
}

impl Agent for Script {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.prompts.push((step.prompt.clone(), step.read_only));
        self.steps.remove(0)(&self.dir)
    }
}

fn says(text: &str) -> Result<AgentReply, FlowError> {
    Ok(AgentReply {
        success: true,
        summary: text.into(),
    })
}

fn writes(file: &'static str, content: &'static str, report: &'static str) -> Step {
    Box::new(move |dir| {
        std::fs::write(dir.join(file), content).unwrap();
        says(report)
    })
}

/// Rot, solange `ROT` in `a.txt` steht.
struct Inspector {
    root: PathBuf,
    program: &'static str,
    gate: Option<CheckOutcome>,
    ran: Cell<usize>,
}

impl Inspector {
    fn new(root: &Path) -> Self {
        Self {
            root: root.into(),
            program: "cargo",
            gate: None,
            ran: Cell::new(0),
        }
    }
}

impl Checker for Inspector {
    fn checks(&self) -> Vec<Check> {
        vec![Check {
            name: "Tests".into(),
            kind: CheckKind::Test,
            dir: self.root.clone(),
            program: self.program.into(),
            args: Vec::new(),
        }]
    }
    fn run(&self, check: &Check) -> CheckResult {
        self.ran.set(self.ran.get() + 1);
        let text = std::fs::read_to_string(self.root.join("a.txt")).unwrap_or_default();
        CheckResult {
            name: check.name.clone(),
            outcome: if text.contains("ROT") {
                CheckOutcome::Failed
            } else {
                CheckOutcome::Passed
            },
            output: "Zeile 1 ist rot".into(),
            count: None,
        }
    }
    fn gate(&self) -> Result<Option<CheckResult>, FlowError> {
        Ok(self.gate.map(|outcome| CheckResult {
            name: "Neue Pakete".into(),
            outcome,
            output: "zu neu".into(),
            count: None,
        }))
    }
}

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.org"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

struct Project {
    dir: tempfile::TempDir,
    repo: Repo,
    copies: Copies,
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("projekt");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a.txt"), "eins\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-qm", "start"]);
        let repo = Repo::open(&root).unwrap();
        let copies = Copies::new(
            dir.path().join("config/arbeitskopien.json"),
            dir.path().join("home"),
            dir.path().join("kopien"),
        );
        Self { dir, repo, copies }
    }

    fn desk(&self) -> Desk<'_> {
        self.desk_for(Cause::Schedule)
    }

    fn desk_for(&self, cause: Cause) -> Desk<'_> {
        Desk::open(
            &self.copies,
            &self.repo,
            "Täglich aufräumen",
            "claude",
            cause,
            None,
        )
        .unwrap()
    }

    /// Geheimdatei und Einrichtung, wie sie für parallele Agenten eingestellt sind.
    fn equip(&self, setup: &str) {
        std::fs::write(self.dir.path().join("projekt/.env"), "KEY=geheim\n").unwrap();
        let settings = CopySettings {
            setup: setup.into(),
            carry: vec![".env".into()],
            place: None,
        };
        self.copies.save(&self.repo, &settings).unwrap();
    }

    fn copies(&self) -> usize {
        self.repo.worktrees().unwrap().len()
    }
}

fn outcomes(outcome: &Outcome) -> Vec<(&str, CheckOutcome)> {
    outcome
        .checks
        .iter()
        .map(|c| (c.name.as_str(), c.outcome))
        .collect()
}

#[test]
fn nur_lesen_liefert_den_bericht() {
    let cancel = AtomicBool::new(false);
    let dir = tempfile::tempdir().unwrap();
    let mut agent = Script::new(dir.path(), vec![Box::new(|_| says(" Alles gut. "))]);
    let done = read(&mut agent, "Auftrag".into(), &cancel).unwrap();
    assert_eq!(done.report, "Alles gut.");
    assert!(agent.prompts[0].1, "nur lesend gestartet");

    let failing = |summary: &'static str| -> Vec<Step> {
        vec![Box::new(move |_| {
            Ok(AgentReply {
                success: false,
                summary: summary.into(),
            })
        })]
    };
    for (summary, expected) in [("", "Der Agent hat abgebrochen."), ("Limit", "Limit")] {
        let mut agent = Script::new(dir.path(), failing(summary));
        let err = read(&mut agent, "x".into(), &cancel).unwrap_err();
        assert_eq!(err.to_string(), expected);
    }
    let mut long = Script::new(dir.path(), vec![Box::new(|_| says(&"ä".repeat(30_000)))]);
    let done = read(&mut long, "x".into(), &cancel).unwrap();
    assert_eq!(done.report.chars().count(), 20_001);
    cancel.store(true, Ordering::Relaxed);
    let mut never = Script::new(dir.path(), Vec::new());
    assert_eq!(
        read(&mut never, "x".into(), &cancel).unwrap_err(),
        FlowError::Cancelled
    );
}

#[test]
fn aenderungen_bleiben_in_der_arbeitskopie_und_werden_geprueft() {
    let project = Project::new();
    let mut desk = project.desk();
    std::fs::write(desk.path.join("einrichtung.json"), "{}").unwrap();
    desk.settle().unwrap();
    let checker = Inspector::new(&desk.path);
    let mut agent = Script::new(
        &desk.path,
        vec![
            writes("a.txt", "ROT\n", "Erster Bericht"),
            writes("a.txt", "zwei\n", "Zweiter Bericht"),
        ],
    );
    let cancel = AtomicBool::new(false);
    let done = change(
        &mut agent,
        "Auftrag".into(),
        Cause::Schedule,
        &desk,
        &checker,
        &cancel,
    )
    .unwrap();
    assert_eq!(done.report, "Zweiter Bericht");
    assert_eq!(done.files, ["a.txt"], "ohne die Einrichtung");
    assert_eq!(
        outcomes(&done),
        [
            (SECRET_SCAN, CheckOutcome::Passed),
            ("Tests", CheckOutcome::Passed)
        ]
    );
    assert!(agent.prompts[1].0.contains("Zeile 1 ist rot"));
    let (name, files) = desk.close();
    assert_eq!(name.as_deref(), Some("taeglich-aufraeumen"));
    assert_eq!(files, ["a.txt"]);
    assert_eq!(project.copies(), 1);
    let original = project.dir.path().join("projekt/a.txt");
    let text = std::fs::read_to_string(original).unwrap();
    assert_eq!(
        text.trim_end(),
        "eins",
        "der Projektordner bleibt unberührt"
    );
}

#[test]
fn ohne_aenderung_bleibt_keine_arbeitskopie() {
    let project = Project::new();
    let desk = project.desk();
    let checker = Inspector::new(&desk.path);
    let mut agent = Script::new(&desk.path, vec![Box::new(|_| says("Nichts zu tun"))]);
    let cancel = AtomicBool::new(false);
    let done = change(
        &mut agent,
        "x".into(),
        Cause::Schedule,
        &desk,
        &checker,
        &cancel,
    )
    .unwrap();
    assert!(done.files.is_empty() && done.checks.is_empty());
    assert_eq!(checker.ran.get(), 0);
    assert_eq!(desk.close(), (None, Vec::new()));
    assert_eq!(project.copies(), 0);
}

#[test]
fn zugangsdaten_fallen_auch_in_eigenen_commits_des_agenten_auf() {
    let project = Project::new();
    let desk = project.desk();
    let checker = Inspector::new(&desk.path);
    let mut agent = Script::new(
        &desk.path,
        vec![
            Box::new(|dir| {
                // Zusammengesetzt, damit die Suche nicht hier anschlägt.
                let key = format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
                std::fs::write(dir.join("k.txt"), format!("token = \"{key}\"\n")).unwrap();
                git(dir, &["add", "."]);
                git(dir, &["commit", "-qm", "schon gesichert"]);
                says("Fertig")
            }),
            Box::new(|_| Err(FlowError::Budget("Budget leer".into()))),
        ],
    );
    let cancel = AtomicBool::new(false);
    let done = change(
        &mut agent,
        "x".into(),
        Cause::Schedule,
        &desk,
        &checker,
        &cancel,
    )
    .unwrap();
    assert_eq!(done.files, ["k.txt"]);
    assert_eq!(outcomes(&done)[0], (SECRET_SCAN, CheckOutcome::Failed));
    assert!(agent.prompts[1].0.contains("k.txt:1"));
    assert_eq!(done.report, "Fertig\n\nBudget leer");
}

#[test]
fn stehen_gebliebene_konfliktzeichen_gehen_an_den_agenten_zurueck() {
    let project = Project::new();
    let desk = project.desk();
    let checker = Inspector::new(&desk.path);
    let mut agent = Script::new(
        &desk.path,
        vec![
            writes(
                "k.txt",
                "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n",
                "Fertig",
            ),
            writes("k.txt", "a und b\n", "Aufgeräumt"),
        ],
    );
    let cancel = AtomicBool::new(false);
    let done = change(
        &mut agent,
        "x".into(),
        Cause::Schedule,
        &desk,
        &checker,
        &cancel,
    )
    .unwrap();
    assert!(agent.prompts[1].0.contains("k.txt:1"));
    assert_eq!(done.report, "Aufgeräumt");
    assert!(
        !outcomes(&done)
            .iter()
            .any(|(name, _)| *name == CONFLICT_MARKERS)
    );
}

#[test]
fn nach_fremden_texten_startet_kein_code_aus_dem_projekt() {
    let project = Project::new();
    for cause in [Cause::Issue, Cause::Comment, Cause::Ci, Cause::After] {
        let desk = project.desk();
        let checker = Inspector::new(&desk.path);
        let mut agent = Script::new(&desk.path, vec![writes("a.txt", "ROT\n", "Bericht")]);
        let cancel = AtomicBool::new(false);
        let done = change(&mut agent, "x".into(), cause, &desk, &checker, &cancel).unwrap();
        assert_eq!(checker.ran.get(), 0, "{cause:?}");
        assert_eq!(
            outcomes(&done),
            [
                (SECRET_SCAN, CheckOutcome::Passed),
                ("Tests", CheckOutcome::Unavailable)
            ]
        );
        assert!(done.checks[1].why.as_deref().unwrap().contains("Fremde"));
    }
}

#[test]
fn ohne_pakete_ist_die_pruefung_nicht_moeglich_statt_rot() {
    let project = Project::new();
    let desk = project.desk();
    let cancel = AtomicBool::new(false);
    let work = |checker: &Inspector, steps| {
        let mut agent = Script::new(&desk.path, steps);
        change(
            &mut agent,
            "x".into(),
            Cause::Schedule,
            &desk,
            checker,
            &cancel,
        )
    };
    let mut checker = Inspector::new(&desk.path);
    checker.program = "npm";
    let done = work(&checker, vec![writes("a.txt", "zwei\n", "ok")]).unwrap();
    assert_eq!(outcomes(&done)[1], ("Tests", CheckOutcome::Unavailable));
    std::fs::create_dir(desk.path.join("node_modules")).unwrap();
    let done = work(&checker, vec![writes("a.txt", "drei\n", "ok")]).unwrap();
    assert_eq!(outcomes(&done)[1], ("Tests", CheckOutcome::Passed));

    // Ein aufgehaltenes Paket: Keine Prüfung führt seinen Code aus.
    let mut checker = Inspector::new(&desk.path);
    checker.gate = Some(CheckOutcome::Failed);
    let steps = vec![
        writes("a.txt", "vier\n", "ok"),
        writes("a.txt", "fünf\n", "ok"),
    ];
    let done = work(&checker, steps).unwrap();
    assert_eq!(outcomes(&done)[1], ("Neue Pakete", CheckOutcome::Failed));
    assert_eq!(checker.ran.get(), 0);
}

#[test]
fn an_der_nutzungsgrenze_endet_der_lauf_ohne_neuen_versuch() {
    let project = Project::new();
    let desk = project.desk();
    let full = Box::new(|_: &Path| {
        Err(FlowError::Limit {
            message: "You've hit your limit".into(),
            until: Some(900),
        })
    });
    // Ein zweiter Versuch fände keinen Schritt mehr und bräche den Test ab.
    let mut agent = Script::new(&desk.path, vec![full]);
    let checker = Inspector::new(&desk.path);
    let result = change(
        &mut agent,
        "Mach".into(),
        Cause::Schedule,
        &desk,
        &checker,
        &AtomicBool::new(false),
    );
    assert!(matches!(
        result,
        Err(FlowError::Limit {
            until: Some(900),
            ..
        })
    ));
    assert_eq!((agent.prompts.len(), checker.ran.get()), (1, 0));
    assert_eq!(desk.close(), (None, Vec::new()));
}

#[test]
fn anhalten_wirkt_auch_beim_nachbessern() {
    let project = Project::new();
    let desk = project.desk();
    let checker = Inspector::new(&desk.path);
    let cancel = AtomicBool::new(false);
    let mut agent = Script::new(
        &desk.path,
        vec![
            writes("a.txt", "ROT\n", "Bericht"),
            Box::new(|_| Err(FlowError::Cancelled)),
        ],
    );
    let err = change(
        &mut agent,
        "x".into(),
        Cause::Schedule,
        &desk,
        &checker,
        &cancel,
    )
    .unwrap_err();
    assert_eq!(err, FlowError::Cancelled);
    // Was schon geändert wurde, geht nicht verloren.
    assert_eq!(desk.close().1, ["a.txt"]);
}

#[test]
fn eine_untergeschobene_automation_laesst_sich_nicht_einschalten() {
    let shelf = Shelf::new();
    let id = shelf.on(draft(issues()), at(1, 8, 0));
    let now = moment(at(1, 8, 0));
    shelf.store.set_enabled(&id, false, now).unwrap();
    let text = std::fs::read_to_string(shelf.file()).unwrap();
    std::fs::write(shelf.file(), text.replace("read-only", "autonomous")).unwrap();
    assert!(shelf.store.set_enabled(&id, true, now).is_err());
    assert!(!shelf.get(&id).enabled);
}

fn set_up(desk: &Desk<'_>) -> Result<(), FlowError> {
    desk.set_up(&SetupRun {
        limit: std::time::Duration::from_secs(60),
        cancel: &AtomicBool::new(false),
    })
}

#[test]
fn nach_zeitplan_ist_die_kopie_ausgestattet_und_die_geheimdatei_keine_aenderung() {
    let project = Project::new();
    project.equip("git init -q eingerichtet");
    let mut desk = project.desk();
    set_up(&desk).unwrap();
    desk.settle().unwrap();
    assert!(desk.path.join("eingerichtet/.git").exists());
    assert!(desk.path.join(".env").exists());
    let port = desk.port().unwrap().to_string();
    let told = desk.brief("Auftrag".into());
    assert!(told.starts_with("Auftrag\n\n") && told.contains(&port) && told.contains(".env"));
    let (kept, files) = desk.close();
    assert_eq!((kept, files), (None, vec![]));
    assert_eq!(project.copies(), 0);
}

#[test]
fn nach_ereignissen_kommt_keine_geheimdatei_mit_und_nichts_wird_eingerichtet() {
    let project = Project::new();
    project.equip("git init -q eingerichtet");
    for cause in [Cause::Issue, Cause::Comment, Cause::Ci, Cause::After] {
        let desk = project.desk_for(cause);
        set_up(&desk).unwrap();
        assert!(!desk.path.join(".env").exists());
        assert!(!desk.path.join("eingerichtet").exists());
        assert!(desk.port().is_some());
        assert_eq!(desk.close().0, None);
    }
}

#[test]
fn gescheiterte_einrichtung_beendet_den_lauf_mit_grund() {
    let project = Project::new();
    project.equip("git gibt-es-nicht");
    let mut desk = project.desk();
    let err = set_up(&desk).unwrap_err().to_string();
    assert!(
        err.contains("gescheitert: git gibt-es-nicht"),
        "Grund fehlt: {err}"
    );
    desk.settle().unwrap();
    assert_eq!(desk.close().0, None);
    assert_eq!(project.copies(), 0);
}

/// Auch nach einem Ereignis: Dafür läuft kein Code aus der Kopie.
#[test]
fn entfernte_tests_fallen_auf() {
    const TEST: &str = "test('summe', () => {\n  assert.equal(1 + 1, 2);\n});\n";
    let project = Project::new();
    let root = project.dir.path().join("projekt");
    std::fs::write(root.join("a.test.js"), TEST).unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "test"]);
    let desk = project.desk_for(Cause::Issue);
    let mut agent = Script {
        dir: desk.path.clone(),
        steps: vec![
            writes("a.test.js", "// weg\n", "aufgeräumt"),
            writes("a.txt", "neu\n", "bleibt weg"),
        ],
        prompts: Vec::new(),
    };
    let checker = Inspector::new(&desk.path);
    let cancel = AtomicBool::new(false);
    let done = change(
        &mut agent,
        "räum auf".into(),
        Cause::Issue,
        &desk,
        &checker,
        &cancel,
    )
    .unwrap();
    assert!(agent.prompts[1].0.contains("- removed: summe (a.test.js)"));
    assert!(outcomes(&done).contains(&("Weniger Tests als vorher", CheckOutcome::Failed)));
    assert_eq!(checker.ran.get(), 0);
}
