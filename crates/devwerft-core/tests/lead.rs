//! Die Projektleitung (ADR-0110): wer wann starten darf, wem welche Datei
//! gehört, was die Leitung antwortet und zehn Threads mit echtem Git zugleich.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use devwerft_core::automation::Cause;
use devwerft_core::automation::work::Desk;
use devwerft_core::copies::Copies;
use devwerft_core::flow::{
    Agent, AgentReply, AgentStep, Check, CheckKind, CheckOutcome, CheckResult, Checker, FlowError,
};
use devwerft_core::git::Repo;
use devwerft_core::harness::{Autonomy, HarnessKind};
use devwerft_core::lead::{
    AT_ONCE, Area, Board, Call, Crew, Draft, Ending, FOLLOW_UPS, FOREIGN_FILES, Glance, LeadStore,
    Office, Paced, Place, Plan, Settings, Slots, Sort, Speaker, Stage, State, Taken, Thread, Turn,
    brief, carry_out, discard, read, sweep, think,
};

// ---------------------------------------------------------------- Bereiche

fn area(paths: &[&str]) -> Area {
    let (area, wrong) = Area::read(paths);
    assert!(wrong.is_empty(), "{wrong:?}");
    area
}

#[test]
fn bereiche_ueberschneiden_sich_nur_wenn_eine_datei_in_beiden_liegen_kann() {
    let search = area(&["src/search", "docs/search.md"]);
    assert!(search.overlaps(&area(&["src/search/index.ts"])));
    assert!(search.overlaps(&area(&["src"])));
    assert!(
        search.overlaps(&area(&["Docs/Search.md"])),
        "Windows, macOS"
    );
    assert!(!search.overlaps(&area(&["src/searching", "docs/search.md.bak"])));
    assert!(search.overlaps(&Area::default()), "leer ist alles");
    assert!(search.contains("src/search/a/b.ts"));
    assert!(!search.contains("src/searching.ts"));
}

#[test]
fn angaben_werden_zu_pfaden_im_projekt() {
    let read = |raw: &[&str]| {
        let (area, wrong) = Area::read(raw);
        (area.paths().to_vec(), wrong.len())
    };
    let paths = |list: &[&str]| list.iter().map(|p| p.to_string()).collect::<Vec<_>>();
    assert_eq!(
        read(&["./src\\app/", "src/app/a.ts", "src/lib/**/*.ts"]),
        (paths(&["src/app", "src/lib"]), 0)
    );
    assert_eq!(read(&["src/a.ts", "src"]), (paths(&["src"]), 0));
    assert_eq!(
        read(&["src/routes/[id]/+page.svelte"]),
        (paths(&["src/routes/[id]/+page.svelte"]), 0)
    );
    assert_eq!(
        read(&["../fremd", "/etc", "C:\\x", "~/x", "b"]),
        (paths(&["b"]), 4)
    );
    for whole in ["**/*", ".", "*.md"] {
        assert_eq!(read(&["src", whole]), (Vec::new(), 0), "{whole}");
    }
}

// ---------------------------------------------------------------- Brett

fn draft(title: &str, files: &[&str], after: &[usize]) -> Draft {
    Draft {
        title: title.into(),
        task: format!("Baue {title}"),
        sort: Sort::Feat,
        area: Area::read(files).0,
        after: after.to_vec(),
        after_known: Vec::new(),
    }
}

fn plan(threads: Vec<Draft>) -> Plan {
    Plan {
        reply: "Los.".into(),
        threads,
        ..Plan::default()
    }
}

fn board(threads: Vec<Draft>) -> Board {
    let mut board = Board::new("/projekt");
    board.follow(plan(threads), Call::User, 1);
    board
}

fn ids(threads: &[Thread]) -> Vec<u64> {
    threads.iter().map(|t| t.id).collect()
}

fn ended(state: State) -> Ending {
    Ending {
        state: Some(state),
        report: "Bericht".into(),
        ..Ending::default()
    }
}

fn place(name: &str) -> Place {
    Place {
        name: name.into(),
        path: PathBuf::from("/kopie").join(name),
        start: "abc".into(),
        aside: Vec::new(),
        set_up: true,
    }
}

#[test]
fn zehn_threads_starten_auf_einmal_der_elfte_wartet() {
    let names: Vec<String> = (0..12).map(|i| format!("teil{i}")).collect();
    let mut b = board(names.iter().map(|n| draft(n, &[n], &[])).collect());
    assert_eq!(b.start(2).len(), AT_ONCE);
    assert!(b.start(2).is_empty());
    assert!(b.waits_for(11).is_empty(), "er wartet nur auf einen Platz");
    b.finish(3, ended(State::Done), 3);
    assert_eq!(ids(&b.start(4)), [11]);

    b.configure(Settings {
        at_once: 99,
        merge: false,
        push: true,
        autonomy: Autonomy::ReadOnly,
        ..Settings::default()
    });
    assert_eq!(b.settings.at_once, AT_ONCE);
    assert!(
        !b.settings.push,
        "ohne Übernehmen gibt es nichts zu übertragen"
    );
    assert_eq!(b.settings.autonomy, Autonomy::Careful);
}

#[test]
fn ueberschneidungen_laufen_nacheinander() {
    let mut b = board(vec![
        draft("a", &["src/a"], &[]),
        draft("b", &["src/a/x.ts", "src/b"], &[]),
        draft("c", &["src/b"], &[]),
        draft("alles", &[], &[]),
    ]);
    assert_eq!(ids(&b.start(1)), [1]);
    assert_eq!(b.waits_for(2), [1]);
    assert_eq!(b.waits_for(3), [2], "wer früher dran ist, geht vor");
    assert_eq!(b.waits_for(4), [1, 2, 3]);
    // Hängt ein Thread mit angefangener Arbeit, bleiben seine Dateien belegt.
    b.thread_mut(1).unwrap().place = Some(place("a"));
    b.finish(1, ended(State::Stuck), 2);
    assert!(b.start(2).is_empty());
    let dropped = b.abandon(1, 3).unwrap();
    assert_eq!(dropped.place.unwrap().name, "a", "damit die Kopie weg kann");
    assert_eq!(ids(&b.start(3)), [2]);
    assert!(b.abandon(2, 3).is_none(), "was läuft, erst anhalten");
    b.finish(2, ended(State::Done), 4);
    assert_eq!(ids(&b.start(4)), [3]);
    b.finish(3, ended(State::Done), 5);
    assert_eq!(ids(&b.start(5)), [4]);
    b.follow(
        plan(vec![draft("d", &["ganz/woanders"], &[])]),
        Call::User,
        6,
    );
    assert!(b.start(6).is_empty(), "wer alles besitzt, läuft allein");
}

#[test]
fn niemand_wartet_ewig() {
    // 1 wartet auf 3, 3 braucht Dateien von 2, 2 braucht Dateien von 1.
    let mut b = board(vec![
        draft("eins", &["a"], &[2]),
        draft("zwei", &["a", "b"], &[]),
        draft("drei", &["b"], &[]),
    ]);
    for expected in [2, 3, 1] {
        assert_eq!(ids(&b.start(1)), [expected]);
        b.finish(expected, ended(State::Done), 2);
    }
}

#[test]
fn jede_datei_gehoert_nur_einem() {
    let mut b = board(vec![
        draft("a", &["src/a"], &[]),
        draft("b", &["src/b"], &[]),
        draft("c", &["zentral.ts"], &[]),
    ]);
    b.start(1);
    let files = |list: &[&str]| list.iter().map(|f| f.to_string()).collect::<Vec<_>>();
    // Eine freie Datei geht an den, der sie zuerst anmeldet.
    assert!(
        b.claim(1, &files(&["src/a/x.ts", "frei.md"]), &[])
            .is_empty()
    );
    assert_eq!(
        b.claim(2, &files(&["src/b/y.ts", "Frei.md", "src/a/neu.ts"]), &[]),
        [
            Taken {
                file: "Frei.md".into(),
                by: 1,
                done: false,
            },
            Taken {
                file: "src/a/neu.ts".into(),
                by: 1,
                done: false,
            }
        ]
    );
    assert_eq!(b.thread(2).unwrap().files, ["src/b/y.ts"]);
    // Auch wer später kommt, wartet auf die angemeldete Datei.
    b.follow(plan(vec![draft("d", &["frei.md"], &[])]), Call::User, 2);
    assert_eq!(b.waits_for(4), [1]);
    // Wer sie zurücklegt, gibt sie frei.
    assert!(b.claim(1, &files(&["src/a/x.ts"]), &[]).is_empty());
    assert!(b.waits_for(4).is_empty());
    let others = b.others(1);
    assert_eq!(others.len(), 3);
    assert_eq!(others[0].1.paths(), ["src/b", "src/b/y.ts"]);
}

