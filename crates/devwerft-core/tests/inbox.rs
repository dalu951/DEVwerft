//! Posteingang „Wartet auf dich“ (ADR-0062).

mod common;

use std::collections::HashSet;
use std::path::Path;

use common::FakeHttp;
use devwerft_core::harness::{Autonomy, HarnessKind, Question, SessionEvent};
use devwerft_core::history::{BudgetBlock, BudgetScope, BudgetStop, BudgetUnit};
use devwerft_core::inbox::sources::{self, Job};
use devwerft_core::inbox::{InboxStore, Item, Kind, Place, Reason, State, notices, push};
use devwerft_core::journey::{Journey, LogKind, Need, NewJourney, Status, StuckTask};
use devwerft_core::review::{Review, Verdict};

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 3600;

fn job<'a>(project: &'a Path, record: Option<&'a str>) -> Job<'a> {
    Job {
        id: 7,
        project,
        task: "\n Geheimer Auftrag \nZeile zwei",
        place: Place::Session,
        record,
    }
}

fn question(id: &str) -> SessionEvent {
    SessionEvent::Question {
        request_id: id.into(),
        questions: vec![Question {
            question: "Welche Datenbank?".into(),
            header: "Datenbank".into(),
            options: Vec::new(),
            multi_select: false,
        }],
    }
}

fn approval(id: &str) -> SessionEvent {
    SessionEvent::Approval {
        request_id: id.into(),
        tool: "Bash".into(),
        detail: "cargo test".into(),
        reason: None,
    }
}

fn review(number: u64, sha: &str, at: i64, posted: bool) -> Review {
    Review {
        number,
        title: format!("PR {number}"),
        head_sha: sha.into(),
        harness: HarnessKind::Claude,
        verdict: Verdict::Comment,
        summary: "Zwei Hinweise".into(),
        findings: Vec::new(),
        reviewed_at: at,
        posted,
        truncated: false,
        hidden: Vec::new(),
        files: Vec::new(),
        skipped: Vec::new(),
        parts: 1,
        reviewers: Vec::new(),
    }
}

/// Nur ein fertiger Durchgang wartet auf den Menschen, und nur zu einem offenen Pull Request.
#[test]
fn abgearbeitete_kommentare_warten_auf_freigabe() {
    use devwerft_core::talks::{Round, Stage};
    let round = |number, stage| Round {
        number,
        title: format!("PR {number}"),
        branch: "suche".into(),
        harness: HarnessKind::Claude,
        stage,
        at: NOW,
        summary: "Zwei Stellen nachgebessert".into(),
        drafts: Vec::new(),
        worktree: None,
        start: None,
        commit: None,
        pushed: false,
        files: Vec::new(),
        checks: Vec::new(),
        hidden: Vec::new(),
    };
    let rounds = [
        round(3, Stage::Ready),
        round(4, Stage::Working),
        round(5, Stage::Failed),
        round(6, Stage::Ready),
    ];
    let open = HashSet::from([3, 4, 5]);
    let items = sources::talks(Path::new("/p"), &rounds, Some(&open));
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].subject, "#3 PR 3");
    assert_eq!(items[0].reason, Reason::RepliesReady);
    assert_eq!(items[0].place, Place::Reviews);
    assert_eq!(sources::talks(Path::new("/p"), &rounds, None).len(), 2);
}

fn journey(need: Option<Need>) -> Journey {
    let mut journey = Journey::new(
        NewJourney {
            project: "/p".into(),
            name: "Rezepte".into(),
            idea: "Rezeptbuch".into(),
            harness: HarnessKind::Claude,
            language: "de".into(),
            trust: false,
            hooks: false,
            helper: None,
        },
        "main",
        NOW,
    );
    if let Some(need) = need {
        journey.status = Status::NeedsYou { need };
    }
    journey
}

