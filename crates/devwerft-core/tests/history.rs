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
                text: "Füge eine Suche hinzu\nmit Filter".into()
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
