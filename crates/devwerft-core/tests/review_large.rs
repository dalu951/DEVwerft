//! Große Pull Requests in Portionen und mit zwei Agenten prüfen (ADR-0087).

use std::cell::RefCell;

use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError};
use devwerft_core::forge::PullRequest;
use devwerft_core::harness::{HarnessKind, Tokens};
use devwerft_core::history::{UsageEntry, UsageLedger};
use devwerft_core::review::{
    Limits, Plan, PrDiff, Progress, Review, ReviewError, Seat, Severity, SkipReason, Stance,
    Verdict, estimate, plan, render_comment, review,
};
use tempfile::TempDir;

const CLAUDE: HarnessKind = HarnessKind::Claude;
const CODEX: HarnessKind = HarnessKind::Codex;

fn limits(parts: usize) -> Limits {
    Limits {
        part: 80_000,
        parts,
    }
}

fn pr() -> PullRequest {
    PullRequest {
        number: 7,
        title: "Umbau".into(),
        state: "open".into(),
        draft: false,
        author: "kollegin".into(),
        head: "umbau".into(),
        base: "main".into(),
        html_url: "https://example.org/pr/7".into(),
        sha: None,
    }
}

fn file(name: &str, lines: usize, last: &str) -> String {
    let body: String = (1..lines)
        .map(|n| format!("+let wert_{n} = {n}; // x\n"))
        .collect();
    format!(
        "diff --git a/{name} b/{name}\nnew file mode 100644\n--- /dev/null\n+++ b/{name}\n\
         @@ -0,0 +1,{lines} @@\n{body}+{last}\n"
    )
}

/// Mehrere Dateien, zusammen über 300.000 Zeichen, der Fehler ganz am Ende.
fn large() -> PrDiff {
    let mut diff = String::new();
    for n in 0..5 {
        diff.push_str(&file(&format!("src/teil_{n}.rs"), 1_500, "ende();"));
    }
    diff.push_str(&file("src/z.rs", 4_000, "loesche_alles_ohne_nachfrage();"));
    assert!(diff.len() > 300_000, "{}", diff.len());
    PrDiff {
        head_sha: "abc1234".into(),
        generated: vec!["Cargo.lock".into()],
        diff,
    }
}

fn small() -> Plan {
    let diff = file("src/a.rs", 20, "gefaehrlich();");
    plan(
        &PrDiff {
            head_sha: "abc1234".into(),
            generated: vec![],
            diff,
        },
        limits(1),
    )
}

/// Antwortet mit einer Funktion und merkt sich alle Aufträge.
struct Fake<F>(F, Vec<String>, usize);

impl<F: FnMut(&str) -> Result<AgentReply, FlowError>> Agent for Fake<F> {
    fn run(
        &mut self,
        step: &AgentStep,
        _: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        assert!(step.read_only);
        self.1.push(step.prompt.clone());
        (self.0)(&step.prompt)
    }
    fn forget(&mut self) {
        self.2 += 1;
    }
}

fn fake<F: FnMut(&str) -> Result<AgentReply, FlowError>>(answer: F) -> Fake<F> {
    Fake(answer, vec![], 0)
}

fn says(text: &str) -> Result<AgentReply, FlowError> {
    Ok(AgentReply {
        success: true,
        summary: text.into(),
    })
}

fn finds(severity: &str, line: u32, message: &str) -> Result<AgentReply, FlowError> {
    says(&format!(
        r#"{{"verdict":"comment","summary":"Gelesen.","findings":[
            {{"severity":"{severity}","file":"src/a.rs","line":{line},"message":"{message}"}}]}}"#
    ))
}

const NOTHING: &str = r#"{"verdict":"approve","summary":"Gut.","findings":[]}"#;

fn both(plan: &Plan, a: &mut dyn Agent, b: &mut dyn Agent) -> Result<Review, ReviewError> {
    let mut seats = [
        Seat {
            harness: CLAUDE,
            agent: a,
        },
        Seat {
            harness: CODEX,
            agent: b,
        },
    ];
    review(&mut seats, &pr(), plan, 1, &mut |_| {})
}

fn alone(plan: &Plan, agent: &mut dyn Agent) -> Result<Review, ReviewError> {
    let mut seats = [Seat {
        harness: CLAUDE,
        agent,
    }];
    review(&mut seats, &pr(), plan, 1, &mut |_| {})
}