/// Von jeder der fünf Arten ein Eintrag; Fertiges steht im Zustand.
fn one_of_each(state: &mut State) -> Vec<Item> {
    let p = Path::new("/p");
    state.finished(job(p, Some("s-1")).done(true, "Alles gebaut", NOW));
    let mut found = vec![
        job(p, None).asks(&question("q"), NOW).unwrap(),
        job(p, None).asks(&approval("a"), NOW).unwrap(),
        sources::red_ci(p, Some("main"), "abc", &["Tests"], Some("Grund"), NOW),
    ];
    found.extend(sources::reviews(p, &[review(3, "s3", NOW, false)], None));
    found
}

fn kinds(items: &[Item]) -> Vec<Kind> {
    items.iter().map(|i| i.kind).collect()
}

#[test]
fn jede_art_erscheint_genau_einmal_und_verschwindet_nach_der_antwort() {
    let mut state = State::default();
    let found = one_of_each(&mut state);
    // Zwei Quellen melden dasselbe.
    let twice = [found.clone(), found.clone()].concat();
    let view = state.view(twice, NOW);
    let mut seen = kinds(&view.open);
    seen.sort();
    assert_eq!(
        seen,
        [
            Kind::Question,
            Kind::Approval,
            Kind::Ci,
            Kind::Review,
            Kind::Done
        ]
    );
    assert!(view.open[0].kind.blocks() && view.open[1].kind.blocks());

    // Beantwortet, grün und gesendet: Die Quellen melden nichts mehr.
    let left = state.view(Vec::new(), NOW + 10).open;
    assert_eq!(kinds(&left), [Kind::Done]);
    state.dismiss(&left[0]).unwrap();
    assert!(state.view(Vec::new(), NOW + 20).open.is_empty());
}

#[test]
fn abhaken_geht_nur_wo_keine_arbeit_stillsteht() {
    let mut state = State::default();
    let found = one_of_each(&mut state);
    let view = state.view(found.clone(), NOW);
    for item in &view.open {
        assert_eq!(state.dismiss(item).is_err(), item.kind.blocks());
    }
    let left = state.view(found, NOW + 10).open;
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|i| i.kind.blocks()));
}

#[test]
fn schlummern_weckt_zur_rechten_zeit_und_meldet_sich_neu() {
    let mut state = State::default();
    let ask = job(Path::new("/p"), None)
        .asks(&question("q"), NOW)
        .unwrap();
    let open = state.view(vec![ask.clone()], NOW).open;
    assert_eq!(state.announce(&open, false).len(), 1);
    assert!(state.announce(&open, false).is_empty(), "nur einmal melden");

    state.snooze(&ask.id, Some(NOW + HOUR), NOW);
    let view = state.view(vec![ask.clone()], NOW + 10);
    assert!(view.open.is_empty());
    assert_eq!(view.later[0].until, NOW + HOUR);

    let view = state.view(vec![ask.clone()], NOW + HOUR);
    assert_eq!(view.open[0].at, NOW, "wartet weiter seit dem ersten Mal");
    assert_eq!(state.announce(&view.open, false).len(), 1);

    state.snooze(&ask.id, Some(NOW + 9 * HOUR), NOW + HOUR);
    state.snooze(&ask.id, None, NOW + HOUR);
    assert_eq!(state.view(vec![ask], NOW + HOUR).open.len(), 1);
}

#[test]
fn wer_hinsieht_bekommt_keine_mitteilung() {
    let mut state = State::default();
    let ask = job(Path::new("/p"), None)
        .asks(&question("q"), NOW)
        .unwrap();
    let open = state.view(vec![ask], NOW).open;
    assert!(state.announce(&open, true).is_empty());
    assert!(state.announce(&open, false).is_empty());

    let mut off = State::default();
    off.settings.desktop = false;
    let found = one_of_each(&mut off);
    let open = off.view(found, NOW).open;
    assert!(off.announce(&open, false).is_empty());
}