#[test]
fn fertige_behalten_ihre_dateien_nur_gegenueber_alten_kopien() {
    let files = |list: &[&str]| list.iter().map(|f| f.to_string()).collect::<Vec<_>>();
    let mut b = board(vec![
        draft("a", &["src/a"], &[]),
        draft("b", &["src/b"], &[]),
        draft("c", &["src/c"], &[]),
    ]);
    b.start(1);
    b.claim(1, &files(&["frei.md"]), &[]);
    b.finish(1, ended(State::Done), 2);
    let both = files(&["frei.md", "src/a/x.ts", "src/b/y.ts"]);
    let taken = b.claim(2, &both, &both);
    let own: Vec<(&str, u64, bool)> = taken
        .iter()
        .map(|t| (t.file.as_str(), t.by, t.done))
        .collect();
    assert_eq!(own, [("frei.md", 1, true), ("src/a/x.ts", 1, true)]);
    assert_eq!(b.thread(2).unwrap().files, ["src/b/y.ts"]);
    // Kennt die Kopie den Stand schon, sind sie frei.
    assert!(b.claim(2, &both, &[]).is_empty());
    // Verworfenes kam nie ins Projekt.
    let other = files(&["src/c/z.ts"]);
    assert_eq!(b.claim(2, &other, &other).len(), 1);
    b.finish(3, ended(State::Dropped), 3);
    assert!(b.claim(2, &other, &other).is_empty());
}

#[test]
fn die_leitung_fasst_nach_aber_nicht_endlos() {
    let mut b = board(vec![draft("a", &["a"], &[]), draft("b", &["b"], &[])]);
    b.say("Bau das", 1);
    assert_eq!(b.take_turn(), Some(Call::User));
    assert_eq!(b.take_turn(), None, "sie überlegt schon");
    b.follow(plan(Vec::new()), Call::User, 1);
    b.start(1);
    b.finish(1, ended(State::Done), 2);
    b.follow_up();
    assert_eq!(b.call, None, "b arbeitet noch");
    b.finish(2, ended(State::Stuck), 3);
    for round in 0..FOLLOW_UPS {
        b.follow_up();
        assert_eq!(b.take_turn(), Some(Call::Results), "Runde {round}");
        b.follow(plan(vec![draft("mehr", &["m"], &[])]), Call::Results, 4);
        let begun = b.start(4);
        assert!(begun[0].alone, "das hat niemand verlangt");
        b.finish(begun[0].id, ended(State::Done), 5);
    }
    b.follow_up();
    assert_eq!(b.call, None);
    b.say("Weiter", 6);
    assert_eq!(b.take_turn(), Some(Call::User));
    b.fail_turn("Der Agent fehlt.", 7);
    assert_eq!(b.talk.last().unwrap().from, Speaker::App);
    b.follow_up();
    assert_eq!(b.call, None, "die Ergebnisse hat sie schon gesehen");
}

#[test]
fn was_waehrend_des_zuges_fertig_wird_geht_nicht_unter() {
    let mut b = board(vec![draft("a", &["a"], &[]), draft("b", &["b"], &[])]);
    b.start(1);
    b.finish(1, ended(State::Done), 2);
    b.say("Wie steht es?", 2);
    b.take_turn();
    assert_eq!(b.fresh, [1]);
    b.finish(2, ended(State::Done), 3);
    b.follow(plan(Vec::new()), Call::User, 4);
    b.follow_up();
    assert_eq!(b.take_turn(), Some(Call::Results));
    assert_eq!(b.fresh, [2]);
}

#[test]
fn nachrichten_wecken_nur_wer_haengt() {
    let mut b = board(vec![
        draft("a", &["a"], &[]),
        draft("b", &["b"], &[]),
        draft("c", &["c"], &[]),
    ]);
    b.start(1);
    assert!(b.note(1, " Nimm Blau "));
    assert_eq!(b.thread(1).unwrap().notes, ["Nimm Blau"]);
    assert_eq!(b.thread(1).unwrap().state, State::Running);
    b.finish(2, ended(State::Stuck), 2);
    assert!(b.note(2, "So geht es"));
    assert_eq!(b.thread(2).unwrap().state, State::Waiting);
    b.finish(3, ended(State::Done), 2);
    assert!(!b.note(3, "zu spät"));
    assert!(!b.note(1, "  "));
    assert!(!b.note(99, "x"));

    b.finish(1, ended(State::Ready), 3);
    assert!(b.resume(1));
    assert!(b.thread(1).unwrap().approved, "der Mensch hat zugestimmt");
    assert!(!b.resume(3));
}

#[test]
fn ohne_budget_bleibt_liegen_was_noch_nicht_laeuft() {
    let mut board = Board::new("/projekt");
    board.follow(
        plan(vec![draft("a", &["a"], &[]), draft("b", &["a"], &[])]),
        Call::User,
        1,
    );
    assert_eq!(ids(&board.start(1)), [1]);
    assert!(!board.quiet());
    assert!(board.hold_back(Some("Das Budget ist aufgebraucht."), None));
    assert_eq!(board.thread(1).unwrap().state, State::Running);
    let second = board.thread(2).unwrap();
    assert_eq!(second.state, State::Paused);
    assert_eq!(
        second.reason.as_deref(),
        Some("Das Budget ist aufgebraucht.")
    );
    assert!(!board.hold_back(None, None), "da wartet nichts mehr");
    board.finish(1, ended(State::Stuck), 2);
    assert!(board.quiet());
}

#[test]
fn scheitert_die_leitung_versucht_sie_es_nicht_von_selbst_wieder() {
    let mut board = Board::new("/projekt");
    board.follow(plan(vec![draft("a", &["a"], &[])]), Call::User, 1);
    board.start(1);
    board.finish(1, ended(State::Done), 2);
    board.follow_up();
    assert_eq!(board.take_turn(), Some(Call::Results));
    board.fail_turn("Kein Netz.", 3);
    board.warn("Kein Netz.", 4);
    assert_eq!(
        board.talk.iter().filter(|m| m.text == "Kein Netz.").count(),
        1
    );
    board.follow_up();
    assert_eq!(board.take_turn(), None);
    // Das Ergebnis ist nicht verloren.
    board.say("Und?", 5);
    assert_eq!(board.take_turn(), Some(Call::User));
    assert_eq!(board.fresh, [1]);
}

#[test]
fn scheitert_nur_das_uebernehmen_fragt_niemand_die_leitung() {
    let mut board = Board::new("/projekt");
    board.follow(plan(vec![draft("a", &["a"], &[])]), Call::User, 1);
    board.start(1);
    board.finish(1, ended(State::Ready), 2);
    assert!(board.thread(1).unwrap().news);
    assert!(board.resume(1));
    board.start(3);
    board.finish(1, ended(State::Ready), 4);
    assert!(!board.thread(1).unwrap().news);
}

#[test]
fn nach_dem_anhalten_wartet_auch_die_leitung() {
    let mut board = Board::new("/projekt");
    let drafts = vec![draft("a", &["a"], &[]), draft("b", &["b"], &[])];
    board.follow(plan(drafts), Call::User, 1);
    board.start(1);
    board.finish(1, ended(State::Done), 2);
    board.halt();
    board.finish(2, ended(State::Paused), 3);
    board.follow_up();
    assert_eq!(board.take_turn(), None);
    // Geht es weiter, hört sie auch wieder zu.
    assert!(board.resume(2));
    board.start(4);
    board.finish(2, ended(State::Done), 5);
    board.follow_up();
    assert_eq!(board.take_turn(), Some(Call::Results));
}

#[test]
fn eine_verschwundene_kopie_faengt_von_vorn_an() {
    let mut board = Board::new("/projekt");
    board.follow(plan(vec![draft("a", &["a"], &[])]), Call::User, 1);
    board.start(1);
    board.thread_mut(1).unwrap().place = Some(place("a"));
    board.claim(1, &["a/x".into()], &[]);
    board.finish(1, ended(State::Ready), 2);
    assert!(board.resume(1) && board.thread(1).unwrap().approved);
    board.uproot(1);
    let thread = board.thread(1).unwrap();
    assert!(thread.place.is_none() && thread.files.is_empty());
    assert!(!thread.approved && !thread.reviewed);
}

#[test]
fn nach_einem_neustart_laeuft_nichts_von_selbst() {
    let dir = tempfile::tempdir().unwrap();
    let store = LeadStore::new(dir.path().join("projektleitung.json"));
    assert!(store.recover(1).unwrap().is_empty());
    let project = Path::new("/projekt");
    store
        .change(project, |b| {
            b.follow(
                plan(vec![draft("a", &["a"], &[]), draft("b", &["b"], &[0])]),
                Call::User,
                1,
            );
            b.start(1);
            b.thread_mut(1).unwrap().place = Some(place("a"));
            b.say("Noch etwas", 2);
            b.take_turn();
        })
        .unwrap();
    let broken = store.recover(3).unwrap();
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].0, project);
    let board = store.board(project).unwrap();
    assert!(!board.busy && board.call.is_none());
    assert_eq!(board.talk.last().unwrap().from, Speaker::App);
    assert!(board.threads.iter().all(|t| t.state == State::Paused));
    assert!(board.startable().is_empty());
    assert!(board.thread(1).unwrap().holds(), "die Arbeit liegt noch da");
    store
        .change(project, |b| {
            assert!(b.resume(1) && b.resume(2));
            assert_eq!(ids(&b.start(4)), [1]);
            b.finish(1, ended(State::Done), 5);
            assert!(b.thread(1).unwrap().place.is_none());
            b.clear();
            assert_eq!(b.threads.len(), 1);
            assert!(b.talk.is_empty());
        })
        .unwrap();
    assert_eq!(store.all().unwrap().len(), 1);
    assert!(store.board(Path::new("/neu")).unwrap().threads.is_empty());
}

