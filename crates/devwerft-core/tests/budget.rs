//! Das Budget bremst jeden Agentenstart (ADR-0049).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use devwerft_core::damaged;
use devwerft_core::flow::Phase;
use devwerft_core::harness::{HarnessKind, QuotaWindow, Tokens};
use devwerft_core::history::{
    Books, BudgetConfig, BudgetRule, BudgetScope, BudgetStop, BudgetStore, BudgetUnit, Meter,
    UsageEntry, UsageLedger,
};

struct Desk {
    dir: tempfile::TempDir,
    books: Arc<Books>,
}

impl Desk {
    fn new(config: BudgetConfig) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let budget = dir.path().join("budget.json");
        BudgetStore::new(&budget).save(&config).unwrap();
        let books = Books::new(&budget, &dir.path().join("usage.jsonl"));
        Self { dir, books }
    }

    fn dollars(limit: f64) -> Self {
        Self::new(BudgetConfig {
            monthly_usd: Some(limit),
            ..Default::default()
        })
    }

    fn ledger(&self) -> UsageLedger {
        UsageLedger::new(&self.dir.path().join("usage.jsonl"))
    }

    fn meter(&self, project: &str, rule: BudgetRule) -> Meter {
        self.books.meter(
            Path::new(project),
            HarnessKind::Codex,
            Some("profil".into()),
            "flow",
            rule,
        )
    }
}

fn tokens(input: u64, output: u64) -> Option<Tokens> {
    Some(Tokens { input, output })
}

fn block(stop: Result<(), BudgetStop>) -> (BudgetScope, BudgetUnit) {
    match stop {
        Err(BudgetStop::Exceeded(b)) => (b.scope, b.unit),
        other => panic!("kein Budgetstopp: {other:?}"),
    }
}

#[test]
fn ohne_budget_laeuft_alles() {
    let desk = Desk::new(BudgetConfig::default());
    let meter = desk.meter("/a", BudgetRule::Strict);
    meter.add(Some(1_000.0), tokens(u32::MAX.into(), 1));
    assert_eq!(meter.allow(), Ok(()));
}

#[test]
fn dollar_und_tokens_bremsen_insgesamt_und_je_projekt() {
    let desk = Desk::new(BudgetConfig {
        monthly_usd: Some(10.0),
        monthly_tokens: Some(1_000),
        per_project_usd: [("/a".to_string(), 1.0)].into(),
        per_project_tokens: [("/b".to_string(), 100)].into(),
        ..Default::default()
    });
    let check = |p: &str| desk.books.check(Path::new(p));
    desk.meter("/a", BudgetRule::Strict).add(Some(0.5), None);
    assert_eq!(check("/a"), Ok(()));
    desk.meter("/a", BudgetRule::Strict).add(Some(0.5), None);
    assert_eq!(block(check("/a")), (BudgetScope::Project, BudgetUnit::Usd));
    assert_eq!(check("/b"), Ok(()));
    // Codex, Gemini und lokale Modelle melden nur Tokens.
    desk.meter("/b", BudgetRule::Strict)
        .add(None, tokens(90, 10));
    assert_eq!(
        block(check("/b")),
        (BudgetScope::Project, BudgetUnit::Tokens)
    );
    assert_eq!(check("/c"), Ok(()));
    desk.meter("/c", BudgetRule::Strict)
        .add(None, tokens(900, 0));
    assert_eq!(block(check("/c")), (BudgetScope::Total, BudgetUnit::Tokens));
    desk.meter("/c", BudgetRule::Strict).add(Some(9.0), None);
    assert_eq!(block(check("/c")), (BudgetScope::Total, BudgetUnit::Usd));
}