#[test]
fn fehler_am_ende_eines_riesigen_diffs_wird_gefunden() {
    // Auch ohne Aufsicht.
    let plan = plan(&large(), limits(6));
    assert_eq!(plan.parts.len(), 5);
    let mut agent = fake(|prompt| {
        if prompt.contains("reviewed in parts") {
            assert!(prompt.contains("Note: z() braucht 2 Werte"));
            assert!(prompt.contains("src/z.rs:4000"));
            return says(r#"{"summary":"Insgesamt gefährlich.","findings":[]}"#);
        }
        if !prompt.contains("+loesche_alles_ohne_nachfrage();") {
            return says(NOTHING);
        }
        says(
            r#"{"verdict":"request-changes","summary":"Oh.","notes":["z() braucht 2 Werte"],
            "findings":[{"severity":"critical","file":"src/z.rs","line":4000,"message":"Löscht alles"}]}"#,
        )
    });
    let mut steps = vec![];
    let mut seats = [Seat {
        harness: CLAUDE,
        agent: &mut agent,
    }];
    let result = review(&mut seats, &pr(), &plan, 1, &mut |p| steps.push(p)).unwrap();

    assert_eq!(result.verdict, Verdict::RequestChanges);
    assert_eq!(result.findings[0].line, Some(4000));
    assert_eq!(result.summary, "Insgesamt gefährlich.");
    assert_eq!(result.files.len(), 6);
    assert_eq!(result.parts, 5);
    // Jede Portion beginnt ohne die vorige und kennt die übrigen Dateien.
    assert_eq!((agent.1.len(), agent.2), (6, 6));
    assert!(agent.1.iter().all(|p| p.len() < 100_000));
    assert!(agent.1[0].contains("part 1 of 5") && agent.1[0].contains("src/z.rs"));
    assert!(agent.1[0].contains("Cargo.lock"));
    assert_eq!(steps.len(), 6);
    assert_eq!(steps[5], Progress::Merge { harness: CLAUDE });

    let comment = render_comment(&result);
    assert!(comment.contains("Geprüfte Dateien (6): `src/teil_0.rs`"));
    assert!(comment.contains("teilweise geprüft (1): `Cargo.lock` (erzeugte Datei)"));
}

#[test]
fn was_nicht_mehr_passt_steht_im_bericht_und_verhindert_die_freigabe() {
    let plan = plan(&large(), limits(2));
    assert_eq!(plan.parts.len(), 2);
    let result = alone(&plan, &mut fake(|_| says(NOTHING))).unwrap();
    assert_eq!(result.verdict, Verdict::Comment);
    let z = result.skipped.iter().find(|s| s.file == "src/z.rs");
    assert_eq!(z.unwrap().reason, SkipReason::TooLarge);
    assert!(!result.files.contains(&"src/z.rs".to_string()));
    assert!(render_comment(&result).contains("`src/z.rs` (zu viel für einen Durchgang)"));
}

#[test]
fn abbruch_mittendrin_behaelt_was_schon_geprueft_ist() {
    let plan = plan(&large(), limits(12));
    let mut runs = 0;
    let mut agent = fake(|_| {
        runs += 1;
        match runs {
            1 => finds("low", 3, "Name unklar"),
            2 => says(NOTHING),
            _ => Err(FlowError::Budget("Budget aufgebraucht".into())),
        }
    });
    let result = alone(&plan, &mut agent).unwrap();
    assert_eq!(agent.1.len(), 3);
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.verdict, Verdict::Comment);
    assert_eq!(result.summary, "Gelesen.\n\nGut.");
    let interrupted = |f: &str| {
        let s = result.skipped.iter().find(|s| s.file == f);
        s.is_some_and(|s| s.reason == SkipReason::Interrupted)
    };
    assert!(interrupted("src/z.rs") && !interrupted("src/teil_0.rs"));

    let stopped = alone(&plan, &mut fake(|_| Err(FlowError::Cancelled)));
    assert_eq!(stopped.unwrap_err(), ReviewError::Cancelled);
}

#[test]
fn ein_einzelner_aussetzer_stoppt_nicht_zwei_schon() {
    let plan = plan(&large(), limits(12));
    let failed = || {
        Ok(AgentReply {
            success: false,
            summary: "Überlastet".into(),
        })
    };
    let mut runs = 0;
    let mut agent = fake(|_| {
        runs += 1;
        if runs == 2 { failed() } else { says(NOTHING) }
    });
    let result = alone(&plan, &mut agent).unwrap();
    // Fünf Portionen und das Zusammenführen.
    assert_eq!(agent.1.len(), 6);
    assert_eq!(result.verdict, Verdict::Comment);

    let mut agent = fake(|_| failed());
    assert_eq!(
        alone(&plan, &mut agent).unwrap_err().to_string(),
        "Überlastet"
    );
    assert_eq!(agent.1.len(), 2);
}