/// Ein Lauf, der um 1000 an eine Nutzungsgrenze stieß.
fn limited(again: i64) -> Ending {
    Ending {
        reason: Some("You've hit your limit".into()),
        again: Some(again),
        ..ended(State::Paused)
    }
}

/// Zwölf Threads: Zehn laufen in eine Grenze, zwei warteten noch.
fn at_the_limit() -> Board {
    let names: Vec<String> = (0..12).map(|i| format!("teil{i}")).collect();
    let mut b = board(names.iter().map(|n| draft(n, &[n], &[])).collect());
    assert_eq!(b.start(2).len(), 10);
    b.finish(1, limited(1000), 900);
    b.hold_back(Some("You've hit your limit"), Some(1000));
    (2..=10).for_each(|id| b.finish(id, limited(1000), 900));
    b
}

#[test]
fn nach_der_nutzungsgrenze_macht_jeder_genau_einmal_weiter() {
    let dir = tempfile::tempdir().unwrap();
    let store = LeadStore::new(dir.path().join("projektleitung.json"));
    let project = Path::new("/projekt");
    store.change(project, |b| *b = at_the_limit()).unwrap();
    let board = store.board(project).unwrap();
    assert!(board.resting() && board.startable().is_empty());
    assert!(board.threads.iter().all(Thread::rests));

    // Die App endet und startet neu, erst vor der Zeit, dann mitten im Aufwachen.
    assert!(store.recover(950).unwrap().is_empty());
    assert_eq!(store.change(project, |b| b.wake(999)).unwrap(), 0);
    assert_eq!(store.change(project, |b| b.wake(1000)).unwrap(), 12);
    assert!(store.recover(1001).unwrap().is_empty());
    let mut runs = Vec::new();
    store
        .change(project, |b| {
            assert_eq!(b.wake(1010), 12);
            assert_eq!(b.wake(1010), 0);
            while let Some(thread) = b.start(1010).first().cloned() {
                let running = b.threads.iter().filter(|t| t.state == State::Running);
                let running: Vec<u64> = running.map(|t| t.id).collect();
                assert!(thread.alone, "niemand sieht zu");
                for id in running {
                    runs.push(id);
                    b.finish(id, ended(State::Done), 1020);
                }
            }
            assert_eq!(b.due(i64::MAX), Default::default());
        })
        .unwrap();
    runs.sort();
    assert_eq!(runs, (1..=12).collect::<Vec<u64>>());
}

#[test]
fn an_der_zweiten_grenze_entscheidet_der_mensch() {
    let mut b = board(vec![draft("a", &["a"], &[])]);
    b.start(1);
    b.finish(1, limited(1000), 900);
    b.wake(1000);
    b.start(1000);
    b.finish(1, limited(2000), 1900);
    let thread = b.thread(1).unwrap();
    assert!(thread.state == State::Paused && !thread.rests());
    assert!(!b.resting());
    assert_eq!(b.wake(9000), 0);
    // Danach gilt die Zusage wieder, und er ist nicht mehr allein.
    assert!(b.resume(1));
    assert!(!b.start(9000)[0].alone);
    b.finish(1, limited(9500), 9400);
    assert!(b.thread(1).unwrap().rests());
}

#[test]
fn was_der_mensch_anhaelt_wacht_nicht_auf() {
    let mut b = at_the_limit();
    b.pause(1);
    assert!(b.resume(2), "er kann auch sofort weitermachen");
    assert_eq!(b.start(910).len(), 1);
    assert!(b.abandon(3, 910).is_some());
    assert_eq!(b.wake(1000), 9);
    let mut b = at_the_limit();
    b.halt();
    assert_eq!(b.wake(1000), 0);
    let mut b = at_the_limit();
    b.configure(Settings {
        resume: false,
        ..b.settings.clone()
    });
    assert_eq!(b.wake(1000), 0);
    b.resume(1);
    b.start(1000);
    b.finish(1, limited(2000), 1900);
    assert!(!b.thread(1).unwrap().rests());
    // Fehlt das Budget, geht auch Aufgewachtes nicht von selbst weiter.
    let mut b = at_the_limit();
    b.wake(1000);
    assert!(b.hold_back(Some("Das Budget ist aufgebraucht."), None));
    assert_eq!(b.due(i64::MAX), Default::default());
}

#[test]
fn nach_langer_pause_wacht_niemand_mehr_auf() {
    let mut b = at_the_limit();
    let late = 1000 + 12 * 60 * 60;
    assert_eq!(b.due(late).ready.len(), 12);
    let due = b.due(late + 1);
    assert!(due.ready.is_empty());
    assert_eq!(b.wake(late + 1), 0);
    let title = b.give_up(&due.missed, "DEVwerft war zur vereinbarten Zeit aus.");
    assert_eq!(title.as_deref(), Some("teil0"));
    assert!(b.threads.iter().all(|t| t.again.is_none()));
    assert_eq!(b.give_up(&due.missed, "Noch einmal"), None);
}

#[test]
fn die_leitung_wartet_auf_ruhende_und_ruht_nicht_vor_dem_menschen() {
    let mut b = board(vec![draft("a", &["a"], &[]), draft("b", &["b"], &[])]);
    b.start(1);
    b.finish(1, ended(State::Stuck), 2);
    b.finish(2, limited(1000), 3);
    b.follow_up();
    assert_eq!(b.take_turn(), None, "sie stieße an dieselbe Grenze");
    assert!(!b.resting(), "einer hängt und braucht den Menschen");
    b.wake(1000);
    b.start(1000);
    b.finish(2, ended(State::Done), 1001);
    b.follow_up();
    assert_eq!(b.take_turn(), Some(Call::Results));
}

#[test]
fn alte_ablagen_machen_von_selbst_weiter() {
    let old = r#"{"settings":{"merge":false}}"#;
    let board: Board = serde_json::from_str(old).unwrap();
    assert!(board.settings.resume && !board.settings.merge);
}

#[test]
fn viele_lesen_und_schreiben_zugleich() {
    let dir = tempfile::tempdir().unwrap();
    let store = LeadStore::new(dir.path().join("projektleitung.json"));
    let project = Path::new("/projekt");
    std::thread::scope(|s| {
        for _ in 0..10 {
            s.spawn(|| {
                for _ in 0..10 {
                    store.change(project, |b| b.say("Hallo", 1)).unwrap();
                    store.board(project).unwrap();
                }
            });
        }
    });
    let said = store.board(project).unwrap().talk;
    assert_eq!(said.iter().filter(|m| m.text == "Hallo").count(), 100);
}

#[test]
fn beendetes_waechst_nicht_ohne_ende() {
    let mut b = Board::new("/projekt");
    for i in 0..80 {
        b.follow(plan(vec![draft("x", &["x"], &[])]), Call::User, i);
        b.start(i);
        b.finish(i as u64 + 1, ended(State::Done), i);
    }
    assert_eq!(b.threads.len(), 60);
    assert_eq!(b.threads[0].id, 21, "das Älteste geht zuerst");
    for i in 0..300 {
        b.tell(Speaker::User, "x", Vec::new(), i);
    }
    assert_eq!(b.talk.len(), 200);
}

// ---------------------------------------------------------------- Leitung

/// Antwortet der Reihe nach.
struct Talker {
    replies: Vec<Result<AgentReply, FlowError>>,
    prompts: Vec<String>,
}

impl Talker {
    fn new(replies: &[&str]) -> Self {
        Self {
            replies: replies.iter().map(|r| says(r)).collect(),
            prompts: Vec::new(),
        }
    }
}

impl Agent for Talker {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        assert!(step.read_only, "die Leitung ändert nichts");
        self.prompts.push(step.prompt.clone());
        self.replies.remove(0)
    }
}

fn says(text: &str) -> Result<AgentReply, FlowError> {
    Ok(AgentReply {
        success: true,
        summary: text.into(),
    })
}

fn turn(board: &Board, agent: &mut Talker) -> Result<Plan, FlowError> {
    let cancel = AtomicBool::new(false);
    think(agent, board, Call::User, &cancel, &mut |_, _| {})
}

const TWO: &str = r##"Gern:
```json
{"reply": "Zwei Pins.", "pins": [
 {"id": "suche", "title": "Suche bauen", "task": "Baue die Suche", "kind": "feat", "files": ["src/search"]},
 {"id": 2, "title": "Doku", "task": "Beschreibe sie", "kind": "docs", "files": "docs", "after": ["suche", "#1"]}],
 "notes": [{"pin": "#1", "text": "Beeil dich"}], "stop": ["1"]}
```"##;

#[test]
fn aus_der_antwort_werden_threads() {
    let mut b = board(vec![draft("alt", &["alt"], &[])]);
    let mut agent = Talker::new(&[TWO]);
    let plan = turn(&b, &mut agent).unwrap();
    assert_eq!(plan.threads[0].area.paths(), ["src/search"]);
    assert_eq!(plan.threads[1].sort, Sort::Docs);
    let stop = b.follow(plan, Call::User, 5);
    assert_eq!(stop, [1]);
    assert_eq!(b.thread(3).unwrap().after, [2, 1]);
    assert_eq!(b.thread(3).unwrap().subject(), "docs: Doku");
    assert_eq!(b.thread(1).unwrap().notes, ["Beeil dich"]);
    let last = b.talk.last().unwrap();
    assert_eq!(
        (last.from, last.threads.as_slice()),
        (Speaker::Lead, &[2, 3][..])
    );
    assert_eq!(agent.prompts.len(), 1);
}