#[test]
fn kurzer_ausfall_eines_dienstes_meldet_nicht_doppelt() {
    let mut state = State::default();
    let ci = sources::red_ci(Path::new("/p"), None, "abc", &["Tests"], None, NOW);
    let open = state.view(vec![ci.clone()], NOW).open;
    assert_eq!(state.announce(&open, false).len(), 1);
    state.view(Vec::new(), NOW + 60);
    let later = Item {
        at: NOW + 120,
        ..ci
    };
    let open = state.view(vec![later], NOW + 120).open;
    assert_eq!(open[0].at, NOW);
    assert!(state.announce(&open, false).is_empty());
}

#[test]
fn fortgesetzte_sitzung_loest_ihr_ergebnis_ab() {
    let mut state = State::default();
    let p = Path::new("/p");
    let first = job(p, Some("s-1")).done(true, "Eins", NOW);
    state.finished(first.clone());
    let open = state.view(Vec::new(), NOW).open;
    state.announce(&open, false);
    // Neuer Auftrag in derselben Sitzung.
    state.forget(&job(p, Some("s-1")).done_id());
    assert!(state.view(Vec::new(), NOW + 1).open.is_empty());
    state.finished(job(p, Some("s-1")).done(false, "Zwei", NOW + 5));
    let open = state.view(Vec::new(), NOW + 5).open;
    assert_eq!((open.len(), open[0].reason), (1, Reason::Failed));
    assert_eq!(state.announce(&open, false).len(), 1);
}

#[test]
fn mein_produkt_sagt_was_es_braucht() {
    assert!(sources::journey(&journey(None)).is_none());
    let message = String::from("x");
    for (need, kind, reason) in [
        (Need::Confirm, Kind::Approval, Reason::Confirm),
        (
            Need::Stuck {
                tasks: vec![StuckTask {
                    id: "1".into(),
                    title: "Suche".into(),
                    reason: "rot".into(),
                    ways: Vec::new(),
                }],
            },
            Kind::Question,
            Reason::Stuck,
        ),
        (
            Need::Agent {
                message: message.clone(),
            },
            Kind::Question,
            Reason::Agent,
        ),
        (
            Need::Budget {
                message: message.clone(),
            },
            Kind::Question,
            Reason::Budget,
        ),
        (
            Need::Trust {
                message: message.clone(),
            },
            Kind::Approval,
            Reason::Trust,
        ),
        (
            Need::Secrets {
                files: vec![".env".into()],
            },
            Kind::Question,
            Reason::Secrets,
        ),
        (
            Need::Keys {
                services: vec!["Karten".into()],
            },
            Kind::Question,
            Reason::Keys,
        ),
        (Need::Overslept, Kind::Question, Reason::Overslept),
        (Need::Problem { message }, Kind::Question, Reason::Problem),
    ] {
        let item = sources::journey(&journey(Some(need))).unwrap();
        assert_eq!(
            (item.kind, item.reason, item.place),
            (kind, reason, Place::Product)
        );
    }
    // Dasselbe Problem ein zweites Mal ist eine neue Sache.
    let mut stuck = journey(Some(Need::Confirm));
    let before = sources::journey(&stuck).unwrap().id;
    stuck.note(NOW + 5, LogKind::PictureReady, "");
    assert_ne!(sources::journey(&stuck).unwrap().id, before);
    let ready = sources::product_ready(&stuck, NOW);
    assert_eq!(
        (ready.kind, ready.reason),
        (Kind::Done, Reason::ProductReady)
    );
}

fn exceeded(scope: BudgetScope) -> BudgetStop {
    BudgetStop::Exceeded(BudgetBlock {
        scope,
        unit: BudgetUnit::Usd,
        spent: 12.0,
        limit: 10.0,
    })
}