#[test]
fn zwei_agenten_pruefen_unabhaengig_und_uneinigkeit_bleibt_sichtbar() {
    let mut a = fake(|p| {
        if p.contains("Findings of the other reviewer") {
            // Der gemeinsame Befund ist schon geklärt, bleibt der eigene von Codex.
            assert!(p.contains("A1: [Low] src/a.rs:5 Name unklar") && !p.contains("A2:"));
            return says(r#"{"answers":[{"id":1,"stance":"unsure","reason":"Geschmackssache"}]}"#);
        }
        says(
            r#"{"verdict":"request-changes","summary":"Zwei Fehler.","findings":[
            {"severity":"high","file":"src/a.rs","line":20,"message":"Gefährlicher Aufruf"},
            {"severity":"high","file":"src/a.rs","line":2,"message":"Überlauf"}]}"#,
        )
    });
    let mut b = fake(|p| {
        if p.contains("Findings of the other reviewer") {
            assert!(p.contains("A1: [High] src/a.rs:2 Überlauf"));
            assert!(p.contains("+gefaehrlich();"));
            return says(
                r#"{"answers":[
                {"id":"A1","stance":"disagree","reason":"Der Wert ist fest."},
                {"id":"A2","stance":"agree","same_as":"B1","reason":""}]}"#,
            );
        }
        assert!(!p.contains("Überlauf"), "nicht unabhängig: {p}");
        says(
            r#"{"verdict":"comment","summary":"Fast gut.","findings":[
            {"severity":"critical","file":"src/a.rs","line":20,"message":"Aufruf löscht Daten"},
            {"severity":"low","file":"src/a.rs","line":5,"message":"Name unklar"}]}"#,
        )
    });
    let result = both(&small(), &mut a, &mut b).unwrap();
    // Genau eine Stellungnahme je Agent.
    assert_eq!((a.1.len(), b.1.len()), (2, 2));

    let seen: Vec<_> = result
        .findings
        .iter()
        .map(|f| {
            let o = f.opinion.as_ref().unwrap();
            (
                f.severity,
                f.message.as_str(),
                f.found_by.unwrap(),
                o.by,
                o.stance,
            )
        })
        .collect();
    use Stance::*;
    assert_eq!(
        seen,
        [
            // Derselbe Befund steht einmal da, mit der strengeren Einstufung.
            (
                Severity::Critical,
                "Gefährlicher Aufruf",
                CLAUDE,
                CODEX,
                Agree
            ),
            (Severity::High, "Überlauf", CLAUDE, CODEX, Disagree),
            (Severity::Low, "Name unklar", CODEX, CLAUDE, Unsure),
        ]
    );
    assert_eq!(
        result.summary,
        "Claude Code: Zwei Fehler.\n\nCodex: Fast gut."
    );
    let verdicts: Vec<_> = result.reviewers.iter().map(|r| r.verdict).collect();
    assert_eq!(verdicts, [Some(Verdict::RequestChanges); 2]);
    let comment = render_comment(&result);
    assert!(comment.contains("Überlauf _Codex widerspricht: Der Wert ist fest._ |"));
    assert!(comment.contains("- Claude Code: Nachbessern\n- Codex: Nachbessern\n"));
    assert!(comment.contains("(Claude Code, Codex)"));
}