#[test]
fn ein_schlechter_plan_geht_genau_einmal_zurueck() {
    let b = Board::new("/projekt");
    let same = r#"{"reply": "Ok", "pins": [
        {"id": "a", "title": "A", "task": "a", "files": ["src/app.ts"]},
        {"id": "b", "title": "B", "task": "b", "files": ["src"]}]}"#;
    let better = r#"{"reply": "Besser", "pins": [
        {"id": "a", "title": "A", "task": "a", "files": ["src/app.ts"]},
        {"id": "b", "title": "B", "task": "b", "files": ["src"], "after": ["a"]}]}"#;
    let mut agent = Talker::new(&[same, better]);
    assert_eq!(turn(&b, &mut agent).unwrap().reply, "Besser");
    assert!(
        agent.prompts[1].contains("own the same files"),
        "{}",
        agent.prompts[1]
    );
    assert!(
        agent.prompts[1].contains("PROJECT LEAD step"),
        "wiederholt den Auftrag"
    );

    // Bleibt es dabei, gilt der Plan. Das Brett lässt sie nacheinander laufen.
    let mut agent = Talker::new(&[same, same]);
    let mut b = Board::new("/projekt");
    b.follow(turn(&b, &mut agent).unwrap(), Call::User, 1);
    assert_eq!(b.start(1).len(), 1);

    // Scheitert der zweite Versuch ganz, bleibt der erste Plan.
    let mut agent = Talker::new(&[same]);
    agent.replies.push(Err(FlowError::Agent("weg".into())));
    assert_eq!(turn(&b, &mut agent).unwrap().threads.len(), 2);
}

#[test]
fn unlesbares_wird_zur_antwort_in_worten() {
    let b = Board::new("/projekt");
    let mut agent = Talker::new(&["Das Projekt ist eine Liste.", "Immer noch Worte"]);
    let plan = turn(&b, &mut agent).unwrap();
    assert_eq!(plan.reply, "Das Projekt ist eine Liste.");
    assert!(plan.threads.is_empty());
    assert!(turn(&b, &mut Talker::new(&["", ""])).is_err());
    let mut broken = Talker::new(&[]);
    for summary in ["", "Limit"] {
        broken.replies.push(Ok(AgentReply {
            success: false,
            summary: summary.into(),
        }));
    }
    let err = turn(&b, &mut broken).unwrap_err().to_string();
    assert_eq!(err, "Der Agent hat abgebrochen.");
    assert_eq!(turn(&b, &mut broken).unwrap_err().to_string(), "Limit");
}

#[test]
fn unsinn_im_plan_wird_genannt_und_entschaerft() {
    let mut b = board(vec![draft("alt", &["alt"], &[])]);
    b.start(1);
    b.finish(1, ended(State::Done), 1);
    let text = r##"{"pins": [
        {"id": "a", "task": "Erste Zeile\nmehr", "files": ["a", "../weg"], "after": ["b", "a", "#9"]},
        {"id": "b", "title": "B", "files": ["b"], "after": ["a"]},
        {}],
        "notes": [{"pin": 1, "text": "hallo"}, {"pin": 7, "text": "x"}]}"##;
    let (plan, problems) = read(text, &b).unwrap();
    let all = problems.join("\n");
    for expected in [
        "../weg",
        "wait for each other",
        "unknown \"after\": \"#9\"",
        "#1 is over",
        "Unusable note",
        "\"reply\" is missing",
    ] {
        assert!(all.contains(expected), "{expected} fehlt in {all}");
    }
    assert_eq!(plan.threads.len(), 2);
    assert_eq!(plan.threads[0].title, "Erste Zeile");
    assert_eq!(plan.threads[1].task, "B");
    let edges: usize = plan.threads.iter().map(|t| t.after.len()).sum();
    assert_eq!(edges, 1, "einer darf warten");

    let many: Vec<String> = (0..40)
        .map(|i| format!(r#"{{"id":"{i}","task":"t{i}","files":["f{i}"]}}"#))
        .collect();
    let text = format!(r#"{{"reply":"x","pins":[{}]}}"#, many.join(","));
    let (plan, problems) = read(&text, &b).unwrap();
    assert_eq!((plan.threads.len(), problems.len()), (30, 1));
}

#[test]
fn der_auftrag_enthaelt_gespraech_stand_und_rechte() {
    let mut b = board(vec![draft("Suche", &["src/search"], &[])]);
    b.start(1);
    let mut ending = ended(State::Stuck);
    ending.reason = Some("Prüfungen sind rot".into());
    b.finish(1, ending, 2);
    b.say("Was ist los?", 3);
    b.take_turn();
    let text = brief(&b, Call::User);
    for expected in [
        "#1 \"Suche\" [stuck], owns: src/search",
        "reason: Prüfungen sind rot",
        "report: Bericht",
        "User: Was ist los?",
        "You: Los.",
        "Up to 10 pins",
        "not run commands",
        "Answer the user's last message",
    ] {
        assert!(text.contains(expected), "{expected} fehlt in {text}");
    }
    b.configure(Settings {
        harness: Some(HarnessKind::Codex),
        autonomy: Autonomy::Autonomous,
        merge: false,
        ..Settings::default()
    });
    let text = brief(&b, Call::Results);
    assert!(text.contains("Pins may run commands"));
    assert!(text.contains("takes finished work over by hand"));
    assert!(text.contains("Nobody wrote to you"));
}

// ---------------------------------------------------------------- Ausführung

type Step = Box<dyn FnMut(&Path) -> Result<AgentReply, FlowError> + Send>;

/// Arbeitet vorbereitete Schritte ab, danach fällt ihm nichts mehr ein.
struct Script {
    dir: PathBuf,
    steps: Vec<Step>,
    prompts: Vec<String>,
}

impl Agent for Script {
    fn run(
        &mut self,
        step: &AgentStep,
        activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        self.prompts.push(step.prompt.clone());
        activity("Edit", "a.txt");
        if self.steps.is_empty() {
            return says("Nichts zu tun");
        }
        self.steps.remove(0)(&self.dir)
    }
}

fn put(dir: &Path, file: &str, text: &str) {
    let path = dir.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn writes(files: &[(&str, &str)], report: &'static str) -> Step {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(f, t)| (f.to_string(), t.to_string()))
        .collect();
    Box::new(move |dir| {
        for (file, text) in &files {
            put(dir, file, text);
        }
        says(report)
    })
}

/// Rot, solange irgendwo unter `src` „ROT“ steht.
struct Inspector {
    root: PathBuf,
    ran: AtomicUsize,
}

impl Checker for Inspector {
    fn checks(&self) -> Vec<Check> {
        vec![Check {
            name: "Tests".into(),
            kind: CheckKind::Test,
            dir: self.root.clone(),
            program: "cargo".into(),
            args: Vec::new(),
        }]
    }
    fn run(&self, check: &Check) -> CheckResult {
        self.ran.fetch_add(1, Ordering::Relaxed);
        let entries = std::fs::read_dir(self.root.join("src")).unwrap();
        let red = entries
            .flatten()
            .any(|e| std::fs::read_to_string(e.path()).is_ok_and(|text| text.contains("ROT")));
        CheckResult {
            name: check.name.clone(),
            outcome: if red {
                CheckOutcome::Failed
            } else {
                CheckOutcome::Passed
            },
            output: "eine Zeile ist rot".into(),
            count: None,
        }
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
    String::from_utf8(done.stdout).unwrap().trim().to_string()
}

type Event = Box<dyn FnOnce() + Send>;

struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    copies: Copies,
    store: LeadStore,
    queue: Mutex<()>,
    red: Mutex<Option<Vec<String>>>,
    looks: AtomicUsize,
    stages: Mutex<Vec<Stage>>,
    /// Geschieht genau, bevor dieser Thread das erste Mal Dateien anmeldet.
    before_claim: Mutex<Option<(u64, Event)>>,
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("projekt");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root, &["config", "user.name", "T"]);
        git(&root, &["config", "user.email", "t@example.org"]);
        git(&root, &["config", "core.autocrlf", "false"]);
        put(&root, "src/a.txt", "eins\n");
        put(&root, "src/b.txt", "eins\n");
        let project = Self {
            copies: Copies::new(
                dir.path().join("config/arbeitskopien.json"),
                dir.path().join("home"),
                dir.path().join("kopien"),
            ),
            store: LeadStore::new(dir.path().join("projektleitung.json")),
            root,
            _dir: dir,
            queue: Mutex::default(),
            red: Mutex::default(),
            looks: AtomicUsize::new(0),
            stages: Mutex::default(),
            before_claim: Mutex::default(),
        };
        project.save("start");
        project
    }

    fn save(&self, message: &str) {
        git(&self.root, &["add", "-A"]);
        git(&self.root, &["commit", "-qm", message]);
    }

    fn repo(&self) -> Repo {
        Repo::open(&self.root).unwrap()
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.root.join(file)).unwrap()
    }

    fn plan(&self, drafts: Vec<Draft>) {
        self.change(|b| {
            b.follow(plan(drafts), Call::User, 1);
        });
    }

    fn change<T>(&self, work: impl FnOnce(&mut Board) -> T) -> T {
        self.store.change(&self.root, work).unwrap()
    }

    fn thread(&self, id: u64) -> Thread {
        let board = self.store.board(&self.root).unwrap();
        board.thread(id).unwrap().clone()
    }

    /// Wie die App: Platz vergeben, Kopie öffnen, arbeiten, Ergebnis ablegen.
    fn run(&self, thread: &Thread, steps: Vec<Step>) -> (Vec<String>, Option<FlowError>) {
        self.run_with(thread, steps, &AtomicBool::new(false))
    }

    fn run_with(
        &self,
        thread: &Thread,
        steps: Vec<Step>,
        cancel: &AtomicBool,
    ) -> (Vec<String>, Option<FlowError>) {
        let repo = self.repo();
        let mut desk = match &thread.place {
            Some(p) => Desk::reopen(&self.copies, &repo, &p.name, &p.start, &p.aside),
            None => Desk::open(
                &self.copies,
                &repo,
                &thread.title,
                "claude",
                Cause::Schedule,
                None,
            ),
        }
        .unwrap();
        let name = desk.name().to_string();
        let office = Desktop {
            project: self,
            id: thread.id,
            busy: RefCell::default(),
        };
        self.change(|b| {
            b.thread_mut(thread.id).unwrap().place = Some(Place {
                name: name.clone(),
                path: desk.path.clone(),
                start: desk.start().unwrap().into(),
                aside: desk.aside(),
                set_up: true,
            });
        });
        let mut agent = Script {
            dir: desk.path.clone(),
            steps,
            prompts: Vec::new(),
        };
        let checker = Inspector {
            root: desk.path.clone(),
            ran: AtomicUsize::new(0),
        };
        let crew = Crew {
            agent: &mut agent,
            checker: &checker,
            office: &office,
            copies: &self.copies,
            repo: &repo,
            cancel,
        };
        let merge = self.store.board(&self.root).unwrap().settings.merge;
        let (mut ending, error) = carry_out(thread, &mut desk, crew, merge);
        if let Some(err) = &error {
            ending.state = Some(State::Paused);
            ending.reason = Some(err.to_string());
        }
        if ending.state == Some(State::Done) {
            sweep(&self.copies, &repo, &name);
        }
        self.change(|b| b.finish(thread.id, ending, 9));
        (agent.prompts, error)
    }

    fn only(&self, draft: Draft, steps: Vec<Step>) -> (Vec<String>, Thread) {
        self.plan(vec![draft]);
        let begun = self.change(|b| b.start(1));
        let (prompts, _) = self.run(&begun[0], steps);
        (prompts, self.thread(begun[0].id))
    }
}