#[test]
fn laufende_agenten_zaehlen_mit_und_werden_einmal_aufgeschrieben() {
    let desk = Desk::dollars(1.0);
    let mut first = desk.meter("/a", BudgetRule::Strict);
    let second = desk.meter("/b", BudgetRule::Strict);
    first.uses("gpt");
    first.uses("");
    first.add(Some(0.3), tokens(5, 1));
    first.add(Some(0.3), tokens(5, 1));
    assert_eq!(second.allow(), Ok(()));
    second.add(Some(0.5), None);
    assert!(first.allow().is_err(), "der andere Lauf zählt mit");
    first.finish();
    drop(first);
    drop(second);
    // Nie gestartete Läufe hinterlassen keine Zeile.
    drop(desk.meter("/a", BudgetRule::Strict));

    let summary = desk.ledger().summary(None, None);
    assert_eq!(summary.total.runs, 2);
    assert!((summary.total.cost_usd - 1.1).abs() < 1e-9);
    assert_eq!(summary.total.input_tokens, 10);
    assert_eq!(summary.by_kind[0].key.as_deref(), Some("flow"));
    assert!(
        summary
            .by_model
            .iter()
            .any(|m| m.key.as_deref() == Some("gpt"))
    );
    assert!(desk.books.check(Path::new("/c")).is_err());
}

#[test]
fn zustimmung_gilt_nur_fuer_den_einen_lauf() {
    let desk = Desk::dollars(1.0);
    let approved = desk.meter("/a", BudgetRule::Approved);
    approved.add(Some(5.0), None);
    assert_eq!(approved.allow(), Ok(()));
    assert!(desk.meter("/a", BudgetRule::Strict).allow().is_err());
}

#[test]
fn eine_eigene_grenze_gilt_neben_dem_budget_und_auch_nach_zustimmung() {
    let desk = Desk::dollars(10.0);
    let limit = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reached = Arc::clone(&limit);
    let guard = move || {
        if reached.load(std::sync::atomic::Ordering::Relaxed) {
            Err(BudgetStop::Unreadable("Grenze".into()))
        } else {
            Ok(())
        }
    };
    let strict = desk.meter("/a", BudgetRule::Strict).guarded(guard.clone());
    let approved = desk.meter("/a", BudgetRule::Approved).guarded(guard);
    assert_eq!((strict.allow(), approved.allow()), (Ok(()), Ok(())));
    limit.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(strict.allow().is_err() && approved.allow().is_err());
}

#[test]
fn kosten_eines_produkts_zaehlen_laufendes_mit_und_fremdes_nicht() {
    let desk = Desk::dollars(100.0);
    let meter = |project: &str, kind| {
        let project = Path::new(project);
        desk.books
            .meter(project, HarnessKind::Claude, None, kind, BudgetRule::Strict)
    };
    let cost = |since| desk.books.cost_of(Path::new("/a"), "product", since);
    let start = chrono::Utc::now().timestamp();
    assert_eq!(cost(start), None);
    meter("/a", "product").add(None, tokens(5, 5));
    assert_eq!(cost(start), None, "nur Tokens gemeldet");
    meter("/a", "product").add(Some(1.0), None);
    meter("/a", "flow").add(Some(7.0), None);
    meter("/b", "product").add(Some(7.0), None);
    let live = meter("/a", "product");
    live.add(Some(0.5), None);
    assert_eq!(cost(start), Some(1.5));
    assert_eq!(cost(start + 3_600), Some(0.5));
}

#[test]
fn der_verbrauch_eines_produkts_steht_je_schritt_und_modell() {
    let desk = Desk::new(BudgetConfig::default());
    let mut meter = desk.meter("/a", BudgetRule::Strict);
    let kind = "flow";
    meter.add_for(Phase::Plan, Some(0.5), tokens(100, 10));
    drop(meter);
    meter = desk.meter("/a", BudgetRule::Strict);
    meter.add_for(Phase::Plan, Some(0.25), None);
    meter.add_for(Phase::Implement, None, tokens(7, 3));
    // Ohne Schritt zählt es nur in der Summe.
    meter.add(Some(9.0), None);
    let _other = desk.meter("/b", BudgetRule::Strict);
    let work = desk.books.work_of(Path::new("/a"), kind, 0);
    let seen: Vec<_> = work
        .iter()
        .map(|w| (w.phase, w.share.runs, w.share.cost_usd, w.share.tokens))
        .collect();
    assert_eq!(
        seen,
        [(Phase::Plan, 2, 0.75, 110), (Phase::Implement, 1, 0.0, 10)]
    );
    // Früheres fällt weg, Laufendes zählt immer.
    assert_eq!(
        desk.books.work_of(Path::new("/a"), kind, i64::MAX)[0]
            .share
            .runs,
        1
    );
    assert!(desk.books.work_of(Path::new("/c"), kind, 0).is_empty());
}

