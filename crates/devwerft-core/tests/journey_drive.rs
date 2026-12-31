//! Der Weg von der Idee zum Produkt, ohne Agent und Git (ADR-0039).

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use devwerft_core::care::Severity;
use devwerft_core::ciwatch::FailedCheck;
use devwerft_core::harness::HarnessKind;
use devwerft_core::journey::{
    Alarm, Billing, Builder, Built, CARE_EVERY, Crew, Estimate, Facts, Feature, Gap, Hours,
    Inspection, Journey, JourneyStore, LogKind, MAX_ATTEMPTS, MendReport, Mending, Need,
    NewJourney, Problem, ProductPicture, Stage, Status, StuckTask, TaskRef, TimeOfDay, Trouble,
    WaitReason, Way, drive, open_for_ideas, should_run,
};
use devwerft_core::takeover::Found;
use devwerft_core::uptime::Fault;

const NOW: i64 = 1_000_000;

fn picture() -> ProductPicture {
    ProductPicture {
        title: "Rezeptbuch".into(),
        summary: "Sammelt Rezepte.".into(),
        features: vec![Feature {
            title: "Anlegen".into(),
            detail: String::new(),
        }],
        ..ProductPicture::default()
    }
}

fn journey(trust: bool) -> Journey {
    Journey::new(
        NewJourney {
            project: "/p".into(),
            name: "Rezepte".into(),
            idea: "Rezeptbuch".into(),
            harness: HarnessKind::Claude,
            language: "de".into(),
            trust,
            hooks: false,
            helper: None,
        },
        "main",
        NOW,
    )
}

/// Eine Mannschaft nach Drehbuch. Ohne Vorgabe gelingt alles.
#[derive(Default)]
struct Script {
    calls: Vec<String>,
    tasks: VecDeque<TaskRef>,
    parked: Vec<StuckTask>,
    build: VecDeque<Result<(), Trouble>>,
    diagnose: VecDeque<Result<&'static str, Trouble>>,
    split: VecDeque<Result<usize, Trouble>>,
    advise: VecDeque<Result<(), Trouble>>,
    inspect: VecDeque<Vec<Problem>>,
    barriers: VecDeque<Vec<&'static str>>,
    smooth: VecDeque<Result<(), Trouble>>,
    unchecked: Vec<String>,
    gaps: Vec<Gap>,
    repair: VecDeque<Result<(), Trouble>>,
    plan: VecDeque<Result<usize, Trouble>>,
    polish: usize,
    update: VecDeque<Result<bool, Trouble>>,
    budget: Option<String>,
    settle: Option<Trouble>,
    commits: u32,
    planned: u32,
    cents: Option<u64>,
    keys: Vec<String>,
    mend: VecDeque<Result<(), Trouble>>,
}

impl Script {
    fn commit(&mut self, summary: &str) -> Built {
        self.commits += 1;
        Built {
            commit: format!("c{}", self.commits),
            summary: summary.into(),
            light: None,
        }
    }

    fn enqueue(&mut self, count: usize) {
        for _ in 0..count {
            self.planned += 1;
            self.tasks.push_back(TaskRef {
                id: format!("T-{}", self.planned),
                title: format!("Aufgabe {}", self.planned),
            });
        }
    }

    fn count(&self, name: &str) -> usize {
        self.calls.iter().filter(|c| c.starts_with(name)).count()
    }
}

impl Crew for Script {
    fn forecast(&mut self, journey: &Journey) -> Option<Estimate> {
        let by = Builder {
            harness: journey.harness,
            model: Some("modell".into()),
            billing: Billing::Unknown,
            thrift: journey.thrift,
        };
        Some(journey.estimate(&by, &[]))
    }
    fn open_keys(&mut self, _: &Journey) -> Vec<String> {
        self.keys.clone()
    }
    fn spent(&mut self, _: &Journey) -> Option<u64> {
        self.cents
    }
    fn allowance(&mut self) -> Result<(), Trouble> {
        self.budget
            .clone()
            .map_or(Ok(()), |b| Err(Trouble::Budget(b)))
    }
    fn settle(&mut self, _: &Journey) -> Result<bool, Trouble> {
        self.settle.clone().map_or(Ok(false), Err)
    }
    fn picture(&mut self, _: &Journey) -> Result<ProductPicture, Trouble> {
        self.calls.push("picture".into());
        Ok(picture())
    }
    fn plan(&mut self, journey: &Journey, wish: Option<&str>) -> Result<usize, Trouble> {
        let who = journey.cover.map_or(String::new(), |k| format!("{k:?} "));
        self.calls
            .push(format!("plan {who}{}", wish.unwrap_or("-")));
        let count = self.plan.pop_front().unwrap_or(Ok(2))?;
        self.enqueue(count);
        Ok(count)
    }
    fn next_task(&mut self) -> Result<Option<TaskRef>, Trouble> {
        Ok(self.tasks.front().cloned())
    }
    fn build(
        &mut self,
        _: &Journey,
        task: &TaskRef,
        hint: Option<&str>,
        by: Option<HarnessKind>,
    ) -> Result<Built, Trouble> {
        let who = by.map_or(String::new(), |kind| format!("{kind:?} "));
        self.calls
            .push(format!("build {} {who}{}", task.id, hint.unwrap_or("-")));
        self.build.pop_front().unwrap_or(Ok(()))?;
        self.tasks.pop_front();
        Ok(self.commit(&task.title))
    }
    fn diagnose(&mut self, _: &Journey, task: &TaskRef, _: &[String]) -> Result<String, Trouble> {
        self.calls.push(format!("diagnose {}", task.id));
        let found = self.diagnose.pop_front().unwrap_or(Ok("Falscher Ansatz"))?;
        Ok(found.into())
    }
    fn split(&mut self, _: &Journey, task: &TaskRef, _: &[String]) -> Result<Vec<String>, Trouble> {
        self.calls.push(format!("split {}", task.id));
        let count = self.split.pop_front().unwrap_or(Ok(0))?;
        if count == 0 {
            return Ok(Vec::new());
        }
        self.tasks.pop_front();
        let parts: Vec<TaskRef> = (1..=count)
            .map(|nr| TaskRef {
                id: format!("{}.{nr}", task.id),
                title: format!("Teil {nr}"),
            })
            .collect();
        for part in parts.iter().rev() {
            self.tasks.push_front(part.clone());
        }
        Ok(parts.into_iter().map(|part| part.id).collect())
    }
    fn advise(&mut self, _: &Journey, task: &TaskRef, _: &[String]) -> Result<Vec<Way>, Trouble> {
        self.calls.push(format!("advise {}", task.id));
        self.advise.pop_front().unwrap_or(Ok(()))?;
        let way = |title: &str| Way {
            title: title.into(),
            order: format!("Auftrag: {title}"),
        };
        Ok(vec![way("Ohne Fotos"), way("Nur eine Liste")])
    }
    fn park(&mut self, task: &TaskRef, reason: &str) -> Result<(), Trouble> {
        self.calls.push(format!("park {}", task.id));
        self.tasks.pop_front();
        self.parked.push(StuckTask {
            id: task.id.clone(),
            title: task.title.clone(),
            reason: reason.into(),
            ways: Vec::new(),
        });
        Ok(())
    }
    fn parked(&mut self) -> Result<Vec<StuckTask>, Trouble> {
        Ok(self.parked.clone())
    }
    fn inspect(&mut self, _: &Journey) -> Result<Inspection, Trouble> {
        self.calls.push("inspect".into());
        Ok(Inspection {
            problems: self.inspect.pop_front().unwrap_or_default(),
            barriers: self
                .barriers
                .pop_front()
                .unwrap_or_default()
                .into_iter()
                .map(|name| FailedCheck {
                    name: name.into(),
                    ..FailedCheck::default()
                })
                .collect(),
            unchecked: self.unchecked.clone(),
            facts: Facts {
                gaps: self.gaps.clone(),
                ..Facts::default()
            },
            ..Inspection::default()
        })
    }
    fn repair(&mut self, _: &Journey, problems: &[FailedCheck]) -> Result<Built, Trouble> {
        let earlier = problems.get(1).and_then(|p| p.excerpt.as_deref());
        let earlier = earlier.map_or(String::new(), |text| format!(" {text}"));
        self.calls
            .push(format!("repair {}{earlier}", problems[0].name));
        self.repair.pop_front().unwrap_or(Ok(()))?;
        Ok(self.commit("repariert"))
    }
    fn smooth(
        &mut self,
        _: &Journey,
        barriers: &[FailedCheck],
        hint: Option<&str>,
    ) -> Result<Built, Trouble> {
        let names: Vec<&str> = barriers.iter().map(|b| b.name.as_str()).collect();
        let hint = hint.unwrap_or("-");
        self.calls
            .push(format!("smooth {} {hint}", names.join("+")));
        self.smooth.pop_front().unwrap_or(Ok(()))?;
        Ok(self.commit("bedienbar"))
    }
    fn mend_fault(&mut self, _: &Journey, mending: &Mending) -> Result<Built, Trouble> {
        let hint = mending.hint.as_deref().unwrap_or("-");
        self.calls.push(format!("mend {} {hint}", mending.title()));
        self.mend.pop_front().unwrap_or(Ok(()))?;
        Ok(self.commit("behoben"))
    }
    fn polish(&mut self, _: &Journey) -> Result<usize, Trouble> {
        self.calls.push("polish".into());
        let count = self.polish;
        self.enqueue(count);
        Ok(count)
    }
    fn update(&mut self, _: &Journey) -> Result<Option<Built>, Trouble> {
        self.calls.push("update".into());
        match self.update.pop_front().unwrap_or(Ok(false))? {
            true => Ok(Some(self.commit("Bausteine aktualisiert"))),
            false => Ok(None),
        }
    }
}