struct Desktop<'a> {
    project: &'a Project,
    id: u64,
    busy: RefCell<Option<String>>,
}

impl Office for Desktop<'_> {
    fn stage(&self, stage: Stage) {
        self.project.stages.lock().unwrap().push(stage);
    }
    fn activity(&self, _: &str, _: &str) {}
    fn claim(&self, files: &[String], newer: &[String]) -> Result<Vec<Taken>, FlowError> {
        let first = self
            .project
            .before_claim
            .lock()
            .unwrap()
            .take_if(|(id, _)| *id == self.id);
        if let Some((_, happen)) = first {
            happen();
        }
        Ok(self.project.change(|b| b.claim(self.id, files, newer)))
    }
    fn notes(&self) -> Result<Vec<String>, FlowError> {
        Ok(self
            .project
            .change(|b| std::mem::take(&mut b.thread_mut(self.id).unwrap().notes)))
    }
    fn others(&self) -> Vec<(String, Area)> {
        self.project.change(|b| b.others(self.id))
    }
    fn moved(&self, start: &str, aside: &[String]) {
        self.project.change(|b| {
            let place = b.thread_mut(self.id).unwrap().place.as_mut().unwrap();
            (place.start, place.aside) = (start.into(), aside.to_vec());
        });
    }
    fn red_before(
        &self,
        _: &str,
        look: &mut dyn FnMut() -> Result<Vec<String>, FlowError>,
    ) -> Result<Vec<String>, FlowError> {
        let mut known: MutexGuard<'_, _> = self.project.red.lock().unwrap();
        if known.is_none() {
            self.project.looks.fetch_add(1, Ordering::Relaxed);
            *known = Some(look()?);
        }
        Ok(known.clone().unwrap())
    }
    fn keep_red(&self, red: &[String]) -> Result<(), FlowError> {
        self.project
            .change(|b| b.thread_mut(self.id).unwrap().red = Some(red.to_vec()));
        Ok(())
    }
    fn turn(&self) -> Result<Turn<'_>, FlowError> {
        if let Some(reason) = self.busy.borrow().clone() {
            return Ok(Err(reason));
        }
        Ok(Ok(Box::new(self.project.queue.lock().unwrap())))
    }
}

fn outcome(thread: &Thread, name: &str) -> Option<CheckOutcome> {
    thread
        .checks
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.outcome)
}

#[test]
fn zehn_threads_zugleich_und_keine_datei_doppelt() {
    let project = Project::new();
    let names: Vec<String> = (0..10).map(|i| format!("src/teil{i}.txt")).collect();
    project.plan(names.iter().map(|n| draft(n, &[n], &[])).collect());
    let begun = project.change(|b| b.start(1));
    assert_eq!(begun.len(), 10);
    let working = Arc::new(AtomicUsize::new(0));
    let together = Arc::new(AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for thread in &begun {
            let (project, working, together) = (&project, &working, &together);
            scope.spawn(move || {
                let file = format!("src/teil{}.txt", thread.id - 1);
                // Jeder will auch dieselbe freie Datei und eine des Nachbarn.
                let neighbour = format!("src/teil{}.txt", thread.id % 10);
                let text = format!("Thread {}\n", thread.id);
                let mut write = writes(
                    &[(&file, &text), (&neighbour, &text), ("gemeinsam.md", &text)],
                    "Fertig",
                );
                let (working, together) = (Arc::clone(working), Arc::clone(together));
                // Alle warten aufeinander, jeder schon in seiner Kopie. Wer seine erst
                // bekäme, wenn ein anderer fertig ist, dürfte auf dessen Stand aufbauen.
                let at_once: Step = Box::new(move |dir| {
                    working.fetch_add(1, Ordering::SeqCst);
                    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
                    while working.load(Ordering::SeqCst) < 10 && std::time::Instant::now() < end {
                        std::thread::yield_now();
                    }
                    together.fetch_max(working.load(Ordering::SeqCst), Ordering::SeqCst);
                    write(dir)
                });
                project.run(thread, vec![at_once]);
            });
        }
    });
    assert_eq!(together.load(Ordering::SeqCst), 10);
    let mut owners = BTreeSet::new();
    for id in 1..=10 {
        let thread = project.thread(id);
        assert_eq!(thread.state, State::Done, "{thread:?}");
        assert!(thread.commit.is_some());
        for file in thread.files {
            assert!(owners.insert(file.clone()), "{file} hatte zwei Besitzer");
        }
        assert_eq!(
            project.read(&names[id as usize - 1]),
            format!("Thread {id}\n")
        );
    }
    assert_eq!(owners.len(), 11, "zehn eigene und die gemeinsame");
    assert_eq!(
        project.looks.load(Ordering::Relaxed),
        1,
        "eine Vorprüfung für alle"
    );
    assert!(project.repo().worktrees().unwrap().is_empty());
    assert_eq!(git(&project.root, &["status", "--porcelain"]), "");
    // Jede Datei hat genau einen Commit, der sie anlegt.
    for name in &names {
        let log = git(
            &project.root,
            &["log", "--no-merges", "--format=%s", "--", name],
        );
        assert_eq!(log, format!("feat: {name}"));
    }
}

/// Was `store` als Nächstes startet, läuft hier von Anfang bis Ende durch.
fn meanwhile(project: &Arc<Project>, thread: &Thread, files: &[(&str, &str)], then: Step) -> Step {
    let (project, thread) = (Arc::clone(project), thread.clone());
    let mut other = vec![writes(files, "Fertig")];
    let mut then = then;
    Box::new(move |dir| {
        project.run(&thread, std::mem::take(&mut other));
        assert_eq!(project.thread(thread.id).state, State::Done);
        then(dir)
    })
}

#[test]
fn dateien_eines_fertigen_pins_gehoeren_ihm_bis_sein_stand_in_der_kopie_ist() {
    let project = Arc::new(Project::new());
    project.plan(vec![
        draft("Erster", &["src/a.txt"], &[]),
        draft("Zweiter", &["src/b.txt"], &[]),
    ]);
    let begun = project.change(|b| b.start(1));
    // Der Erste wird fertig, während der Zweite noch am alten Stand arbeitet.
    let (prompts, _) = project.run(
        &begun[1],
        vec![meanwhile(
            &project,
            &begun[0],
            &[("src/a.txt", "vom Ersten\n")],
            writes(&[("src/a.txt", "ROT\n"), ("src/b.txt", "zwei\n")], "Fertig"),
        )],
    );
    assert!(
        prompts[1].contains("- src/a.txt (pin #1)"),
        "{}",
        prompts[1]
    );
    assert!(prompts[1].contains("finished meanwhile"));
    let second = project.thread(2);
    assert_eq!(second.state, State::Done, "{second:?}");
    assert_eq!(second.files, ["src/b.txt"]);
    assert_eq!(project.read("src/a.txt"), "vom Ersten\n");
    assert_eq!(project.read("src/b.txt"), "zwei\n");
    assert_eq!(git(&project.root, &["status", "--porcelain"]), "");
}