#[test]
fn das_restkontingent_gilt_je_agent() {
    let desk = Desk::dollars(1.0);
    let windows = vec![QuotaWindow {
        left: 62,
        minutes: Some(300),
        until: None,
    }];
    desk.meter("/a", BudgetRule::Strict).quota(windows.clone());
    assert_eq!(desk.books.quota(HarnessKind::Codex), windows);
    assert!(desk.books.quota(HarnessKind::Claude).is_empty());
}

#[test]
fn nur_der_laufende_monat_zaehlt() {
    let desk = Desk::dollars(1.0);
    desk.ledger()
        .record(&UsageEntry {
            at: chrono::Utc::now().timestamp() - 40 * 86_400,
            project: "/a".into(),
            harness: HarnessKind::Claude,
            model: None,
            cost_usd: Some(50.0),
            tokens: None,
            kind: None,
            phases: Default::default(),
        })
        .unwrap();
    assert_eq!(desk.books.check(Path::new("/a")), Ok(()));
}

#[test]
fn unlesbare_zahlen_loesen_die_bremse_nicht() {
    let desk = Desk::dollars(1.0);
    fs::create_dir(desk.dir.path().join("usage.jsonl")).unwrap();
    let stop = desk.books.check(Path::new("/a"));
    assert!(matches!(stop, Err(BudgetStop::Unreadable(_))), "{stop:?}");
    // Nicht aufgeschriebener Verbrauch zählt trotzdem weiter.
    desk.meter("/a", BudgetRule::Strict).add(Some(2.0), None);
    fs::remove_dir(desk.dir.path().join("usage.jsonl")).unwrap();
    assert_eq!(
        block(desk.books.check(Path::new("/a"))),
        (BudgetScope::Total, BudgetUnit::Usd)
    );
}

/// Ohne diese Dateien hätten Agenten keine Grenze, ein anderes Modell oder
/// keine Netzregeln. Auch ein zugestimmter Start wartet dann.
#[test]
fn nach_einer_beschaedigten_schutzdatei_startet_nichts_bis_zur_bestaetigung() {
    for name in ["budget.json", "models.json", "sandbox.json"] {
        let desk = Desk::dollars(1.0);
        let dirs = [desk.dir.path().to_path_buf()];
        fs::write(desk.dir.path().join(name), "{kaputt").unwrap();
        for rule in [BudgetRule::Strict, BudgetRule::Approved] {
            let stop = desk.meter("/a", rule).allow();
            assert_eq!(stop, Err(BudgetStop::Damaged), "{name}");
        }
        // Neu gespeichert ist nicht bestätigt.
        fs::write(desk.dir.path().join(name), "{}").unwrap();
        assert_eq!(desk.books.check(Path::new("/a")), Err(BudgetStop::Damaged));
        let open: Vec<_> = damaged::list(&dirs).into_iter().map(|d| d.copy).collect();
        damaged::confirm(&dirs, &open).unwrap();
        assert_eq!(desk.books.check(Path::new("/a")), Ok(()), "{name}");
    }
}

#[test]
fn ein_kaputtes_zeichen_kostet_nur_eine_zeile() {
    let desk = Desk::dollars(1.0);
    desk.meter("/a", BudgetRule::Strict).add(Some(2.0), None);
    let file = desk.dir.path().join("usage.jsonl");
    let mut bytes = b"\xff\xfe\n".to_vec();
    bytes.extend(fs::read(&file).unwrap());
    fs::write(&file, bytes).unwrap();
    assert!(desk.books.check(Path::new("/a")).is_err());
}