fn run(journey: &mut Journey, crew: &mut Script) {
    run_at(journey, crew, NOW);
}

fn run_at(journey: &mut Journey, crew: &mut Script, now: i64) {
    let cancel = AtomicBool::new(false);
    drive(journey, crew, &cancel, &|| now, &mut |j| {
        let inbox = std::mem::take(&mut j.inbox);
        j.wishes.extend(inbox);
    });
}

fn kinds(journey: &Journey) -> Vec<LogKind> {
    journey.log.iter().rev().map(|e| e.kind).collect()
}

#[test]
fn von_der_idee_bis_zum_fertigen_produkt_mit_einem_einzigen_halt() {
    let mut j = journey(false);
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Confirm);
    assert_eq!(j.needs(), Some(&Need::Confirm));
    assert_eq!(crew.calls, ["picture"]);
    assert!(!should_run(&j, NOW + CARE_EVERY));

    j.confirm(picture(), NOW);
    run(&mut j, &mut crew);
    assert_eq!(
        crew.calls,
        [
            "picture",
            "plan -",
            "build T-1 -",
            "build T-2 -",
            "inspect",
            "polish"
        ]
    );
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
    assert!(j.released && j.polished);
    assert_eq!(j.savepoints.len(), 2);
    assert_eq!(j.savepoints[0].commit, "c2");
    assert_eq!(
        kinds(&j),
        [
            LogKind::Started,
            LogKind::PictureReady,
            LogKind::Confirmed,
            LogKind::Planned,
            LogKind::TaskDone,
            LogKind::TaskDone,
            LogKind::Finished,
        ]
    );
}