#[test]
fn auch_wer_im_selben_augenblick_fertig_wird_behaelt_seine_dateien() {
    let project = Arc::new(Project::new());
    project.plan(vec![
        draft("Erster", &["src/a.txt"], &[]),
        draft("Zweiter", &["src/b.txt"], &[]),
    ]);
    let begun = project.change(|b| b.start(1));
    let (first, inside) = (begun[0].clone(), Arc::clone(&project));
    let finishes = move || {
        inside.run(&first, vec![writes(&[("src/a.txt", "eins mehr\n")], "Da")]);
    };
    *project.before_claim.lock().unwrap() = Some((2, Box::new(finishes)));
    let (prompts, _) = project.run(
        &begun[1],
        vec![writes(
            &[("src/a.txt", "blind\n"), ("src/b.txt", "zwei\n")],
            "Fertig",
        )],
    );
    assert!(prompts[1].contains("finished meanwhile"), "{}", prompts[1]);
    assert_eq!(project.thread(2).files, ["src/b.txt"]);
    assert_eq!(project.read("src/a.txt"), "eins mehr\n");
}

#[test]
fn auf_dem_stand_des_fertigen_pins_darf_der_naechste_aufbauen() {
    let project = Arc::new(Project::new());
    project.plan(vec![
        draft("Erster", &["src/a.txt"], &[]),
        draft("Zweiter", &["src/b.txt"], &[]),
    ]);
    let begun = project.change(|b| b.start(1));
    let builds_on: Step = Box::new(|dir| {
        let now = std::fs::read_to_string(dir.join("src/a.txt")).unwrap();
        assert_eq!(now, "vom Ersten\n", "sein Stand ist schon da");
        assert_eq!(
            std::fs::read_to_string(dir.join("src/b.txt")).unwrap(),
            "zwei\n",
            "die eigene Arbeit bleibt"
        );
        put(dir, "src/a.txt", "vom Ersten\nund mehr\n");
        says("Ergänzt")
    });
    project.run(
        &begun[1],
        vec![
            meanwhile(
                &project,
                &begun[0],
                &[("src/a.txt", "vom Ersten\n")],
                writes(
                    &[("src/a.txt", "blind\n"), ("src/b.txt", "zwei\n")],
                    "Fertig",
                ),
            ),
            builds_on,
        ],
    );
    assert_eq!(project.thread(2).state, State::Done);
    assert_eq!(project.read("src/a.txt"), "vom Ersten\nund mehr\n");
}

/// Endet die App genau zwischen dem Merge in die Kopie und dem Vermerk darüber,
/// gehört die Arbeit der anderen trotzdem ihnen.
#[test]
fn nach_einem_absturz_beim_nachziehen_verschwindet_nichts() {
    for open in [false, true] {
        let project = Arc::new(Project::new());
        project.plan(vec![
            draft("Erster", &["src/neu.txt"], &[]),
            draft("Zweiter", &["src/b.txt"], &[]),
        ]);
        let begun = project.change(|b| b.start(1));
        let breaks_off: Step = Box::new(move |dir| {
            put(dir, "src/b.txt", "zwei\n");
            git(dir, &["add", "-A"]);
            git(dir, &["commit", "-qm", "Arbeit"]);
            let mut args = vec!["merge", "-q", "main"];
            args.extend(open.then_some("--no-commit"));
            git(dir, &args);
            // Und ein Git, das mitten im Schreiben starb.
            let lock = git(dir, &["rev-parse", "--git-path", "index.lock"]);
            let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
            let lock = std::fs::File::create(dir.join(lock)).unwrap();
            lock.set_modified(old).unwrap();
            Err(FlowError::Agent("weg".into()))
        });
        project.run(
            &begun[1],
            vec![meanwhile(
                &project,
                &begun[0],
                &[("src/neu.txt", "vom Ersten\n")],
                breaks_off,
            )],
        );
        let again = project.change(|b| {
            assert!(b.resume(2));
            b.start(2)
        });
        let (prompts, _) = project.run(&again[0], vec![writes(&[], "Weitergemacht")]);
        let second = project.thread(2);
        assert_eq!(second.state, State::Done, "{second:?}");
        assert_eq!(second.files, ["src/b.txt"]);
        assert!(!prompts[0].contains("src/neu.txt"), "{}", prompts[0]);
        assert_eq!(project.read("src/neu.txt"), "vom Ersten\n");
        assert_eq!(project.read("src/b.txt"), "zwei\n");
    }
}

#[test]
fn rote_pruefungen_gehen_zurueck_und_die_arbeit_wird_uebernommen() {
    let project = Project::new();
    let (prompts, thread) = project.only(
        draft("Suche", &["src"], &[]),
        vec![
            writes(&[("src/a.txt", "ROT\n")], "Die Suche geht."),
            writes(&[("src/a.txt", "zwei\n")], "Repariert"),
            writes(&[("src/b.txt", "zwei\n")], "Bei der Selbstprüfung gefunden"),
        ],
    );
    assert_eq!(thread.state, State::Done);
    assert_eq!(thread.report, "Die Suche geht.");
    assert_eq!(thread.files, ["src/a.txt", "src/b.txt"]);
    assert_eq!(prompts.len(), 3);
    assert!(prompts[0].contains("Only these files and folders are yours: src\n"));
    assert!(prompts[0].contains("Port 231"), "eigener Port");
    assert!(prompts[1].contains("eine Zeile ist rot"));
    assert!(prompts[2].contains("REVIEW step"));
    assert_eq!(project.read("src/a.txt"), "zwei\n");
    assert_eq!(project.read("src/b.txt"), "zwei\n");
    assert_eq!(outcome(&thread, FOREIGN_FILES), Some(CheckOutcome::Passed));
    assert_eq!(
        git(&project.root, &["log", "-1", "--format=%s"]),
        "feat: Suche"
    );
    let stages = project.stages.lock().unwrap();
    for stage in [
        Stage::Baseline,
        Stage::Fixing,
        Stage::Reviewing,
        Stage::TakingOver,
    ] {
        assert!(stages.contains(&stage), "{stage:?}");
    }
}

#[test]
fn wer_nicht_weiterkommt_haengt_und_macht_in_seiner_kopie_weiter() {
    let project = Project::new();
    let red = |report| writes(&[("src/a.txt", "ROT\n")], report);
    let (prompts, thread) = project.only(
        draft("Suche", &["src/a.txt"], &[]),
        vec![red("1"), red("2"), red("3"), red("4")],
    );
    assert_eq!(thread.state, State::Stuck);
    assert_eq!(prompts.len(), 4, "höchstens drei Nachbesserungen");
    assert_eq!(
        thread.reason.as_deref(),
        Some("Auch nach mehrmaligem Nachbessern sind Prüfungen rot: Tests")
    );
    assert_eq!(project.read("src/a.txt"), "eins\n", "nichts übernommen");
    // Seine Datei bekommt solange niemand anders.
    project.plan(vec![draft("Andere", &["src/a.txt"], &[])]);
    assert!(project.change(|b| b.start(2)).is_empty());

    project.change(|b| b.note(1, "Schreib zwei hinein"));
    let begun = project.change(|b| b.start(2));
    let (prompts, _) = project.run(
        &begun[0],
        vec![
            Box::new(|_| says("Gesehen")),
            writes(&[("src/a.txt", "zwei\n")], "Mit Hinweis geschafft"),
        ],
    );
    assert!(prompts[0].contains("already contains changes in: src/a.txt"));
    assert!(prompts[1].contains("Schreib zwei hinein"));
    let thread = project.thread(1);
    assert_eq!(
        (thread.state, thread.report.as_str()),
        (State::Done, "Mit Hinweis geschafft")
    );
    assert_eq!(project.read("src/a.txt"), "zwei\n");
}

#[test]
fn was_vorher_rot_war_haelt_nicht_auf() {
    let project = Project::new();
    put(&project.root, "src/b.txt", "ROT\n");
    project.save("kaputt");
    let (_, thread) = project.only(
        draft("Doku", &["docs"], &[]),
        vec![writes(&[("docs/a.md", "Text\n")], "Beschrieben")],
    );
    assert_eq!(thread.state, State::Done);
    let note = thread.checks.iter().find(|c| c.name == "Tests").unwrap();
    assert_eq!(note.outcome, CheckOutcome::Failed);
    assert_eq!(
        note.why.as_deref(),
        Some("Das war schon vor dieser Arbeit rot.")
    );
}