#[test]
fn budget_und_freigabe_erscheinen_je_ursache_einmal() {
    let (p, q) = (Path::new("/p"), Path::new("/q"));
    let total = |project| sources::budget(project, &exceeded(BudgetScope::Total), "2026-12", NOW);
    // Das Budget für alles hält beide Projekte an, ist aber eine Sache.
    let mut state = State::default();
    let view = state.view(vec![total(p), total(q)], NOW);
    assert_eq!(view.open.len(), 1);
    assert!(view.open[0].project.is_none());
    let own = |project| sources::budget(project, &exceeded(BudgetScope::Project), "2026-12", NOW);
    assert_ne!(own(p).id, own(q).id);
    // Beschädigte Schutzregeln halten alles an und sind kein leeres Budget.
    let halted = sources::budget(p, &BudgetStop::Damaged, "2026-12", NOW);
    assert_eq!(halted.reason, Reason::Damaged);
    assert!(halted.project.is_none());
    let message = BudgetStop::Damaged.to_string();
    let product = sources::journey(&journey(Some(Need::Budget { message }))).unwrap();
    assert_eq!(product.reason, Reason::Damaged);
    assert_ne!(
        own(p).id,
        sources::budget(p, &exceeded(BudgetScope::Project), "2027-01", NOW).id
    );

    let product = |need| sources::journey(&journey(Some(need))).unwrap();
    let budget = product(Need::Budget {
        message: "leer".into(),
    });
    let left = sources::one_cause(vec![budget.clone(), total(q), own(p), own(q)]);
    assert_eq!(left, [budget, own(q)]);
    let trust = product(Need::Trust {
        message: "neu".into(),
    });
    let files = [".mcp.json".to_string()];
    let left = sources::one_cause(vec![
        sources::trust(p, &files, NOW),
        sources::trust(q, &files, NOW),
        trust.clone(),
    ]);
    assert_eq!(left, [sources::trust(q, &files, NOW), trust]);
}

#[test]
fn nur_offene_ungesendete_pruefungen_warten() {
    let list = [
        review(1, "neu", NOW, false),
        review(1, "alt", NOW - 50, false),
        review(2, "neu", NOW, true),
        review(2, "alt", NOW - 50, false),
        review(3, "x", NOW, false),
    ];
    let ids = |open: Option<&HashSet<u64>>| -> Vec<String> {
        sources::reviews(Path::new("/p"), &list, open)
            .into_iter()
            .map(|i| i.id)
            .collect()
    };
    assert_eq!(ids(None), ["review:/p:1:neu", "review:/p:3:x"]);
    assert_eq!(ids(Some(&HashSet::from([1, 2]))), ["review:/p:1:neu"]);
}

#[test]
fn das_handy_meldet_sich_spaeter_gebuendelt_und_nur_wenn_gewollt() {
    let p = Path::new("/p");
    let ask = |id: &str| job(p, None).asks(&question(id), NOW).unwrap();
    let mut state = State::default();
    let open = state.view(vec![ask("a")], NOW).open;
    assert!(!state.push_due(&open, NOW + HOUR), "von Haus aus aus");

    state.settings.push.enabled = true;
    state.settings.push.address = "https://ntfy.sh/thema".into();
    assert!(!state.push_due(&open, NOW + HOUR), "nichts Altes nachholen");

    let open = state
        .view(vec![ask("a"), ask("b"), ask("c")], NOW + HOUR)
        .open;
    assert!(
        !state.push_due(&open, NOW + HOUR + 30),
        "erst am Rechner Zeit lassen"
    );
    assert!(state.push_due(&open, NOW + HOUR + 60));
    // Ein Fehler führt später zu einem neuen Versuch.
    state.push_result(&open, Err("aus".into()), NOW + HOUR + 60);
    assert_eq!(state.push_error.as_deref(), Some("aus"));
    assert!(!state.push_due(&open, NOW + HOUR + 90));
    assert!(state.push_due(&open, NOW + HOUR + 360));
    state.push_result(&open, Ok(()), NOW + HOUR + 360);
    assert_eq!(state.push_error, None);
    assert!(!state.push_due(&open, NOW + 9 * HOUR));
}