#[test]
fn mit_vertrauen_ganz_ohne_halt_und_feinschliff_nur_einmal() {
    let mut j = journey(true);
    let mut crew = Script {
        polish: 1,
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert_eq!(crew.count("build"), 3);
    assert_eq!(crew.count("polish"), 1);
    assert_eq!(crew.count("inspect"), 2);
}

#[test]
fn gescheiterte_aufgabe_bekommt_den_grund_mit_und_haelt_andere_nicht_auf() {
    let mut j = journey(true);
    let fail = || Err(Trouble::Failed("Tests rot".into()));
    let mut crew = Script {
        build: VecDeque::from([fail(), fail(), fail()]),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(
        short(&crew),
        [
            "picture",
            "plan",
            "build T-1",
            "diagnose T-1",
            "build T-1",
            "split T-1",
            "build T-1",
            "advise T-1",
            "park T-1",
            "build T-2"
        ]
    );
    let builds = builds(&crew);
    assert_eq!(builds[0], "build T-1 -");
    assert!(builds[1].contains("Tests rot") && builds[1].contains("Falscher Ansatz"));
    assert!(builds[2].contains("last attempt"));
    assert_ne!(builds[1], builds[2]);
    let Some(Need::Stuck { tasks }) = j.needs().cloned() else {
        panic!("{:?}", j.status)
    };
    assert_eq!(tasks[0].id, "T-1");
    let titles: Vec<&str> = tasks[0].ways.iter().map(|w| w.title.as_str()).collect();
    assert_eq!(titles, ["Ohne Fotos", "Nur eine Liste"]);

    // Der Mensch wählt einen Vorschlag, danach läuft es bis zum Ende.
    give_back(&mut crew);
    j.retry(&["T-1".into()], "", &[("T-1".into(), 1)].into(), None);
    run(&mut j, &mut crew);
    let last = self::builds(&crew).pop().unwrap();
    assert!(last.contains("Auftrag: Nur eine Liste") && last.contains("Tests rot"));
    assert_eq!(j.stage, Stage::Live);
    assert!(j.struggles.is_empty());
}

fn fail() -> Result<(), Trouble> {
    Err(Trouble::Failed("Tests rot".into()))
}

fn failing(times: usize) -> Script {
    Script {
        build: std::iter::repeat_with(fail).take(times).collect(),
        ..Script::default()
    }
}

/// Die zurückgestellte Aufgabe steht wieder im Plan.
fn give_back(crew: &mut Script) {
    for task in std::mem::take(&mut crew.parked) {
        crew.tasks.push_back(TaskRef {
            id: task.id,
            title: task.title,
        });
    }
}

/// Aufrufe ohne den Hinweis.
fn short(crew: &Script) -> Vec<String> {
    let two = |call: &String| call.split(' ').take(2).collect::<Vec<_>>().join(" ");
    let calls = crew.calls.iter().map(two);
    calls.map(|c| c.trim_end_matches(" -").into()).collect()
}

fn builds(crew: &Script) -> Vec<String> {
    let calls = crew.calls.iter().filter(|c| c.starts_with("build"));
    calls.cloned().collect()
}

#[test]
fn zerlegt_kommt_ans_ziel_ohne_den_menschen() {
    let mut j = journey(true);
    let mut crew = failing(2);
    crew.split.push_back(Ok(2));
    run(&mut j, &mut crew);
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
    assert_eq!(
        short(&crew)[5..9],
        ["split T-1", "build T-1.1", "build T-1.2", "build T-2"]
    );
    assert!(kinds(&j).contains(&LogKind::TaskSplit));
    assert!(j.struggles.is_empty());
}

#[test]
fn ein_anderer_agent_uebernimmt_nur_mit_erlaubnis() {
    let mut j = journey(true);
    j.helper = Some(HarnessKind::Codex);
    let mut crew = failing(2);
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    let who: Vec<bool> = builds(&crew).iter().map(|b| b.contains("Codex")).collect();
    assert_eq!(who, [false, false, true, false]);
    let took = j.log.iter().find(|e| e.kind == LogKind::HelperTook);
    assert_eq!(took.unwrap().detail, "Codex");

    // Der eigene Agent ist keine Vertretung.
    let mut j = journey(true);
    j.helper = Some(HarnessKind::Claude);
    let mut crew = failing(2);
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert!(!kinds(&j).contains(&LogKind::HelperTook));
}

#[test]
fn auf_wunsch_uebernimmt_ein_anderer_agent_alle_weiteren_versuche() {
    let mut j = journey(true);
    let mut crew = failing(3);
    run(&mut j, &mut crew);
    give_back(&mut crew);
    crew.build = [fail()].into();
    let by = Some(HarnessKind::Codex);
    j.retry(&["T-1".into()], "Blau", &Default::default(), by);
    run(&mut j, &mut crew);
    let late = &builds(&crew)[4..];
    assert_eq!(late.len(), 2);
    assert!(
        late.iter()
            .all(|b| b.contains("Codex") && b.contains("Blau"))
    );
    assert_eq!(j.stage, Stage::Live);
    assert_eq!(j.helper, None, "gilt nur für diesen Schritt");
}

#[test]
fn faellt_der_andere_agent_aus_baut_der_eigene_weiter() {
    for away in [
        Trouble::Agent("Not logged in".into()),
        Trouble::Limit("usage limit".into()),
    ] {
        let mut j = journey(true);
        j.helper = Some(HarnessKind::Codex);
        let mut crew = failing(2);
        crew.build.push_back(Err(away));
        run(&mut j, &mut crew);
        assert_eq!(j.stage, Stage::Live, "{:?}", j.status);
        assert!(kinds(&j).contains(&LogKind::HelperAway));
        let own = &builds(&crew)[3];
        assert!(!own.contains("Codex") && own.contains("last attempt"));
    }
}

#[test]
fn unterbrochene_hilfe_geht_an_derselben_stelle_weiter() {
    let limit = || Trouble::Limit("usage limit".into());
    let mut j = journey(true);
    let mut crew = failing(3);
    crew.diagnose.push_back(Err(limit()));
    crew.split.push_back(Err(limit()));
    crew.advise.push_back(Err(limit()));
    let mut now = NOW;
    for _ in 0..3 {
        run_at(&mut j, &mut crew, now);
        let Status::Waiting { until, .. } = j.status else {
            panic!("{:?}", j.status)
        };
        now = until;
        // Der Stand übersteht auch einen Neustart.
        j = serde_json::from_str(&serde_json::to_string(&j).unwrap()).unwrap();
    }
    run_at(&mut j, &mut crew, now);
    assert!(matches!(j.needs(), Some(Need::Stuck { .. })));
    let count = |name| (crew.count(name), crew.count("build T-1"));
    assert_eq!(count("diagnose"), (2, 3));
    assert_eq!(count("split"), (2, 3));
    assert_eq!(count("advise"), (2, 3));
    assert_eq!(crew.count("park"), 1);
}

#[test]
fn ohne_ergebnis_der_hilfe_geht_es_trotzdem_weiter() {
    let none = || Trouble::Failed("unlesbar".into());
    let mut j = journey(true);
    let mut crew = failing(3);
    crew.diagnose.push_back(Err(none()));
    crew.split.push_back(Err(none()));
    crew.advise.push_back(Err(none()));
    run(&mut j, &mut crew);
    let builds = builds(&crew);
    assert_eq!(builds.len(), MAX_ATTEMPTS as usize + 1);
    assert_ne!(builds[1], builds[2]);
    let Some(Need::Stuck { tasks }) = j.needs() else {
        panic!("{:?}", j.status)
    };
    assert_eq!(tasks[0].ways.len(), 2);
    assert_ne!(tasks[0].ways[0].title, tasks[0].ways[1].title);
}

#[test]
fn hinweise_aus_frueheren_fassungen_gehen_nicht_verloren() {
    let mut j = journey(true);
    j.hints.insert("T-1".into(), "Nimm Blau".into());
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    assert!(builds(&crew)[0].contains("Nimm Blau"));
    assert!(j.hints.is_empty());
}

#[test]
fn die_naechste_reparatur_kennt_den_letzten_fehlschlag() {
    let mut j = journey(true);
    let broken = || vec![Problem::blocking("Tests", "rot")];
    let mut crew = Script {
        inspect: [broken(), broken()].into(),
        repair: [fail()].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    let repairs: Vec<&String> = crew
        .calls
        .iter()
        .filter(|c| c.starts_with("repair"))
        .collect();
    assert_eq!(repairs.len(), 2);
    assert!(!repairs[0].contains("Tests rot") && repairs[1].contains("Tests rot"));
    assert_eq!(j.stage, Stage::Live);
    assert!(j.hints.is_empty());
}

#[test]
fn nutzungsgrenze_wartet_immer_laenger_und_macht_von_selbst_weiter() {
    let mut j = journey(true);
    let limit = || Err(Trouble::Limit("usage limit".into()));
    let mut crew = Script {
        build: VecDeque::from([limit(), limit()]),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    let Status::Waiting { until, reason } = j.status else {
        panic!("{:?}", j.status)
    };
    assert_eq!((until, reason), (NOW + 300, WaitReason::Limit));
    assert!(!should_run(&j, until - 1));
    assert!(should_run(&j, until));
    run_at(&mut j, &mut crew, until);
    assert!(matches!(j.status, Status::Waiting { until: u, .. } if u == until + 900));
    run_at(&mut j, &mut crew, until + 900);
    assert_eq!(j.stage, Stage::Live);
    assert_eq!(j.waits, 0);
    // Warten zählt nicht als Fehlversuch und steht nur einmal im Verlauf.
    assert_eq!(
        kinds(&j).iter().filter(|k| **k == LogKind::Waiting).count(),
        1
    );
    assert_eq!(crew.count("park"), 0);
}

#[test]
fn sagt_der_agent_wann_es_weitergeht_wird_vorher_nicht_probiert() {
    let mut j = journey(true);
    let message = "You've hit your usage limit. Try again in 3 hours.";
    let mut crew = Script {
        build: VecDeque::from([Err(Trouble::Limit(message.into()))]),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    let free = NOW + 3 * 60 * 60 + 60;
    assert!(matches!(j.status, Status::Waiting { until, .. } if until == free));
    run_at(&mut j, &mut crew, free);
    assert_eq!(j.stage, Stage::Live);
}

fn limit(text: &str) -> Trouble {
    Trouble::Limit(format!("You've hit your usage limit. {text}"))
}

/// Erlaubt Codex als Vertretung.
fn with_codex() -> Journey {
    let mut j = journey(true);
    j.helper = Some(HarnessKind::Codex);
    j
}

fn until(journey: &Journey) -> i64 {
    match journey.status {
        Status::Waiting {
            until,
            reason: WaitReason::Limit,
        } => until,
        ref other => panic!("{other:?}"),
    }
}

const HOUR: i64 = 60 * 60;

#[test]
fn an_der_nutzungsgrenze_springt_die_vertretung_fuer_ganze_schritte_ein() {
    let mut j = with_codex();
    let mut crew = Script {
        plan: [Err(limit("Try again in 3 hours."))].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
    assert_eq!(
        crew.calls[1..5],
        [
            "plan -",
            "plan Codex -",
            "build T-1 Codex -",
            "build T-2 Codex -"
        ]
    );
    let took: Vec<&str> = j
        .log
        .iter()
        .filter(|e| e.kind == LogKind::CoverTook)
        .map(|e| e.detail.as_str())
        .collect();
    assert_eq!(took, ["Codex"]);
    assert!(!kinds(&j).contains(&LogKind::Waiting));

    // Sobald der eigene Agent wieder frei ist, macht er weiter.
    j.wishes.push("Suche".into());
    run_at(&mut j, &mut crew, NOW + 4 * HOUR);
    assert!(crew.calls.contains(&"plan Suche".to_string()));
    assert!(!builds(&crew).last().unwrap().contains("Codex"));
    assert!(kinds(&j).contains(&LogKind::CoverEnded));
    assert!(j.away.is_empty(), "{:?}", j.away);
}

#[test]
fn stehen_beide_an_der_grenze_zaehlt_der_fruehere_zeitpunkt() {
    for (own, other, first) in [
        ("Try again in 3 hours.", "Try again in 1 hour.", "Codex"),
        ("Try again in 1 hour.", "Try again in 3 hours.", "-"),
    ] {
        let mut j = with_codex();
        let mut crew = Script {
            build: [Err(limit(own)), Err(limit(other))].into(),
            ..Script::default()
        };
        run(&mut j, &mut crew);
        let free = until(&j);
        assert_eq!(free, NOW + HOUR + 60);
        assert!(kinds(&j).contains(&LogKind::CoverAway));

        // Ein Neustart davor probiert es nicht vorzeitig.
        j.status = Status::Working;
        run_at(&mut j, &mut crew, NOW + 60);
        assert_eq!((until(&j), builds(&crew).len()), (free, 2));

        run_at(&mut j, &mut crew, free);
        assert_eq!(j.stage, Stage::Live);
        assert!(builds(&crew)[2].contains(first), "{:?}", builds(&crew));
        assert_eq!(crew.count("park"), 0);
    }
}

#[test]
fn eine_unbrauchbare_vertretung_haelt_nur_bis_zum_eigenen_agenten_auf() {
    let mut j = with_codex();
    let mut crew = Script {
        build: [
            Err(limit("Try again in 3 hours.")),
            Err(Trouble::Agent("Not logged in".into())),
        ]
        .into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(until(&j), NOW + 3 * HOUR + 60);
    let reason = j.away[&HarnessKind::Codex].reason.as_deref();
    assert_eq!(reason, Some("Not logged in"));

    // Nach der Anmeldung genügt es, sie noch einmal zu erlauben.
    assert!(j.cover_with(Some(HarnessKind::Codex), NOW + 60));
    run_at(&mut j, &mut crew, NOW + 60);
    assert_eq!(j.stage, Stage::Live);
    assert!(builds(&crew)[2].contains("Codex"));
}

#[test]
fn der_vorschlag_auf_der_wartekarte_beendet_die_pause() {
    let mut j = journey(true);
    let mut crew = Script {
        build: [Err(limit("Try again in 3 hours."))].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    let free = until(&j);
    assert!(!j.cover_with(None, NOW));
    assert!(
        !j.cover_with(Some(HarnessKind::Claude), NOW),
        "kein anderer"
    );
    assert_eq!(until(&j), free);
    // Eine Pause aus einer früheren Fassung kennt nur den Zeitpunkt.
    j.away.clear();
    assert!(j.cover_with(Some(HarnessKind::Codex), NOW));
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert!(builds(&crew)[1..].iter().all(|b| b.contains("Codex")));
    // Ohne Pause ändert sich nur die Erlaubnis.
    assert!(!j.cover_with(None, NOW));
    assert_eq!((j.helper, &j.status), (None, &Status::Idle));
}

#[test]
fn wer_die_erlaubnis_zuruecknimmt_wartet_wieder() {
    let mut j = with_codex();
    let mut crew = Script {
        build: [Err(limit("Try again in 3 hours."))].into(),
        ..Script::default()
    };
    drive(
        &mut j,
        &mut crew,
        &AtomicBool::new(false),
        &|| NOW,
        &mut |j| {
            if j.savepoints.len() == 1 {
                j.helper = None;
            }
        },
    );
    assert_eq!(until(&j), NOW + 3 * HOUR + 60);
    assert_eq!(builds(&crew).len(), 2);
}

#[test]
fn eine_grenze_verbraucht_keine_reparatur() {
    let mut j = with_codex();
    let broken = || vec![Problem::blocking("Tests", "rot")];
    let mut crew = Script {
        inspect: vec![broken(); 4].into(),
        repair: [Err(limit("Try again in 3 hours.")), fail(), fail()].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(crew.count("repair"), MAX_ATTEMPTS as usize + 1);
    assert_eq!(j.stage, Stage::Live, "{:?}", j.status);
}

#[test]
fn wer_schon_einspringt_ist_kein_anderer_agent_mehr() {
    let mut j = with_codex();
    let mut crew = failing(2);
    crew.build.push_front(Err(limit("Try again in 3 hours.")));
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert!(!kinds(&j).contains(&LogKind::HelperTook));
}

#[test]
fn was_nur_der_mensch_loesen_kann_wird_gesagt() {
    type Expected = fn(&Need) -> bool;
    let cases: [(Script, Expected); 4] = [
        (
            Script {
                budget: Some("aufgebraucht".into()),
                ..Script::default()
            },
            |n| matches!(n, Need::Budget { .. }),
        ),
        (
            Script {
                plan: VecDeque::from([Err(Trouble::Agent("not logged in".into()))]),
                ..Script::default()
            },
            |n| matches!(n, Need::Agent { .. }),
        ),
        (
            Script {
                settle: Some(Trouble::Secrets(vec![".env".into()])),
                ..Script::default()
            },
            |n| matches!(n, Need::Secrets { files } if files[0] == ".env"),
        ),
        (
            Script {
                plan: (0..3)
                    .map(|_| Err(Trouble::Failed("unlesbar".into())))
                    .collect(),
                ..Script::default()
            },
            |n| matches!(n, Need::Problem { message } if message == "unlesbar"),
        ),
    ];
    for (mut crew, expected) in cases {
        let mut j = journey(true);
        run(&mut j, &mut crew);
        assert!(expected(j.needs().expect("braucht den Menschen")));
        assert!(!should_run(&j, i64::MAX));
    }
}

#[test]
fn netzfehler_wartet_kurz() {
    let mut j = journey(true);
    let mut crew = Script {
        plan: VecDeque::from([Err(Trouble::Network("weg".into()))]),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(
        j.status,
        Status::Waiting {
            until: NOW + 60,
            reason: WaitReason::Network
        }
    );
}

#[test]
fn anhalten_und_fortsetzen() {
    let mut j = journey(true);
    let mut crew = Script::default();
    let cancel = AtomicBool::new(false);
    let syncs = Cell::new(0);
    drive(&mut j, &mut crew, &cancel, &|| NOW, &mut |_| {
        syncs.set(syncs.get() + 1);
        if syncs.get() == 3 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(j.status, Status::Paused);
    assert_eq!(j.stage, Stage::Build);
    assert!(!should_run(&j, i64::MAX));
    j.resume();
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert_eq!(crew.count("picture"), 1);
}

#[test]
fn endkontrolle_repariert_und_fragt_erst_nach_drei_versuchen() {
    let red = || vec![Problem::blocking("Tests", "kaputt")];
    let mut j = journey(true);
    let mut crew = Script {
        inspect: VecDeque::from([red(), red()]),
        repair: VecDeque::from([Err(Trouble::Failed("x".into())), Ok(())]),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert_eq!(crew.count("repair"), 2);

    let mut j = journey(true);
    let mut crew = Script {
        inspect: (0..10).map(|_| red()).collect(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(crew.count("repair"), MAX_ATTEMPTS as usize);
    assert!(matches!(j.needs(), Some(Need::Problem { message }) if message == "Tests"));
    assert_eq!(j.stage, Stage::Check);
}

#[test]
fn unloesbare_schwachstelle_haelt_nicht_auf_wird_aber_genannt() {
    let hole = || {
        let mut p = Problem::blocking("Sicherheitslücke in x", "alt");
        p.blocking = false;
        vec![p]
    };
    let mut j = journey(true);
    let mut crew = Script {
        inspect: (0..20).map(|_| hole()).collect(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert_eq!(j.known, ["Sicherheitslücke in x"]);
    assert!(kinds(&j).contains(&LogKind::OpenIssue));
    // Die nächste Pflege verbrennt dafür keine neuen Versuche.
    run_at(&mut j, &mut crew, NOW + CARE_EVERY);
    assert_eq!(crew.count("repair"), MAX_ATTEMPTS as usize);
    // Ist sie weg, wird sie auch vergessen.
    crew.inspect.clear();
    run_at(&mut j, &mut crew, NOW + 2 * CARE_EVERY);
    assert!(j.known.is_empty());
}

#[test]
fn bedienbarkeit_kommt_erst_dran_wenn_alles_klappt() {
    let mut j = journey(true);
    let mut crew = Script {
        inspect: [vec![Problem::blocking("Tests", "rot")], vec![]].into(),
        barriers: [
            vec!["Schrift", "Maus"],
            vec!["Schrift", "Maus"],
            vec!["Maus"],
        ]
        .into(),
        smooth: [Err(Trouble::Failed("„Suchen“ stopped working.".into()))].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    let calls: Vec<&str> = crew.calls.iter().skip(4).map(String::as_str).collect();
    assert_eq!(
        calls,
        [
            "inspect",
            "repair Tests",
            "inspect",
            "smooth Schrift+Maus -",
            "inspect",
            "smooth Maus „Suchen“ stopped working.",
            "inspect",
            "polish",
        ]
    );
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
    assert!(j.hints.is_empty());
}

#[test]
fn offene_huerden_halten_nicht_auf_und_kosten_nur_einmal() {
    let mut j = journey(true);
    let mut crew = Script {
        barriers: vec![vec!["Schrift"]; 10].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(crew.count("smooth"), 2);
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
    assert!(kinds(&j).contains(&LogKind::OpenIssue));
    run_at(&mut j, &mut crew, NOW + CARE_EVERY);
    assert_eq!(
        crew.count("smooth"),
        2,
        "die Pflege versucht es nicht täglich"
    );
    crew.barriers = [vec!["Schrift", "Neu"]].into();
    run_at(&mut j, &mut crew, NOW + 2 * CARE_EVERY);
    assert_eq!(
        crew.calls.iter().filter(|c| *c == "smooth Neu -").count(),
        1
    );
}

#[test]
fn nutzungsgrenze_verbraucht_keinen_versuch_an_der_bedienbarkeit() {
    let mut j = journey(true);
    let mut crew = Script {
        barriers: vec![vec!["Schrift"]; 10].into(),
        smooth: [Err(Trouble::Limit("voll".into()))].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert!(matches!(j.status, Status::Waiting { .. }));
    assert_eq!(j.smoothings, 0);
}

#[test]
fn ungepruefte_bausteine_heissen_nicht_alles_sicher() {
    let mut j = journey(true);
    let mut crew = Script {
        unchecked: vec!["mix.lock".into()],
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert_eq!(crew.count("repair"), 0);
    assert_eq!(j.log[0].kind, LogKind::Unchecked);
    assert_eq!(j.log[0].detail, "mix.lock");
    assert_eq!(j.log[1].kind, LogKind::Finished);
    for day in 1..4 {
        run_at(&mut j, &mut crew, NOW + day * CARE_EVERY);
    }
    assert!(!kinds(&j).contains(&LogKind::CareOk));
    let count = |j: &Journey| {
        kinds(j)
            .iter()
            .filter(|k| **k == LogKind::Unchecked)
            .count()
    };
    assert_eq!(count(&j), 1);
    // Sobald alles gelesen wird, heißt es wieder „alles sicher“.
    crew.unchecked.clear();
    run_at(&mut j, &mut crew, NOW + 4 * CARE_EVERY);
    assert_eq!(j.log[0].kind, LogKind::CareOk);
}

#[test]
fn eine_luecke_ohne_korrektur_steht_offen_da_bis_sie_behoben_ist() {
    let mut j = journey(true);
    let mut crew = Script {
        gaps: vec![Gap {
            block: "alt".into(),
            versions: vec!["1.0.0".into()],
            ids: vec!["GHSA-1".into()],
            severity: Severity::High,
            fixable: false,
            harmful: false,
        }],
        ..Script::default()
    };
    run(&mut j, &mut crew);
    // Sie hält nicht auf und kostet keinen Agenten, wird aber gesagt.
    assert_eq!((j.stage, crew.count("repair")), (Stage::Live, 0));
    assert_eq!(j.log[0].kind, LogKind::CareOpen);
    assert_eq!(j.log[0].detail, "alt");
    assert_eq!(j.care.as_ref().unwrap().gaps, crew.gaps);
    for day in 1..4 {
        run_at(&mut j, &mut crew, NOW + day * CARE_EVERY);
    }
    let open = kinds(&j).into_iter().filter(|k| *k == LogKind::CareOpen);
    assert_eq!(open.count(), 1);
    assert!(!kinds(&j).contains(&LogKind::CareOk));

    crew.gaps.clear();
    run_at(&mut j, &mut crew, NOW + 4 * CARE_EVERY);
    assert_eq!(j.log[0].kind, LogKind::CareOk);
    let care = j.care.as_ref().unwrap();
    assert!(care.gaps.is_empty());
    assert_eq!(care.renewal.as_ref().unwrap().closed, ["alt"]);
    assert_eq!(care.at, NOW + 4 * CARE_EVERY);
}

#[test]
fn der_bericht_nennt_weggelassenes_und_ungeloestes() {
    let mut j = journey(true);
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    assert_eq!(j.care.as_ref().unwrap().left_out, None);
    let mut open = Problem::blocking("Angemeldete kommen an Einträge anderer", "x");
    open.blocking = false;
    crew.inspect = vec![vec![open]; 10].into();
    crew.barriers = vec![vec!["Schrift"]; 10].into();
    crew.update.push_back(Err(Trouble::Failed("Tests".into())));
    run_at(&mut j, &mut crew, NOW + CARE_EVERY);
    let care = j.care.as_ref().unwrap();
    assert_eq!(care.left_out.as_deref(), Some("Tests"));
    assert_eq!(
        care.open,
        ["Angemeldete kommen an Einträge anderer", "Schrift"]
    );
    assert_eq!(j.log[0].kind, LogKind::CareOpen);
    assert_eq!(j.log[0].detail, "Angemeldete kommen an Einträge anderer");
    // Erneutes Ausprobieren aktualisiert nichts, also bleibt der Punkt stehen.
    assert!(j.show_again());
    run_at(&mut j, &mut crew, NOW + CARE_EVERY + 1);
    assert!(j.care.as_ref().unwrap().left_out.is_some());
    // Klappt es beim nächsten Mal, ist es kein offener Punkt mehr.
    run_at(&mut j, &mut crew, NOW + 2 * CARE_EVERY);
    assert_eq!(j.care.as_ref().unwrap().left_out, None);
}

#[test]
fn wunsch_nach_dem_fertigwerden_wird_gebaut() {
    let mut j = journey(true);
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    j.inbox.push("Dunkler Modus".into());
    assert!(should_run(&j, NOW));
    crew.plan.push_back(Ok(1));
    run(&mut j, &mut crew);
    assert!(crew.calls.contains(&"plan Dunkler Modus".to_string()));
    assert_eq!(j.stage, Stage::Live);
    assert!(j.wishes.is_empty());
    // Ein kleiner Wunsch braucht keinen neuen Feinschliff.
    assert_eq!(crew.count("polish"), 1);

    j.inbox.push("Mehrere Nutzer".into());
    crew.plan.push_back(Ok(5));
    run(&mut j, &mut crew);
    assert_eq!(crew.count("polish"), 2);
}

#[test]
fn uebernommenes_wird_nicht_neu_geplant_und_wuensche_warten_auf_die_kontrolle() {
    let mut j = journey(false);
    j.taken = Some(Found::default());
    j.wishes.push("Dunkler Modus".into());
    let mut crew = Script::default();
    crew.inspect
        .push_back(vec![Problem::blocking("Bauen", "kaputt")]);
    crew.plan.push_back(Ok(1));
    run(&mut j, &mut crew);
    assert_eq!(j.needs(), Some(&Need::Confirm));
    j.confirm(picture(), NOW);
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live, "{:?}", j.status);
    let calls: Vec<&str> = crew
        .calls
        .iter()
        .map(|c| c.split(' ').next().unwrap())
        .collect();
    assert_eq!(
        calls,
        [
            "picture", "inspect", "repair", "inspect", "plan", "build", "inspect"
        ]
    );
    assert!(crew.calls.contains(&"plan Dunkler Modus".to_string()));
}

#[test]
fn ein_gescheiterter_wunsch_bleibt_erhalten() {
    let mut j = journey(true);
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    j.wishes.push("Suche".into());
    crew.plan = VecDeque::from([Err(Trouble::Limit("usage limit".into()))]);
    run(&mut j, &mut crew);
    assert_eq!(j.wishes, ["Suche"]);
}

#[test]
fn taegliche_pflege_ohne_verlauf_vollzuschreiben() {
    let mut j = journey(true);
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    assert!(!should_run(&j, NOW + CARE_EVERY - 1));
    assert!(should_run(&j, NOW + CARE_EVERY));

    crew.update.push_back(Ok(true));
    run_at(&mut j, &mut crew, NOW + CARE_EVERY);
    assert_eq!(j.savepoints[0].label, "Bausteine aktualisiert");
    for day in 2..5 {
        run_at(&mut j, &mut crew, NOW + day * CARE_EVERY);
    }
    assert_eq!(crew.count("update"), 4);
    assert_eq!(
        kinds(&j).iter().filter(|k| **k == LogKind::CareOk).count(),
        1
    );
    // Ein schädliches Update wird nicht übernommen, das Produkt bleibt gesund.
    crew.update.push_back(Err(Trouble::Failed("Tests".into())));
    run_at(&mut j, &mut crew, NOW + 5 * CARE_EVERY);
    assert!(kinds(&j).contains(&LogKind::CareSkipped));
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
    assert_eq!(crew.count("polish"), 1);
}

#[test]
fn ideen_sucht_devwerft_erst_bei_einem_fertigen_ruhigen_produkt() {
    let mut j = journey(false);
    assert!(!open_for_ideas(&j), "im Bau");
    j.stage = Stage::Live;
    j.status = Status::Paused;
    assert!(!open_for_ideas(&j), "angehalten");
    j.status = Status::Idle;
    assert!(open_for_ideas(&j));
}

#[test]
fn schaetzung_und_aufwand_stehen_am_ende_nebeneinander() {
    let mut j = journey(true);
    let mut crew = Script {
        cents: Some(420),
        ..Script::default()
    };
    j.wishes.push("Suche".into());
    // Jeder Blick auf die Uhr ist eine Minute später.
    let time = Cell::new(NOW);
    let clock = || {
        time.set(time.get() + 60);
        time.get()
    };
    let never = AtomicBool::new(false);
    drive(&mut j, &mut crew, &never, &clock, &mut |_| {});
    assert_eq!((j.stage, j.released), (Stage::Live, true));
    let tally = j.tally.clone().unwrap();
    assert!(tally.forecast.is_some());
    assert_eq!(tally.model.as_deref(), Some("modell"));
    assert_eq!(tally.wishes, 1);
    let first = tally.first.unwrap();
    assert!(first.seconds > 0 && first.seconds < (time.get() - NOW) as u64);
    assert_eq!(first.cents, Some(420));
    // Für die Schätzung bleiben das Verstehen der Idee und jeder fertige Schritt.
    let probe = tally.probe.unwrap();
    assert!(probe.seconds > 0 && probe.seconds < first.seconds);
    assert_eq!(probe.cents, Some(0));
    assert_eq!(tally.steps as usize, crew.count("build"));
    assert!(tally.reached.unwrap().seconds <= first.seconds);

    // Spätere Wünsche ändern daran nichts mehr.
    crew.cents = Some(9_000);
    j.wishes.push("Drucken".into());
    drive(&mut j, &mut crew, &never, &clock, &mut |_| {});
    assert_eq!(j.tally, Some(tally));
}

#[test]
fn wege_von_frueher_bleiben_ohne_aufwand() {
    let mut j = journey(true);
    j.tally = None;
    run(&mut j, &mut Script::default());
    assert_eq!((j.stage, &j.tally), (Stage::Live, &None));
}

#[test]
fn fehlende_schluessel_halten_erst_nach_dem_bau_an() {
    let mut j = journey(true);
    let mut crew = Script {
        keys: vec!["Karten".into()],
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!((j.stage, crew.count("build")), (Stage::Check, 2));
    assert_eq!(crew.count("inspect"), 0, "der Probelauf wartet");
    let need = Need::Keys {
        services: vec!["Karten".into()],
    };
    assert_eq!(j.needs(), Some(&need));
    crew.keys.clear();
    j.resume();
    run(&mut j, &mut crew);
    assert_eq!((j.stage, j.released), (Stage::Live, true));
}

/// Arbeitszeiten, die `from` Stunden nach [`NOW`] beginnen und eine Stunde dauern.
fn hours(from: i64) -> Hours {
    use chrono::{Local, TimeZone, Timelike};
    let clock = |at: i64| {
        let time = Local.timestamp_opt(at, 0).unwrap();
        TimeOfDay::new(time.hour() as u8, time.minute() as u8)
    };
    Hours {
        from: clock(NOW + from * 3600),
        to: clock(NOW + (from + 1) * 3600),
    }
}

#[test]
fn ausserhalb_der_arbeitszeit_ruht_der_bau() {
    let mut j = journey(false);
    let mut crew = Script::default();
    j.hours = Some(hours(5));
    // Auf das Bild wartet der Mensch, das kommt sofort.
    run(&mut j, &mut crew);
    assert_eq!(j.needs(), Some(&Need::Confirm));
    j.confirm(picture(), NOW);
    run(&mut j, &mut crew);
    let Status::Waiting { until, reason } = j.status else {
        panic!("{:?}", j.status);
    };
    assert_eq!(reason, WaitReason::Hours);
    assert!((NOW + 5 * 3600 - 60..=NOW + 5 * 3600).contains(&until));
    assert_eq!(crew.calls, ["picture"]);
    assert!(!should_run(&j, until - 1) && should_run(&j, until));
    // Schlief der Rechner die ganze Nacht, beginnt er nicht mitten am Tag.
    run_at(&mut j, &mut crew, until + 9 * 3600);
    assert!(matches!(j.status, Status::Waiting { until: next, .. } if next > until));
    assert_eq!(crew.calls, ["picture"]);
    run_at(&mut j, &mut crew, until + 60);
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
}

#[test]
fn endet_die_arbeitszeit_wird_der_schritt_noch_fertig() {
    let mut j = journey(true);
    let mut crew = Script::default();
    j.hours = Some(hours(0));
    let now = Cell::new(NOW);
    let cancel = AtomicBool::new(false);
    drive(&mut j, &mut crew, &cancel, &|| now.get(), &mut |j| {
        if j.savepoints.len() == 1 {
            now.set(NOW + 2 * 3600);
        }
    });
    assert_eq!(crew.count("build"), 1);
    assert!(matches!(
        j.status,
        Status::Waiting {
            reason: WaitReason::Hours,
            ..
        }
    ));
}

#[test]
fn jetzt_weiter_gilt_bis_die_arbeitszeit_wieder_beginnt() {
    let mut j = journey(true);
    let mut crew = Script::default();
    j.hours = Some(hours(5));
    j.stage = Stage::Build;
    crew.enqueue(1);
    j.resume_now();
    run(&mut j, &mut crew);
    assert_eq!(j.stage, Stage::Live);
    assert!(j.overtime);
    // Die Pflege wartet auf die Arbeitszeit, danach gelten wieder die Regeln.
    j.last_care = NOW - CARE_EVERY;
    j.overtime = false;
    assert!(!should_run(&j, NOW));
    run(&mut j, &mut crew);
    assert_eq!((crew.count("update"), &j.status), (0, &Status::Idle));
    j.overtime = true;
    run_at(&mut j, &mut crew, NOW + 5 * 3600);
    assert_eq!(crew.count("update"), 1);
    assert!(!j.overtime);
}

fn live() -> Journey {
    let mut j = journey(true);
    j.stage = Stage::Live;
    j.status = Status::Idle;
    j.released = true;
    j.polished = true;
    j.last_care = NOW;
    j
}

/// Ein Fehler aus dem Betrieb, zuerst gesehen zu `first`.
fn seen(name: &str, place: &str, count: u64, first: i64) -> Fault {
    Fault {
        name: name.into(),
        code: None,
        place: Some(place.into()),
        route: None,
        count,
        first,
        last: first,
    }
}

#[test]
fn ein_fehler_im_betrieb_wird_nur_mit_erlaubnis_von_selbst_behoben() {
    let faults = [seen("TypeError", "server/app.js:12", 3, NOW - 9)];
    let mut j = live();
    assert!(!j.would_mend(&faults, NOW));
    j.alarmed(&faults, false, NOW);
    assert!(!should_run(&j, NOW));
    assert_eq!(j.mend_report(&faults), None);

    j.mends = true;
    assert!(j.would_mend(&faults, NOW) && should_run(&j, NOW));
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    // Danach folgt die ganze Endkontrolle.
    assert_eq!(
        crew.calls,
        ["mend TypeError in server/app.js:12 -", "inspect"]
    );
    assert_eq!((j.stage, &j.status), (Stage::Live, &Status::Idle));
    assert_eq!(j.savepoints[0].commit, "c1");
    assert!(kinds(&j).contains(&LogKind::FaultMended));
    let ready = Some(MendReport::Ready { at: NOW, left: 0 });
    assert_eq!(j.mend_report(&faults), ready);
    // Bis die neue Fassung online ist, meldet das Produkt weiter denselben Fehler.
    assert!(!j.would_mend(&faults, NOW + 60));
}

#[test]
fn nach_zwei_versuchen_ist_schluss() {
    let faults = [seen("TypeError", "server/app.js:12", 3, NOW - 9)];
    let mut j = live();
    j.mends = true;
    j.alarmed(&faults, false, NOW);
    let mut crew = Script {
        mend: [fail(), fail()].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert_eq!(
        crew.calls,
        [
            "mend TypeError in server/app.js:12 -",
            "mend TypeError in server/app.js:12 Tests rot"
        ]
    );
    assert_eq!(j.status, Status::Idle);
    assert!(kinds(&j).contains(&LogKind::FaultGivenUp));
    let Some(MendReport::GivenUp { reason }) = j.mend_report(&faults) else {
        panic!()
    };
    assert_eq!(reason, "Tests rot");
    // Auch Monate später nicht, und nicht, weil die Zeile gewandert ist.
    let moved = [seen("TypeError", "server/app.js:40", 3, NOW + 1)];
    assert!(!j.would_mend(&moved, NOW + 90 * CARE_EVERY));
    // Der Mensch darf es noch einmal wollen.
    j.alarmed(&moved, true, NOW);
    assert!(j.asked_to_mend());
    run(&mut j, &mut crew);
    assert_eq!(crew.count("mend"), 3);
    assert!(matches!(
        j.mend_report(&moved),
        Some(MendReport::Ready { .. })
    ));
}

#[test]
fn eine_unterbrechung_zaehlt_nicht_als_versuch() {
    let mut j = live();
    j.mends = true;
    let faults = [seen("TypeError", "server/app.js:12", 3, NOW - 9)];
    j.alarmed(&faults, false, NOW);
    let mut crew = Script {
        mend: [Err(Trouble::Network("weg".into()))].into(),
        ..Script::default()
    };
    run(&mut j, &mut crew);
    assert!(matches!(j.status, Status::Waiting { .. }));
    assert_eq!(j.mendings[0].tries, 0);
    let waits = Some(MendReport::Underway { waits: true });
    assert_eq!(j.mend_report(&faults), waits);
    crew.budget = Some("aufgebraucht".into());
    run(&mut j, &mut crew);
    assert!(matches!(j.needs(), Some(Need::Budget { .. })));
    assert_eq!(crew.count("mend"), 1);
}

#[test]
fn kommt_ein_behobener_fehler_wieder_zaehlen_die_versuche_weiter() {
    let mut j = live();
    j.mends = true;
    j.alarmed(
        &[seen("TypeError", "server/app.js:12", 1, NOW - 9)],
        false,
        NOW,
    );
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    let again = [seen("TypeError", "server/app.js:14", 1, NOW + 100)];
    assert!(j.would_mend(&again, NOW + 200));
    j.alarmed(&again, false, NOW + 200);
    run_at(&mut j, &mut crew, NOW + 200);
    assert_eq!(crew.count("mend"), 2);
    let third = [seen("TypeError", "server/app.js:14", 1, NOW + 300)];
    j.alarmed(&third, false, NOW + 400);
    assert!(!should_run(&j, NOW + 400));
    assert!(matches!(
        j.mend_report(&third),
        Some(MendReport::GivenUp { .. })
    ));
}

#[test]
fn mehrere_fehler_nacheinander_der_haeufigste_zuerst_und_nicht_endlos() {
    let mut j = live();
    j.mends = true;
    let mut faults: Vec<Fault> = (1..=8)
        .map(|n| seen("RangeError", &format!("server/{n}.js:1"), n, NOW - 9))
        .collect();
    // Dieselbe Art in derselben Datei ist eine Reparatur.
    faults.push(seen("RangeError", "server/8.js:77", 1, NOW - 9));
    j.alarmed(&faults, false, NOW);
    assert_eq!(j.mendings.len(), 5);
    assert_eq!(j.mendings[0].faults.len(), 2);
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    assert_eq!(crew.count("mend"), 5);
    assert_eq!(crew.calls[0], "mend RangeError in server/8.js:1 -");
    let ready = Some(MendReport::Ready { at: NOW, left: 3 });
    assert_eq!(j.mend_report(&faults), ready);
}

#[test]
fn eine_bitte_waehrend_gebaut_wird_kommt_an_und_wuensche_gehen_vor() {
    let dir = tempfile::tempdir().unwrap();
    let store = JourneyStore::new(&dir.path().join("journeys.json"));
    let mut j = live();
    store.put(&j).unwrap();
    let faults = vec![seen("TypeError", "server/app.js:12", 1, NOW - 9)];
    let asked = store.update(&j.project, |j| {
        j.wishes.push("Suche".into());
        j.alarms.push(Alarm {
            at: NOW,
            faults: faults.clone(),
        });
        assert!(should_run(j, NOW) && j.asked_to_mend());
        assert_eq!(
            j.mend_report(&faults),
            Some(MendReport::Underway { waits: false })
        );
        j.mends = true;
    });
    asked.unwrap();
    j.wishes.push("Suche".into());
    store.sync(&mut j).unwrap();
    assert!(j.mends && j.alarms.is_empty() && j.mendings[0].asked);
    assert_eq!(store.get(&j.project).unwrap().as_ref(), Some(&j));
    let mut crew = Script::default();
    run(&mut j, &mut crew);
    assert_eq!(crew.calls[0], "plan Suche");
    assert_eq!(crew.count("mend"), 1);
}