#[test]
fn eigene_fehler_gelten_nach_einem_abbruch_nicht_als_alte() {
    let project = Project::new();
    project.plan(vec![draft("Suche", &["src/a.txt"], &[])]);
    let begun = project.change(|b| b.start(1));
    let store = LeadStore::new(project._dir.path().join("projektleitung.json"));
    let root = project.root.clone();
    let breaks_off: Step = Box::new(move |dir| {
        let board = store.board(&root).unwrap();
        assert_eq!(
            board.thread(1).unwrap().red.as_deref(),
            Some(&[][..]),
            "steht fest, bevor der Agent etwas ändert"
        );
        put(dir, "src/a.txt", "ROT\n");
        Err(FlowError::Agent("weg".into()))
    });
    project.run(&begun[0], vec![breaks_off]);

    // Selbst wenn es verloren ging: Angefangene Arbeit ist kein Vergleich.
    *project.red.lock().unwrap() = None;
    let again = project.change(|b| {
        b.thread_mut(1).unwrap().red = None;
        assert!(b.resume(1));
        b.start(2)
    });
    let (prompts, _) = project.run(
        &again[0],
        vec![
            writes(&[], "Weitergemacht"),
            writes(&[("src/a.txt", "zwei\n")], "Repariert"),
            writes(&[], "Nichts gefunden"),
        ],
    );
    assert!(prompts[1].contains("eine Zeile ist rot"));
    assert_eq!(project.read("src/a.txt"), "zwei\n");
    assert!(
        project.red.lock().unwrap().is_none(),
        "gilt nicht für andere"
    );
}

#[test]
fn der_neue_stand_kommt_erst_in_die_kopie_und_konflikte_loest_der_agent() {
    let project = Project::new();
    project.plan(vec![draft("Suche", &["src/a.txt"], &[])]);
    let begun = project.change(|b| b.start(1));
    let root = project.root.clone();
    // Der Mensch ändert währenddessen dieselbe Datei.
    let meanwhile: Step = Box::new(move |dir| {
        put(dir, "src/a.txt", "vom Thread\n");
        put(&root, "src/a.txt", "vom Menschen\n");
        put(&root, "src/neu.txt", "neu\n");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "dazwischen"]);
        says("Fertig")
    });
    let (prompts, _) = project.run(
        &begun[0],
        vec![
            meanwhile,
            Box::new(|_| says("Keine Befunde")),
            Box::new(|dir| {
                let text = std::fs::read_to_string(dir.join("src/a.txt")).unwrap();
                assert!(text.contains("<<<<<<<"), "{text}");
                put(dir, "src/a.txt", "von beiden\n");
                says("Gelöst")
            }),
        ],
    );
    assert!(prompts[2].contains("these files conflict:\n- src/a.txt"));
    let thread = project.thread(1);
    assert_eq!(thread.state, State::Done, "{thread:?}");
    assert_eq!(
        thread.files,
        ["src/a.txt"],
        "fremde Commits zählen nicht als seine"
    );
    assert_eq!(project.read("src/a.txt"), "von beiden\n");
    assert_eq!(project.read("src/neu.txt"), "neu\n");
}

#[test]
fn ein_konflikt_zugunsten_des_projekts_schliesst_den_merge_ab() {
    let project = Project::new();
    project.plan(vec![draft("Suche", &["src/a.txt"], &[])]);
    let begun = project.change(|b| b.start(1));
    let root = project.root.clone();
    let (_, error) = project.run(
        &begun[0],
        vec![
            Box::new(move |dir| {
                put(dir, "src/a.txt", "vom Thread\n");
                put(&root, "src/a.txt", "vom Menschen\n");
                git(&root, &["commit", "-qam", "dazwischen"]);
                says("Fertig")
            }),
            Box::new(|_| says("Keine Befunde")),
            writes(&[("src/a.txt", "vom Menschen\n")], "Schon da"),
        ],
    );
    assert_eq!(error, None);
    let thread = project.thread(1);
    assert_eq!(thread.state, State::Done, "{thread:?}");
    assert_eq!(project.read("src/a.txt"), "vom Menschen\n");
    assert!(project.repo().worktrees().unwrap().is_empty());
}

#[test]
fn passt_die_arbeit_nicht_zum_neuen_stand_bessert_der_agent_nach() {
    let project = Project::new();
    project.plan(vec![draft("Suche", &["src/a.txt"], &[])]);
    let begun = project.change(|b| b.start(1));
    let root = project.root.clone();
    // Ohne Konflikt, aber zusammen sind die Tests rot.
    let (prompts, _) = project.run(
        &begun[0],
        vec![
            Box::new(move |dir| {
                put(dir, "src/a.txt", "zwei\n");
                put(&root, "src/c.txt", "ROT\n");
                git(&root, &["add", "-A"]);
                git(&root, &["commit", "-qm", "dazwischen"]);
                says("Fertig")
            }),
            Box::new(|_| says("Keine Befunde")),
            writes(&[("src/c.txt", "gut\n")], "Angepasst"),
        ],
    );
    assert!(prompts[2].contains("eine Zeile ist rot"));
    assert_eq!(project.thread(1).state, State::Done);
    assert_eq!(project.read("src/c.txt"), "gut\n");
}

#[test]
fn ohne_erlaubnis_wartet_fertige_arbeit_auf_den_menschen() {
    let project = Project::new();
    project.change(|b| {
        b.configure(Settings {
            merge: false,
            ..Settings::default()
        });
    });
    let (_, thread) = project.only(
        draft("Suche", &["src/a.txt"], &[]),
        vec![writes(&[("src/a.txt", "zwei\n")], "Fertig")],
    );
    assert_eq!((thread.state, thread.reason), (State::Ready, None));
    assert_eq!(project.read("src/a.txt"), "eins\n");

    // Offene Änderungen des Menschen gehen nicht verloren.
    put(&project.root, "src/b.txt", "angefangen\n");
    assert!(project.change(|b| b.resume(1)));
    let begun = project.change(|b| b.start(2));
    let (prompts, _) = project.run(&begun[0], Vec::new());
    assert!(
        prompts.is_empty(),
        "zum Übernehmen braucht es keinen Agenten"
    );
    let thread = project.thread(1);
    assert_eq!(
        (thread.state, thread.unsaved),
        (State::Ready, vec!["src/b.txt".to_string()])
    );
    assert_eq!(thread.report, "Fertig", "der Bericht bleibt");

    project.save("gesichert");
    project.change(|b| b.resume(1));
    let begun = project.change(|b| b.start(3));
    project.run(&begun[0], Vec::new());
    assert_eq!(project.thread(1).state, State::Done);
    assert_eq!(project.read("src/a.txt"), "zwei\n");
    assert_eq!(project.read("src/b.txt"), "angefangen\n");
}

#[test]
fn ist_ein_anderer_branch_aktiv_wartet_die_arbeit() {
    let project = Project::new();
    project.plan(vec![draft("Suche", &["src/a.txt"], &[])]);
    let begun = project.change(|b| b.start(1));
    let root = project.root.clone();
    project.run(
        &begun[0],
        vec![Box::new(move |dir| {
            put(dir, "src/a.txt", "zwei\n");
            git(&root, &["checkout", "-qb", "anderer"]);
            says("Fertig")
        })],
    );
    let thread = project.thread(1);
    assert_eq!(thread.state, State::Ready);
    assert!(thread.reason.unwrap().contains("„anderer“ aktiv"));
}

#[test]
fn ohne_aenderung_ist_die_antwort_das_ergebnis() {
    let project = Project::new();
    let (_, thread) = project.only(
        draft("Frage", &[], &[]),
        vec![Box::new(|_| says("Es sind zwei Dateien."))],
    );
    assert_eq!(thread.state, State::Done);
    assert_eq!(thread.report, "Es sind zwei Dateien.");
    assert_eq!(thread.commit, None);
    assert!(project.repo().worktrees().unwrap().is_empty());
}

#[test]
fn anhalten_behaelt_die_arbeit_und_verwerfen_raeumt_auf() {
    let project = Project::new();
    project.plan(vec![draft("Suche", &["src/a.txt"], &[])]);
    let begun = project.change(|b| b.start(1));
    static CANCEL: AtomicBool = AtomicBool::new(false);
    let (_, error) = project.run_with(
        &begun[0],
        vec![Box::new(|dir| {
            put(dir, "src/a.txt", "halb\n");
            CANCEL.store(true, Ordering::Relaxed);
            says("Zwischenstand")
        })],
        &CANCEL,
    );
    assert_eq!(error, Some(FlowError::Cancelled));
    let thread = project.thread(1);
    assert_eq!(thread.state, State::Paused);
    assert!(!thread.news, "wer selbst anhielt, weiß es");
    assert_eq!(project.repo().worktrees().unwrap().len(), 1);
    let gone = project.change(|b| b.abandon(1, 5)).unwrap();
    discard(&project.copies, &project.repo(), &gone).unwrap();
    discard(&project.copies, &project.repo(), &gone).unwrap();
    assert!(project.repo().worktrees().unwrap().is_empty());
}

// ---------------------------------------------------------------- Bremse

#[test]
fn eine_abgebrochene_selbstpruefung_steht_noch_aus() {
    let project = Project::new();
    project.plan(vec![draft("a", &["a.txt"], &[])]);
    let thread = project.change(|b| b.start(1)).remove(0);
    let limit: Step = Box::new(|_| {
        Err(FlowError::Limit {
            message: "You've hit your limit".into(),
            until: None,
        })
    });
    let (_, error) = project.run(
        &thread,
        vec![writes(&[("a.txt", "neu\n")], "Fertig"), limit],
    );
    assert!(matches!(error, Some(FlowError::Limit { .. })));
    assert!(!project.thread(1).reviewed);
}