#[test]
fn alte_budget_dateien_bleiben_lesbar_und_null_tokens_sind_ungueltig() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("budget.json");
    fs::write(&file, r#"{"monthly_usd":5.0,"warn_percent":70}"#).unwrap();
    let store = BudgetStore::new(&file);
    let mut config = store.load().unwrap();
    assert_eq!(
        (config.monthly_usd, config.monthly_tokens),
        (Some(5.0), None)
    );
    config.monthly_tokens = Some(0);
    assert!(store.save(&config).is_err());
    config.monthly_tokens = None;
    config.per_project_tokens.insert("/a".into(), 0);
    assert!(store.save(&config).is_err());
}

#[test]
fn die_meldung_nennt_grenze_und_verbrauch() {
    let desk = Desk::new(BudgetConfig {
        monthly_usd: Some(1.0),
        per_project_tokens: [("/b".to_string(), 10)].into(),
        ..Default::default()
    });
    desk.meter("/b", BudgetRule::Strict).add(None, tokens(9, 3));
    let text = desk.books.check(Path::new("/b")).unwrap_err().to_string();
    assert_eq!(
        text,
        "Das Monatsbudget dieses Projekts ist aufgebraucht (12 von 10 Tokens)."
    );
    desk.meter("/a", BudgetRule::Strict).add(Some(1.5), None);
    let text = desk.books.check(Path::new("/a")).unwrap_err().to_string();
    assert_eq!(
        text,
        "Das Monatsbudget ist aufgebraucht (1.50 $ von 1.00 $)."
    );
}