#[test]
fn der_hinweis_verraet_nichts() {
    let http = FakeHttp::with(vec![(200, "{}"), (200, "{}")]);
    push::send(&http, "https://ntfy.sh/thema", None, "de").unwrap();
    let request = http.request(0);
    assert_eq!(request.url, "https://ntfy.sh/thema");
    assert_eq!(
        request.headers,
        [("Title".to_string(), "DEVwerft".to_string())]
    );
    assert_eq!(request.body.as_deref(), Some("Etwas wartet auf dich."));
    push::send(&http, "https://ntfy.sh/thema", Some(" tk_1 "), "en").unwrap();
    assert!(
        http.request(1)
            .headers
            .contains(&("Authorization".into(), "Bearer tk_1".into()))
    );
    for (status, text) in [
        (403, "Zugriffsschlüssel"),
        (429, "keine weiteren"),
        (500, "500"),
    ] {
        let http = FakeHttp::with(vec![(status, "")]);
        let err = push::send(&http, "https://ntfy.sh/thema", None, "de").unwrap_err();
        assert!(err.contains(text), "{err}");
    }
    assert!(push::send(&FakeHttp::default(), "https://ntfy.sh/thema", None, "de").is_err());
}

#[test]
fn adressen_brauchen_ein_thema_und_einen_sicheren_weg() {
    for good in ["https://ntfy.sh/abc_1-2", "http://192.168.1.5:8080/abc"] {
        assert_eq!(push::check_address(good).as_deref(), Ok(good));
    }
    for bad in [
        "",
        "https://ntfy.sh",
        "https://ntfy.sh/",
        "https://ntfy.sh/a/b",
        "https://ntfy.sh/a?auth=x",
        "https://ntfy.sh/ä",
        "http://ntfy.example/abc",
        "https://u:p@ntfy.sh/abc",
    ] {
        assert!(push::check_address(bad).is_err(), "{bad}");
    }
    assert!(push::same_server("https://ntfy.sh/a", "https://NTFY.sh/b"));
    assert!(!push::same_server(
        "https://ntfy.sh/a",
        "https://ntfy.sh.evil.example/a"
    ));
    assert!(!push::same_server("https://h:1/a", "https://h:2/a"));
    assert!(!push::same_server("https://h/a", "http://h/a"));
    assert!(!push::same_server("", ""));
}

#[test]
fn mitteilungen_nennen_projekt_aber_keine_fremden_texte() {
    let mut state = State::default();
    let mut found = one_of_each(&mut state);
    for item in &mut found {
        item.project_name = "Rezepte".into();
    }
    let list = notices(&found[2..], "de");
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|n| n.title == "Rezepte"));
    assert!(
        !list
            .iter()
            .any(|n| n.body.contains("PR 3") || n.body.contains("Tests"))
    );
    assert_eq!(
        notices(&found, "en")[0].body,
        "4 things are waiting for you."
    );
    assert_eq!(notices(&found, "de").len(), 1);
    // Jeder Grund hat einen Satz in beiden Sprachen.
    use Reason::*;
    for reason in [
        AgentAsks,
        AgentWantsPermission,
        Confirm,
        Stuck,
        Agent,
        Secrets,
        Problem,
        Budget,
        Trust,
        CiRed,
        ReviewReady,
        RepliesReady,
        Finished,
        TidyReady,
        Failed,
        ProductReady,
    ] {
        let item = Item {
            reason,
            project_name: String::new(),
            ..found[0].clone()
        };
        let (de, en) = (
            notices(std::slice::from_ref(&item), "de"),
            notices(&[item], "en"),
        );
        assert_eq!(de[0].title, "DEVwerft");
        assert_ne!(de[0].body, en[0].body);
    }
}

#[test]
fn der_stand_ueberlebt_den_neustart() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("inbox.json");
    let store = InboxStore::new(&file);
    assert!(store.settings().unwrap().desktop);
    store.update(|_| ()).unwrap();
    assert!(!file.exists(), "ohne Änderung wird nichts geschrieben");
    let ask = job(Path::new("/p"), None)
        .asks(&approval("a"), NOW)
        .unwrap();
    store
        .update(|s| {
            s.finished(job(Path::new("/p"), Some("s-1")).done(true, "", NOW));
            let open = s.view(vec![ask.clone()], NOW).open;
            s.announce(&open, false);
            s.snooze(&ask.id, Some(NOW + HOUR), NOW);
        })
        .unwrap();
    let store = InboxStore::new(&file);
    let (view, fresh) = store
        .update(|s| {
            let view = s.view(vec![ask], NOW + 5);
            let fresh = s.announce(&view.open, false);
            (view, fresh)
        })
        .unwrap();
    assert_eq!((view.open.len(), view.later.len(), fresh.len()), (1, 1, 0));
    std::fs::write(&file, "{kaputt").unwrap();
    assert!(store.settings().unwrap().desktop);
}