#[test]
fn hoechstens_zwei_pruefen_zugleich() {
    struct Slow<'a> {
        now: &'a AtomicUsize,
        most: &'a AtomicUsize,
    }
    impl Checker for Slow<'_> {
        fn checks(&self) -> Vec<Check> {
            Vec::new()
        }
        fn run(&self, check: &Check) -> CheckResult {
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(20));
            self.now.fetch_sub(1, Ordering::SeqCst);
            CheckResult {
                name: check.name.clone(),
                outcome: CheckOutcome::Passed,
                output: String::new(),
                count: None,
            }
        }
    }
    let slots = Slots::new(2);
    let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let go = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let paced = Paced {
                    inner: Slow {
                        now: &now,
                        most: &most,
                    },
                    slots: &slots,
                    cancel: &go,
                };
                assert!(paced.checks().is_empty());
                assert_eq!(paced.gate(), Ok(None));
                paced.supply();
                paced.run(&Check {
                    name: "Tests".into(),
                    kind: CheckKind::Test,
                    dir: PathBuf::new(),
                    program: "cargo".into(),
                    args: Vec::new(),
                });
            });
        }
    });
    assert_eq!(most.load(Ordering::SeqCst), 2);
    let held = (slots.take(&go), slots.take(&go));
    let stop = AtomicBool::new(true);
    assert!(slots.take(&stop).is_none(), "Anhalten beendet das Warten");
    drop(held);
}

// ---------------------------------------------------------------- Git

#[test]
fn dateien_kommen_zurueck_wie_sie_waren() {
    let project = Project::new();
    let repo = project.repo();
    let start = git(&project.root, &["rev-parse", "HEAD"]);
    put(&project.root, "src/a.txt", "anders\n");
    put(&project.root, "neu.txt", "neu\n");
    put(&project.root, "neu2.txt", "neu\n");
    git(&project.root, &["add", "neu2.txt"]);
    std::fs::remove_file(project.root.join("src/b.txt")).unwrap();
    for file in ["src/a.txt", "src/b.txt", "neu.txt", "neu2.txt", "nie.txt"] {
        repo.put_back(&start, file).unwrap();
    }
    assert_eq!(git(&project.root, &["status", "--porcelain"]), "");
    assert!(repo.put_back(&start, "../weg").is_err());
}

// ---------------------------------------------------------------- Am Handy

/// Einer hängt, einer ist fertig geprüft, einer angehalten, einer arbeitet.
fn mixed() -> Board {
    let names = ["a", "b", "c", "d", "e"];
    let mut b = board(names.iter().map(|n| draft(n, &[n], &[])).collect());
    b.start(1);
    b.finish(1, ended(State::Stuck), 2);
    b.finish(2, ended(State::Ready), 2);
    b.finish(3, ended(State::Paused), 2);
    b.finish(4, ended(State::Done), 2);
    b
}

#[test]
fn die_uebersicht_zaehlt_nur_wer_den_menschen_braucht() {
    assert_eq!(Board::new("/projekt").glance(), None);
    let mut b = mixed();
    // Von Hand angehalten fragt nichts, hängend und bereit schon.
    let glance = |open, running, waits| {
        Some(Glance {
            open,
            running,
            waits,
        })
    };
    assert_eq!(b.glance(), glance(4, 1, 2));
    b.finish(5, limited(1000), 3);
    assert_eq!(b.glance(), glance(4, 0, 2), "wacht von selbst auf");
    b.give_up(&[5], "Das Budget ist aufgebraucht.");
    assert_eq!(b.glance(), glance(4, 0, 3));
    // Sieht die Leitung die Ergebnisse gerade an, hilft sie vielleicht selbst.
    b.follow_up();
    assert_eq!(b.glance(), glance(4, 0, 0));
}

#[test]
fn das_handy_sieht_weder_ordner_noch_schluessel() {
    let mut b = mixed();
    let token = format!("{}{}", "ghp_", "a1B2".repeat(9));
    let thread = b.thread_mut(1).unwrap();
    thread.place = Some(place("a"));
    thread.report = format!(
        "/kopie/a/x.js und /projekt/y.js, {token}{}",
        "z".repeat(9_000)
    );
    let stages = [(5, Some(Stage::Checking))].into();
    let view = b.from_afar("Verein", &stages);
    let text = view.to_string();
    assert!(!text.contains("/kopie") && !text.contains("/projekt") && !text.contains("a1B2"));
    let first = &view["threads"][0];
    assert_eq!((&first["id"], &first["asks"]), (&1.into(), &true.into()));
    let report = first["report"].as_str().unwrap();
    assert!(report.starts_with("Verein/x.js und Verein/y.js, "));
    assert!(report.chars().count() < 2_100);
    assert_eq!(view["at_work"]["5"]["stage"], "checking");
    assert_eq!(view["said"]["text"], "Los.");
    // Was den Menschen braucht, zuerst, Beendetes zuletzt.
    let order: Vec<_> = view["threads"].as_array().unwrap().iter().collect();
    let order: Vec<u64> = order.iter().map(|t| t["id"].as_u64().unwrap()).collect();
    assert_eq!(order, [1, 2, 5, 3, 4]);
}

#[test]
fn viele_pins_passen_in_eine_nachricht() {
    let names: Vec<String> = (0..70).map(|i| format!("teil{i}")).collect();
    let mut b = board(names.iter().map(|n| draft(n, &[n], &[])).collect());
    for id in 1..=70 {
        b.thread_mut(id).unwrap().report = "ü\n".repeat(5_000);
    }
    let view = b.from_afar("Verein", &Default::default());
    assert_eq!(view["threads"].as_array().unwrap().len(), 40);
    assert_eq!(view["more"], 30);
    assert!(view.to_string().len() < 256 * 1024);
}

#[test]
fn vom_handy_geht_es_nur_vorsichtig_weiter() {
    let mut b = mixed();
    b.settings.autonomy = Autonomy::Autonomous;
    // Haengt: Die Antwort treibt ihn an.
    b.note_from_afar(1, "Nimm Blau").unwrap();
    let one = b.thread(1).unwrap();
    assert_eq!((one.state, one.afar), (State::Waiting, true));
    // Angehalten: Die Antwort setzt ihn auch fort.
    b.note_from_afar(3, "Weiter so").unwrap();
    assert_eq!(b.thread(3).unwrap().state, State::Waiting);
    // Arbeitet mit mehr Rechten: erst anhalten.
    assert!(b.note_from_afar(5, "Nebenbei").is_err());
    assert!(b.thread(5).unwrap().notes.is_empty());
    assert!(b.note_from_afar(4, "zu spät").is_err());
    assert!(b.note_from_afar(1, "  ").is_err());

    // Wer einmal so läuft, nimmt Weiteres an.
    b.start(3);
    b.note_from_afar(1, "Noch etwas").unwrap();
    b.thread_mut(1).unwrap().notes.clear();
    // Eine Unterbrechung ändert nichts daran, ein Ergebnis schon.
    b.finish(1, limited(1000), 4);
    assert!(b.thread(1).unwrap().afar);
    b.wake(1000);
    b.start(1000);
    b.finish(1, ended(State::Stuck), 1001);
    assert!(!b.thread(1).unwrap().afar);
    // Und wer am Rechner fortsetzt, ist wieder selbst dabei.
    b.go_on_from_afar(Some(1)).unwrap();
    b.pause(1);
    b.resume(1);
    assert!(!b.thread(1).unwrap().afar);

    // Ohne besondere Rechte geht eine Nachricht auch nebenbei.
    b.settings.autonomy = Autonomy::Careful;
    b.note_from_afar(5, "Nebenbei").unwrap();
    assert_eq!(b.thread(5).unwrap().state, State::Running);
}

#[test]
fn eine_nachricht_weckt_niemanden_vor_der_zeit() {
    let mut b = at_the_limit();
    b.note_from_afar(1, "Danach bitte Blau").unwrap();
    let one = b.thread(1).unwrap();
    assert!(one.rests() && one.afar);
    // „Fortsetzen“ dagegen schon.
    b.go_on_from_afar(Some(1)).unwrap();
    assert_eq!(b.thread(1).unwrap().state, State::Waiting);
}

#[test]
fn uebernommen_wird_nur_am_rechner() {
    let mut b = mixed();
    assert!(b.go_on_from_afar(Some(2)).is_err());
    b.go_on_from_afar(None).unwrap();
    let state = |b: &Board, id| b.thread(id).unwrap().state;
    assert_eq!((state(&b, 2), state(&b, 3)), (State::Ready, State::Waiting));
    assert!(!b.thread(2).unwrap().approved);
    // Eine Nachricht lässt nachbessern, erlaubt aber nichts.
    b.note_from_afar(2, "Größer").unwrap();
    assert!(!b.thread(2).unwrap().approved);
    assert!(b.go_on_from_afar(Some(5)).is_err());
    assert!(b.go_on_from_afar(Some(99)).is_err());
}

#[test]
fn nachricht_auf_fertigen_oder_haengenden_pin_loescht_freigabe() {
    let mut b = board(vec![draft("a", &["a"], &[])]);
    b.start(1);
    b.finish(1, ended(State::Ready), 2);
    assert!(b.resume(1));
    assert!(b.thread(1).unwrap().approved);
    b.start(3);
    b.finish(1, ended(State::Ready), 4);
    assert!(b.thread(1).unwrap().approved);
    assert!(b.note(1, "Bitte noch testen"));
    let t = b.thread(1).unwrap();
    assert_eq!(t.state, State::Waiting);
    assert!(!t.approved);
    assert!(!t.news);

    let before = b.halt_gen();
    b.halt();
    assert_ne!(b.halt_gen(), before);
}