/// Startet Agenten wirklich. Ein nachgebautes `claude` im `PATH` zählt seine
/// Starts mit.
#[cfg(unix)]
mod starts {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Mutex, OnceLock};
    use std::time::Duration;

    use devwerft_core::evals::{Assignment, Contender, EvalAgent, HarnessEvalAgent};
    use devwerft_core::flow::{Agent, AgentStep, FlowError, HarnessAgent, Phase};
    use devwerft_core::harness::Autonomy;
    use devwerft_core::models::HarnessEnv;

    use super::*;

    fn fake_claude() {
        static BIN: OnceLock<tempfile::TempDir> = OnceLock::new();
        BIN.get_or_init(|| {
            let dir = tempfile::tempdir().unwrap();
            let program = dir.path().join("claude");
            fs::write(
                &program,
                "#!/bin/sh\necho x >> starts\n\
                 echo '{\"type\":\"system\",\"subtype\":\"init\",\"session_id\":\"s\",\"model\":\"fake\"}'\n\
                 echo '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\",\"session_id\":\"s\",\"total_cost_usd\":0.6,\"usage\":{\"input_tokens\":7,\"output_tokens\":3}}'\n",
            )
            .unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            let path = std::env::var("PATH").unwrap_or_default();
            // SAFETY: Wird genau einmal gesetzt; jeder Test, der Programme
            // startet, wartet hier darauf.
            unsafe { std::env::set_var("PATH", format!("{}:{path}", dir.path().display())) };
            dir
        });
    }

    fn starts(project: &Path) -> usize {
        fs::read_to_string(project.join("starts")).map_or(0, |t| t.lines().count())
    }

    fn agent(desk: &Desk, project: &Path, rule: BudgetRule) -> HarnessAgent {
        fake_claude();
        let meter = desk
            .books
            .meter(project, HarnessKind::Claude, None, "ci-fix", rule);
        HarnessAgent::new(
            HarnessKind::Claude,
            Autonomy::Autonomous,
            project.to_path_buf(),
            Arc::new(AtomicBool::new(false)),
            meter,
        )
    }

    fn step(agent: &mut HarnessAgent) -> Result<(), FlowError> {
        agent
            .run(
                &AgentStep {
                    phase: Phase::Implement,
                    prompt: "bauen".into(),
                    read_only: false,
                },
                &mut |_, _| {},
            )
            .map(|_| ())
    }

    #[test]
    fn mit_aufgebrauchtem_budget_startet_kein_agent() {
        let desk = Desk::dollars(1.0);
        let project = tempfile::tempdir().unwrap();
        desk.meter("/anderswo", BudgetRule::Strict)
            .add(Some(1.0), None);
        let stop = step(&mut agent(&desk, project.path(), BudgetRule::Strict));
        assert!(matches!(stop, Err(FlowError::Budget(_))), "{stop:?}");
        assert_eq!(starts(project.path()), 0);

        step(&mut agent(&desk, project.path(), BudgetRule::Approved)).unwrap();
        assert_eq!(starts(project.path()), 1);
    }

    #[test]
    fn ein_lauf_haelt_mittendrin_an_und_zaehlt_seine_schritte_einmal() {
        let desk = Desk::dollars(1.0);
        let project = tempfile::tempdir().unwrap();
        let mut agent = agent(&desk, project.path(), BudgetRule::Strict);
        // Das nachgebaute Claude meldet wie das echte die Summe der Unterhaltung.
        step(&mut agent).unwrap();
        let parallel = desk.meter("/b", BudgetRule::Strict);
        parallel.add(Some(0.5), None);
        assert!(matches!(step(&mut agent), Err(FlowError::Budget(_))));
        assert_eq!(starts(project.path()), 1);
        drop(agent);

        let own = desk.ledger().summary(None, Some(project.path()));
        assert_eq!(own.total.runs, 1);
        assert!((own.total.cost_usd - 0.6).abs() < 1e-9);
        assert_eq!(own.by_kind[0].key.as_deref(), Some("ci-fix"));
        assert_eq!(own.by_model[0].key.as_deref(), Some("fake"));
    }

    #[test]
    fn der_modellvergleich_endet_statt_modelle_schlecht_zu_bewerten() {
        fake_claude();
        let desk = Desk::dollars(1.0);
        let project = tempfile::tempdir().unwrap();
        let books = Arc::clone(&desk.books);
        let agent = HarnessEvalAgent {
            envs: vec![HarnessEnv::default()],
            prepare: |_, _: &Path| Ok(()),
            timeout: Duration::from_secs(20),
            meter: Box::new(move |_, harness| {
                books.meter(&PathBuf::new(), harness, None, "eval", BudgetRule::Strict)
            }),
            budget_stop: Mutex::default(),
        };
        let contender = Contender {
            harness: HarnessKind::Claude,
            profile: None,
            label: "Claude".into(),
        };
        let cancel = AtomicBool::new(false);
        let run = || {
            agent.run(
                &Assignment {
                    index: 0,
                    contender: &contender,
                    workdir: project.path(),
                    prompt: "bauen",
                    read_only: false,
                },
                &cancel,
                &mut |_| {},
            )
        };
        run().unwrap();
        run().unwrap();
        assert!(run().is_err());
        assert_eq!(starts(project.path()), 2);
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
        assert!(agent.budget_stop.lock().unwrap().is_some());
        assert_eq!(desk.ledger().summary(None, None).total.runs, 2);
    }
}