#[test]
fn altes_wird_vergessen_und_fertiges_begrenzt() {
    let mut state = State::default();
    let p = Path::new("/p");
    let ci = sources::red_ci(p, None, "abc", &["T"], None, NOW);
    let open = state.view(vec![ci.clone()], NOW).open;
    state.announce(&open, false);
    state.view(Vec::new(), NOW + 40 * 24 * HOUR);
    let open = state.view(vec![ci], NOW + 40 * 24 * HOUR).open;
    assert_eq!(state.announce(&open, false).len(), 1);
    for n in 0..120 {
        state.finished(job(p, Some(&format!("s-{n}"))).done(true, "", NOW));
    }
    assert_eq!(state.view(Vec::new(), NOW).open.len(), 100);
}

#[test]
fn lokales_modell_meldet_ergebnis_ohne_projekt() {
    let ready = sources::local_model("qwen", "Qwen", None, NOW);
    assert_eq!(
        (ready.kind, ready.reason, ready.place, ready.project.clone()),
        (Kind::Done, Reason::ModelReady, Place::Models, None)
    );
    let failed = sources::local_model("qwen", "Qwen", Some("Netz weg"), NOW);
    assert_eq!(
        (failed.reason, failed.detail.as_str(), failed.id.as_str()),
        (Reason::ModelFailed, "Netz weg", ready.id.as_str())
    );
}

#[test]
fn an_der_nutzungsgrenze_ist_nichts_gescheitert() {
    let mut state = State::default();
    let project = Path::new("/p");
    state.finished(job(project, Some("s1")).limited("You've hit your limit", 10));
    let open = state.view(Vec::new(), 11).open;
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].reason, Reason::LimitReached);
    // Wer sie öffnet oder etwas vormerkt, hat sich gekümmert.
    state.dismiss(&open[0]).unwrap();
    assert!(state.view(Vec::new(), 12).open.is_empty());
}

#[test]
fn nach_einem_neustart_steht_da_was_offen_blieb() {
    let project = Path::new("/p");
    let job = job(project, Some("s1"));
    let cut = job.cut_off(None, 10);
    assert_eq!((cut.reason, cut.kind), (Reason::CutOff, Kind::Done));
    assert_eq!((cut.id.as_str(), cut.at), ("done:s1", 10));
    assert_eq!(cut.detail, "");
    let asked = job.cut_off(Some(&question("q")), 10);
    assert_eq!(asked.reason, Reason::Unanswered);
    assert_eq!(asked.detail, "Welche Datenbank?");
    // Eine Antwort ginge ins Leere, der Agent läuft nicht mehr.
    assert!(asked.ask.is_none());
    assert_eq!(job.cut_off(Some(&approval("a")), 10).detail, "cargo test");
    let bare = SessionEvent::Approval {
        request_id: "b".into(),
        tool: "Bash".into(),
        detail: String::new(),
        reason: None,
    };
    assert_eq!(job.cut_off(Some(&bare), 10).detail, "Bash");

    // Der Mensch darf es dabei belassen.
    let mut state = State::default();
    state.finished(asked);
    let open = state.view(Vec::new(), 11).open;
    state.dismiss(&open[0]).unwrap();
    assert!(state.view(Vec::new(), 12).open.is_empty());
}

