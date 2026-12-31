//! Sitzungsverlauf und Verbrauch (ADR-0018).

use std::path::{Path, PathBuf};

use devwerft_core::harness::{HarnessKind, SessionEvent, Tokens};
use devwerft_core::history::{
    Entry, HistoryError, HistoryStore, SessionRecord, SessionStatus, UsageEntry, UsageLedger,
    is_valid_id,
};

fn finished(success: bool, cost: Option<f64>, tokens: Option<Tokens>) -> SessionEvent {
    SessionEvent::Finished {
        success,
        summary: "Erledigt.".into(),
        session_id: Some("agent-1".into()),
        cost_usd: cost,
        tokens,
    }
}

fn sample(id: &str, project: &str, now: i64) -> SessionRecord {
    let mut record = SessionRecord::new(id, PathBuf::from(project), HarnessKind::Claude, now);
    record.begin_turn("Füge eine Suche hinzu\nmit Filter", now);
    record
}

#[test]
fn ereignisse_werden_zu_eintraegen() {
    let mut r = sample("s1", "/p", 100);
    r.apply(
        &SessionEvent::Started {
            session_id: "agent-1".into(),
            model: Some("claude-opus-5-5".into()),
        },
        101,
    );
    r.apply(
        &SessionEvent::Text {
            text: "Ich plane.".into(),
        },
        102,
    );
    r.apply(
        &SessionEvent::Tool {
            name: "Bash".into(),
            detail: "cargo test".into(),
        },
        103,
    );
    r.apply(&SessionEvent::ToolFailed, 104);
    r.apply(
        &SessionEvent::Notice {
            message: "Wiederholung".into(),
        },
        105,
    );
    r.apply(
        &finished(
            true,
            Some(0.25),
            Some(Tokens {
                input: 100,
                output: 20,
            }),
        ),
        106,
    );

    assert_eq!(r.title, "Füge eine Suche hinzu");
    assert_eq!(r.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(r.resume_id.as_deref(), Some("agent-1"));
    assert_eq!(r.status, SessionStatus::Done);
    assert_eq!(r.updated_at, 106);
    assert_eq!(
        r.entries,
        vec![
            Entry::Task {
                text: "Füge eine Suche hinzu\nmit Filter".into(),
                files: Vec::new(),
                checkpoint: None,
            },
            Entry::Text {
                text: "Ich plane.".into()
            },
            Entry::Tool {
                name: "Bash".into(),
                detail: "cargo test".into(),
                failed: true
            },
            Entry::Notice {
                text: "Wiederholung".into()
            },
            Entry::Result {
                success: true,
                summary: "Erledigt.".into(),
                cost: Some(0.25),
                tokens: Some(Tokens {
                    input: 100,
                    output: 20
                })
            },
        ]
    );
}

#[test]
fn nachfragen_summieren_kosten_und_tokens() {
    let mut r = sample("s1", "/p", 100);
    r.apply(
        &finished(
            true,
            Some(0.5),
            Some(Tokens {
                input: 10,
                output: 5,
            }),
        ),
        101,
    );
    r.begin_turn("Und jetzt Tests", 200);
    assert_eq!(r.status, SessionStatus::Running);
    r.apply(
        &finished(
            false,
            Some(0.25),
            Some(Tokens {
                input: 1,
                output: 2,
            }),
        ),
        201,
    );
    assert_eq!(r.cost_usd, Some(0.75));
    assert_eq!(
        r.tokens,
        Some(Tokens {
            input: 11,
            output: 7
        })
    );
    assert_eq!(r.status, SessionStatus::Failed);
    let s = r.summary();
    assert_eq!(s.turns, 2);
    assert!(s.can_resume);
    assert_eq!(s.title, "Füge eine Suche hinzu");
}

#[test]
fn ohne_kostenangabe_bleiben_kosten_leer() {
    let mut r = sample("s1", "/p", 100);
    r.apply(&finished(true, None, None), 101);
    assert_eq!(r.cost_usd, None);
    assert_eq!(r.tokens, None);
}

#[test]
fn sehr_lange_sitzungen_verlieren_zuerst_alte_arbeitsschritte() {
    let mut r = sample("s1", "/p", 100);
    for i in 0..2000 {
        r.apply(
            &SessionEvent::Tool {
                name: "Read".into(),
                detail: format!("datei-{i}"),
            },
            101,
        );
    }
    assert_eq!(r.entries.len(), 1500);
    assert!(matches!(&r.entries[0], Entry::Task { .. }));
    assert!(matches!(&r.entries[1], Entry::Tool { detail, .. } if detail == "datei-501"));
}

#[test]
fn verlauf_wird_gespeichert_und_je_projekt_gelistet() {
    let dir = tempfile::tempdir().unwrap();
    let store = HistoryStore::new(dir.path());
    let mut a = sample("a", "/projekt-1", 100);
    a.apply(&finished(true, Some(0.1), None), 110);
    let b = sample("b", "/projekt-1", 300); // läuft noch
    let c = sample("c", "/projekt-2", 200);
    for r in [&a, &b, &c] {
        store.save(r).unwrap();
    }

    assert_eq!(store.load("a").unwrap(), a);
    let list = store.list(Path::new("/projekt-1"), &["b".to_string()]);
    assert_eq!(
        list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["b", "a"]
    );
    assert_eq!(list[0].status, SessionStatus::Running);

    // Ohne laufenden Prozess gilt eine laufende Sitzung als unterbrochen.
    let list = store.list(Path::new("/projekt-1"), &[]);
    assert_eq!(list[0].status, SessionStatus::Interrupted);

    store.delete("a").unwrap();
    store.delete("a").unwrap();
    assert!(matches!(store.load("a"), Err(HistoryError::NotFound)));
    assert_eq!(store.list(Path::new("/projekt-1"), &[]).len(), 1);
}

#[test]
fn ids_duerfen_keine_pfade_sein() {
    let dir = tempfile::tempdir().unwrap();
    let store = HistoryStore::new(dir.path());
    assert!(is_valid_id("3f2a-77b0"));
    for bad in ["", "../x", "a/b", "a.json", &"x".repeat(65)] {
        assert!(!is_valid_id(bad), "{bad}");
        assert!(matches!(store.load(bad), Err(HistoryError::InvalidId)));
    }
    let leer = HistoryStore::new(&dir.path().join("fehlt"));
    assert!(leer.list(Path::new("/p"), &[]).is_empty());
}

fn usage(
    at: i64,
    project: &str,
    harness: HarnessKind,
    model: Option<&str>,
    cost: Option<f64>,
    tokens: u64,
) -> UsageEntry {
    UsageEntry {
        at,
        project: PathBuf::from(project),
        harness,
        model: model.map(str::to_string),
        cost_usd: cost,
        tokens: (tokens > 0).then_some(Tokens {
            input: tokens,
            output: tokens / 10,
        }),
        kind: None,
        phases: Default::default(),
    }
}

#[test]
fn verbrauch_wird_nach_modell_und_projekt_aufgeschluesselt() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = UsageLedger::new(&dir.path().join("sub").join("usage.jsonl"));
    ledger
        .record(&usage(
            10,
            "/a",
            HarnessKind::Claude,
            Some("opus"),
            Some(1.0),
            1000,
        ))
        .unwrap();
    ledger
        .record(&usage(
            20,
            "/a",
            HarnessKind::Claude,
            Some("opus"),
            Some(0.5),
            500,
        ))
        .unwrap();
    ledger
        .record(&usage(30, "/b", HarnessKind::Codex, None, None, 3000))
        .unwrap();
    ledger
        .record(&usage(40, "/b", HarnessKind::Qwen, Some("qwen3"), None, 0))
        .unwrap();
    // Kaputte Zeilen werden übersprungen.
    std::fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("sub").join("usage.jsonl"))
        .and_then(|mut f| std::io::Write::write_all(&mut f, b"kaputt\n"))
        .unwrap();

    let all = ledger.summary(None, None);
    assert_eq!(all.total.runs, 4);
    assert_eq!(all.total.priced_runs, 2);
    assert_eq!(all.total.cost_usd, 1.5);
    assert_eq!(all.total.input_tokens, 4500);
    assert_eq!(all.total.output_tokens, 450);
    let models: Vec<_> = all
        .by_model
        .iter()
        .map(|g| (g.harness.unwrap(), g.key.as_deref(), g.totals.runs))
        .collect();
    assert_eq!(
        models,
        [
            (HarnessKind::Claude, Some("opus"), 2),
            (HarnessKind::Codex, None, 1),
            (HarnessKind::Qwen, Some("qwen3"), 1)
        ]
    );
    let projects: Vec<_> = all
        .by_project
        .iter()
        .map(|g| g.key.as_deref().unwrap())
        .collect();
    assert_eq!(projects, ["/a", "/b"]);

    let recent = ledger.summary(Some(20), Some(Path::new("/a")));
    assert_eq!(recent.total.runs, 1);
    assert_eq!(recent.total.cost_usd, 0.5);
    assert_eq!(recent.by_project.len(), 1);
}