#[test]
fn ungueltige_kostenwerte_umgehen_die_budgetbremse_nicht() {
    use devwerft_core::harness::own_cost;
    use devwerft_core::history::{BudgetLevel, evaluate_budget};

    // own_cost verwirft NaN, unendlich und negativ.
    assert_eq!(own_cost(false, None, Some(f64::NAN)), None);
    assert_eq!(own_cost(false, None, Some(f64::INFINITY)), None);
    assert_eq!(own_cost(false, None, Some(f64::NEG_INFINITY)), None);
    assert_eq!(own_cost(false, None, Some(-1.0)), None);
    assert_eq!(own_cost(true, Some(f64::NAN), Some(2.0)), Some(2.0));
    assert_eq!(own_cost(true, Some(1.0), Some(2.5)), Some(1.5));

    // evaluate_budget meldet bei NaN und +Inf fail-closed Exceeded.
    assert_eq!(
        evaluate_budget(f64::NAN, 1.0, 80).map(|s| s.level),
        Some(BudgetLevel::Exceeded)
    );
    assert_eq!(
        evaluate_budget(f64::INFINITY, 1.0, 80).map(|s| s.level),
        Some(BudgetLevel::Exceeded)
    );
    assert!(evaluate_budget(f64::NEG_INFINITY, 1.0, 80).is_none());

    // Meter und UsageLedger ignorieren NaN/Inf/-1.0 und behalten echte Kosten.
    let desk = Desk::dollars(1.0);
    let m = desk.meter("/a", BudgetRule::Strict);
    m.add_for(Phase::Implement, Some(0.6), None);
    m.add_for(Phase::Implement, Some(f64::NAN), None);
    m.add_for(Phase::Implement, Some(f64::INFINITY), None);
    m.add_for(Phase::Implement, Some(-10.0), None);
    assert_eq!(desk.books.check(Path::new("/a")), Ok(()));
    m.add_for(Phase::Implement, Some(0.5), None);
    assert!(desk.books.check(Path::new("/a")).is_err());
    drop(m);

    // Manipulierte Einträge im Ledger hebeln das Budget nicht aus.
    let now = chrono::Utc::now().timestamp();
    for bad in [f64::NAN, f64::INFINITY, -5.0] {
        let entry = UsageEntry {
            at: now,
            project: PathBuf::from("/a"),
            harness: HarnessKind::Codex,
            model: None,
            cost_usd: Some(bad),
            tokens: None,
            kind: Some("flow".into()),
            phases: Default::default(),
        };
        desk.ledger().record(&entry).unwrap();
    }
    let summary = desk.ledger().summary(None, None);
    assert!(summary.total.cost_usd.is_finite());
    assert!((summary.total.cost_usd - 1.1).abs() < 1e-9);
    assert_eq!(summary.total.priced_runs, 1);
    assert!(desk.books.check(Path::new("/a")).is_err());
}

/// Jeder Weg, auf dem die App einen Agenten startet, geht durch einen Zähler.
/// Kommt ein Weg dazu, muss er hier und in ADR-0049 auftauchen.
#[test]
fn jeder_startweg_ist_bekannt_und_gebremst() {
    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in ["crates/devwerft-core/src", "src-tauri/src"] {
        sources(&root.join(dir), &mut files);
    }
    let mut direct = Vec::new();
    let mut agents = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        let name = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let starts = text.matches("SessionProcess::start").count();
        // Verweise in Kommentaren stehen in eckigen Klammern.
        let starts = starts - text.matches("[`SessionProcess::start").count();
        if starts > 0 {
            assert_eq!(
                text.matches(".allow()").count(),
                starts,
                "{name}: vor jedem Start muss der Zähler gefragt werden"
            );
            direct.push(name.clone());
        }
        // Zustimmen kann nur der Mensch, über den einen Weg der Befehle.
        assert!(
            !name.starts_with("src-tauri")
                || name.ends_with("commands/history.rs")
                || !text.contains("BudgetRule::Approved"),
            "{name}"
        );
        let runs = text.matches("HarnessAgent::new(").count()
            + text.matches("HarnessEvalAgent {\n").count();
        if runs > 0 && name.starts_with("src-tauri") {
            assert!(text.contains("meter("), "{name}");
            agents.push(name.rsplit('/').next().unwrap().to_string());
        }
    }
    direct.sort();
    agents.sort();
    assert_eq!(
        direct,
        [
            "crates/devwerft-core/src/evals/agent.rs",
            "crates/devwerft-core/src/flow/agent.rs",
            "src-tauri/src/commands/sessions.rs",
        ]
    );
    assert_eq!(
        agents,
        [
            "automation.rs",
            "ciwatch.rs",
            "evals.rs",
            "explain.rs",
            "flow.rs",
            "health.rs",
            "ideas.rs",
            "journey.rs",
            "lead.rs",
            "research.rs",
            "review.rs",
            "talks.rs",
            "upgrade.rs"
        ]
    );
}