#[test]
fn ergebnisse_von_automationen() {
    use devwerft_core::automation::{
        AutomationStore, Cause, Claim, Draft, Limits, Moment, Outcome, RunStatus, Times, Trigger,
    };
    let dir = tempfile::tempdir().unwrap();
    let store = AutomationStore::new(&dir.path().join("a.json"));
    let now = Moment::now();
    let draft = Draft {
        project: "/p".into(),
        name: "Morgens".into(),
        task: "Berichte".into(),
        trigger: Trigger::Schedule(Times {
            days: vec![0],
            hour: 9,
            minute: 0,
        }),
        harness: HarnessKind::Claude,
        autonomy: Autonomy::ReadOnly,
        limits: Limits::default(),
    };
    let id = store.create(draft, now).unwrap().id;
    let Claim::Run(found, mut run) = store.claim_trial(&id, None, now).unwrap() else {
        panic!()
    };
    assert_eq!(sources::automation(&found, &run), None, "läuft noch");
    run.outcome = Outcome {
        report: "Alles gut.".into(),
        ..Outcome::default()
    };
    for (status, reason) in [
        (RunStatus::Done, Some(Reason::Finished)),
        (RunStatus::Failed, Some(Reason::Failed)),
        (RunStatus::Interrupted, Some(Reason::Interrupted)),
        (RunStatus::Cancelled, None),
    ] {
        run.status = status;
        let item = sources::automation(&found, &run);
        assert_eq!(item.as_ref().map(|i| i.reason), reason);
        if let Some(item) = item {
            assert_eq!((item.place, item.kind), (Place::Automation, Kind::Done));
            assert_eq!(
                (item.subject.as_str(), item.detail.as_str()),
                ("Morgens", "Alles gut.")
            );
            assert_eq!(item.id, format!("done:automation:{id}"));
            assert_eq!(item.record.as_deref(), Some(id.as_str()));
        }
    }
    // Zwei Issues sind zwei Ergebnisse.
    run.cause = Cause::Issue;
    run.status = RunStatus::Done;
    let item = sources::automation(&found, &run).unwrap();
    assert_eq!(item.id, format!("done:automation:{}", run.id));
    // Der Bericht der letzten Pflege genügt.
    run.cause = Cause::Care;
    let item = sources::automation(&found, &run).unwrap();
    assert_eq!(item.id, format!("done:automation:{id}"));
}

#[test]
fn ein_gesperrtes_konto_erscheint_einmal_je_agent_und_laesst_sich_abhaken() {
    use devwerft_core::harness::HarnessKind;
    use devwerft_core::logins::{Barred, Login, rule_for};

    let barred = Barred {
        harness: HarnessKind::Kimi,
        login: Login::KimiPlan,
        rule: rule_for(HarnessKind::Kimi, Login::KimiPlan),
    };
    let item = sources::account(&barred, NOW);
    assert_eq!((item.reason, item.place), (Reason::Account, Place::Models));
    assert!(!item.kind.blocks() && item.detail.contains("Kimi-Abo"));

    let mut state = State::default();
    let twice = vec![item.clone(), item.clone()];
    assert_eq!(state.view(twice.clone(), NOW).open.len(), 1);
    // Der Mensch darf es dabei belassen.
    state.dismiss(&item).unwrap();
    assert!(state.view(twice, NOW + 60).open.is_empty());
}

#[test]
fn an_der_grenze_wartet_nur_was_noch_offen_ist() {
    let project = Path::new("/projekt");
    let mut state = State::default();
    state.finished(job(project, Some("s1")).limited("You've hit your limit", NOW));
    state.finished(job(project, Some("s2")).limited("You've hit your limit", NOW));
    state.finished(job(project, Some("s3")).done(true, "Fertig", NOW));
    let ids = |state: &State| -> Vec<_> { state.limited().map(|i| i.id.clone()).collect() };
    assert_eq!(ids(&state), ["done:s1", "done:s2"]);
    let view = state.view(Vec::new(), NOW);
    let first = view.open.iter().find(|i| i.id == "done:s1").unwrap();
    state.dismiss(first).unwrap();
    assert_eq!(ids(&state), ["done:s2"]);
}