#[test]
fn ohne_verbrauchsdatei_ist_alles_null() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = UsageLedger::new(&dir.path().join("usage.jsonl"));
    let summary = ledger.summary(None, None);
    assert_eq!(summary.total.runs, 0);
    assert!(summary.by_model.is_empty());
}

#[test]
fn rueckfragen_bleiben_im_verlauf_mit_antwort() {
    let mut record = sample("r", "/p", 1);
    let approval = SessionEvent::Approval {
        request_id: "a".into(),
        tool: "Bash".into(),
        detail: "npm test".into(),
        reason: None,
    };
    let question = SessionEvent::Question {
        request_id: "q".into(),
        questions: vec![],
    };
    record.apply(&approval, 2);
    record.apply(&question, 2);
    record.apply(
        &SessionEvent::Answered {
            request_id: "a".into(),
            summary: "Erlaubt".into(),
        },
        3,
    );
    // Unbekannte oder doppelte Antworten ändern nichts.
    record.apply(
        &SessionEvent::Answered {
            request_id: "a".into(),
            summary: "Abgelehnt".into(),
        },
        3,
    );
    assert_eq!(
        record.entries[1],
        Entry::Request {
            event: approval,
            answered: Some("Erlaubt".into())
        }
    );
    record.apply(&finished(true, None, None), 4);
    assert!(
        matches!(&record.entries[2], Entry::Request { answered: Some(a), .. } if a == "Nicht mehr nötig")
    );

    // Übersteht Speichern und Laden.
    let json = serde_json::to_string(&record).unwrap();
    let back: SessionRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(back.entries, record.entries);
}