#[test]
fn bestrittener_schwerer_befund_zaehlt_bis_ein_mensch_entscheidet() {
    let mut a = fake(|_| finds("high", 2, "Überlauf"));
    let mut b = fake(|p| {
        if p.contains("Findings of the other reviewer") {
            says(r#"{"answers":[{"id":"A1","stance":"disagree","reason":"Nein."}]}"#)
        } else {
            says(NOTHING)
        }
    });
    let result = both(&small(), &mut a, &mut b).unwrap();
    assert_eq!(result.verdict, Verdict::RequestChanges);
    // Ohne Befunde des zweiten gibt es nichts mehr zu fragen.
    assert_eq!((a.1.len(), b.1.len()), (1, 2));
}

#[test]
fn faellt_einer_aus_zaehlt_der_andere_und_die_luecke_steht_dabei() {
    let mut a = fake(|_| finds("low", 2, "Name unklar"));
    let mut b = fake(|_| Err(FlowError::Agent("Codex ist nicht angemeldet".into())));
    let result = both(&small(), &mut a, &mut b).unwrap();
    assert_eq!(b.1.len(), 1);
    assert_eq!(result.findings[0].opinion, None);
    assert_eq!(result.files, ["src/a.rs"]);
    let codex = &result.reviewers[1];
    assert_eq!((codex.verdict, codex.missed.len()), (None, 1));
    assert!(codex.error.as_ref().unwrap().contains("nicht angemeldet"));
    assert!(render_comment(&result).contains("- Codex: hat nicht geprüft"));
}

#[test]
fn unbrauchbare_stellungnahme_verliert_keinen_befund() {
    for answer in [
        "Weiß nicht.",
        r#"{"answers":[{"id":"A9","stance":"agree"},{"id":"A0"},{"id":"A1","stance":"?"}]}"#,
        r#"{"answers":[{"id":"A1","stance":"agree","same_as":"B7"}]}"#,
    ] {
        let mut a = fake(|p| {
            if p.contains("Findings of the other") {
                says(answer)
            } else {
                finds("low", 2, "Eins")
            }
        });
        let mut b = fake(|p| {
            if p.contains("Findings of the other") {
                says(answer)
            } else {
                finds("low", 9, "Zwei")
            }
        });
        let result = both(&small(), &mut a, &mut b).unwrap();
        assert_eq!(result.findings.len(), 2, "{answer}");
    }
}

#[test]
fn nur_gesperrte_dateien_brauchen_keinen_agenten() {
    let diff = PrDiff {
        head_sha: "a".into(),
        generated: vec!["yarn.lock".into()],
        diff: String::new(),
    };
    let mut agent = fake(|_| panic!("kein Lauf nötig"));
    let result = alone(&plan(&diff, limits(1)), &mut agent).unwrap();
    assert_eq!(result.verdict, Verdict::Comment);
    assert!(result.summary.contains("nur Dateien"));
}

#[test]
fn kosten_stehen_vorher_fest_und_decken_alle_laeufe() {
    let plan = plan(&large(), limits(12));
    let parts = plan.parts.len() as u64;
    let one = estimate(&plan, &[Some(0.000_01)]);
    assert_eq!(one.runs, parts + 1);
    assert!(one.tokens > 100_000 + one.runs * 10_000);
    assert!((one.cost_usd.unwrap() - one.tokens as f64 * 0.000_01).abs() < 1e-9);

    let two = estimate(&plan, &[Some(0.000_01), None]);
    assert_eq!(two.runs, 2 * parts + 3);
    assert_eq!(two.cost_usd, None);

    // So viele Läufe werden es auch höchstens.
    let runs = RefCell::new(0);
    let answer = |p: &str| {
        *runs.borrow_mut() += 1;
        let _ = p;
        finds("low", *runs.borrow(), &format!("Nummer {}", runs.borrow()))
    };
    both(&plan, &mut fake(answer), &mut fake(answer)).unwrap();
    assert_eq!(u64::from(*runs.borrow()), two.runs);
}

#[test]
fn preis_je_token_kommt_aus_eigenen_laeufen_mit_demselben_modell() {
    let dir = TempDir::new().unwrap();
    let ledger = UsageLedger::new(&dir.path().join("usage.jsonl"));
    assert_eq!(ledger.rate(CLAUDE, None), None);
    for (model, cost) in [("klein", Some(1.0)), ("gross", Some(3.0)), ("gross", None)] {
        ledger
            .record(&UsageEntry {
                at: 1,
                project: "/p".into(),
                harness: CLAUDE,
                model: Some(model.into()),
                cost_usd: cost,
                tokens: Some(Tokens {
                    input: 900,
                    output: 100,
                }),
                kind: None,
                phases: Default::default(),
            })
            .unwrap();
    }
    assert_eq!(ledger.rate(CLAUDE, Some("gross")), Some(0.003));
    assert_eq!(ledger.rate(CLAUDE, None), Some(0.002));
    assert_eq!(ledger.rate(CLAUDE, Some("neu")), None);
    assert_eq!(ledger.rate(CODEX, None), None);
}

#[test]
fn kommentar_bleibt_klein_genug_fuer_den_dienst() {
    let mut agent = fake(|p| {
        if p.contains("reviewed in parts") {
            assert!(p.len() < 90_000, "{}", p.len());
            return says("{\"summary\":\"Viel.\"}");
        }
        // Auch mit vielen langen Befunden passt der Auftrag in ein Argument.
        assert!(p.len() < 120_000, "{}", p.len());
        let long = "x".repeat(2_000);
        let findings: Vec<String> = (1..=30)
            .map(|n| {
                format!(
                    r#"{{"severity":"low","file":"src/z.rs","line":{n},"message":"{n} {long}"}}"#
                )
            })
            .collect();
        says(&format!(
            r#"{{"summary":"Viel.","findings":[{}]}}"#,
            findings.join(",")
        ))
    });
    let result = alone(&plan(&large(), limits(12)), &mut agent).unwrap();
    let comment = render_comment(&result);
    assert!(comment.len() < 30_000, "{}", comment.len());
    assert!(comment.contains("Weitere Befunde, für die hier kein Platz ist: "));
}