#[test]
fn tagesverlauf_aufgabenarten_und_sicherer_csv_export() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = UsageLedger::new(&dir.path().join("usage.jsonl"));
    // 2024-02-29T12:00:00Z (Schaltjahr) = 1709208000
    let mut leap = usage(
        1_709_208_000,
        "=SUM(A1:A2)",
        HarnessKind::Claude,
        Some("opus"),
        Some(1.25),
        1000,
    );
    leap.kind = Some("session".into());
    ledger.record(&leap).unwrap();

    // 2024-03-01T01:00:00Z = 1709254800
    let mut next = usage(
        1_709_254_800,
        "/proj/with,comma",
        HarnessKind::Codex,
        None,
        Some(0.75),
        500,
    );
    next.kind = Some("flow".into());
    ledger.record(&next).unwrap();

    // Alt-Zeile ohne Feld `kind` muss lesbar bleiben.
    std::fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("usage.jsonl"))
        .and_then(|mut f| {
            std::io::Write::write_all(
                &mut f,
                br#"{"at":1709254800,"project":"/legacy","harness":"qwen","model":null,"cost_usd":null,"tokens":null}"#,
            )
            .and_then(|()| std::io::Write::write_all(&mut f, b"\n"))
        })
        .unwrap();

    let summary = ledger.summary(None, None);
    assert_eq!(summary.daily.len(), 2);
    assert_eq!(summary.daily[0].date, "2024-02-29");
    assert_eq!(summary.daily[1].date, "2024-03-01");
    assert_eq!(summary.daily[1].totals.runs, 2);
    assert_eq!(summary.by_kind.len(), 3);

    let csv = ledger.export_csv(None, None, None);
    assert!(csv.starts_with(
        "date,timestamp,project,harness,model,kind,cost_usd,input_tokens,output_tokens\n"
    ));
    assert!(
        csv.contains("'=SUM(A1:A2)"),
        "Formelzeichen muss neutralisiert werden: {csv}"
    );
    assert!(
        csv.contains("\"/proj/with,comma\""),
        "Komma muss gequotet werden: {csv}"
    );
}

#[test]
fn budget_stufen_speichern_und_validieren() {
    use devwerft_core::history::{BudgetConfig, BudgetLevel, BudgetStore, evaluate_budget};
    let dir = tempfile::tempdir().unwrap();
    let store = BudgetStore::new(&dir.path().join("budget.json"));
    assert_eq!(store.load().unwrap().warn_percent, 80);

    let ok = evaluate_budget(10.0, 50.0, 80).unwrap();
    assert_eq!(ok.level, BudgetLevel::Ok);
    let warn = evaluate_budget(40.0, 50.0, 80).unwrap();
    assert_eq!(warn.level, BudgetLevel::Warn);
    let over = evaluate_budget(55.0, 50.0, 80).unwrap();
    assert_eq!(over.level, BudgetLevel::Exceeded);
    assert!(evaluate_budget(1.0, 0.0, 80).is_none());

    let mut cfg = BudgetConfig {
        monthly_usd: Some(-5.0),
        ..Default::default()
    };
    assert!(store.save(&cfg).is_err());
    cfg.monthly_usd = Some(f64::NAN);
    assert!(store.save(&cfg).is_err());
    cfg.monthly_usd = Some(25.0);
    cfg.warn_percent = 0;
    assert!(store.save(&cfg).is_err());

    cfg.warn_percent = 75;
    cfg.per_project_usd.insert("/proj".into(), 10.0);
    store.save(&cfg).unwrap();
    assert_eq!(store.load().unwrap(), cfg);

    std::fs::write(dir.path().join("budget.json"), "{kaputt").unwrap();
    assert_eq!(store.load().unwrap(), BudgetConfig::default());
}

#[test]
fn die_nutzungsgrenze_bleibt_bis_zum_naechsten_auftrag() {
    let mut r = sample("s1", "/p", 1);
    r.apply(&SessionEvent::Limit { until: Some(500) }, 2);
    r.apply(&finished(false, None, None), 3);
    assert_eq!(r.summary().limit.unwrap().until, Some(500));
    // Mit Unterhaltung genügt ein Satz.
    let id = r.carry_on("Mach dort weiter.");
    let next = r.begin_queued(4).unwrap();
    assert_eq!((next.id, next.text.as_str()), (id, "Mach dort weiter."));
    assert_eq!(r.limit, None);
}

#[test]
fn ohne_unterhaltung_kommt_der_auftrag_noch_einmal_mit() {
    let mut r = SessionRecord::new("s", PathBuf::from("/p"), HarnessKind::Codex, 1);
    r.begin_turn("Baue die Suche", 1);
    if let Some(Entry::Task { files, .. }) = r.entries.last_mut() {
        files.push("skizze.png".into());
    }
    r.carry_on("Mach dort weiter.");
    let next = r.begin_queued(2).unwrap();
    assert_eq!(next.text, "Mach dort weiter.\n\nBaue die Suche");
    assert_eq!(next.files, ["skizze.png"]);
    // Beim zweiten Mal wächst der Auftrag nicht.
    r.carry_on("Mach dort weiter.");
    let again = r.begin_queued(3).unwrap();
    assert_eq!(again.text, "Mach dort weiter.\n\nBaue die Suche");
}

#[test]
fn alle_sitzungen_eines_ordners_neueste_zuerst() {
    let dir = tempfile::tempdir().unwrap();
    let store = HistoryStore::new(&dir.path().join("parallel"));
    assert!(store.all().is_empty());
    for (id, at) in [("alt", 1), ("neu", 2)] {
        store.save(&sample(id, "/p", at)).unwrap();
    }
    std::fs::write(dir.path().join("parallel/kaputt.json"), "{").unwrap();
    let ids: Vec<_> = store.all().into_iter().map(|r| r.id).collect();
    assert_eq!(ids, ["neu", "alt"]);
}
