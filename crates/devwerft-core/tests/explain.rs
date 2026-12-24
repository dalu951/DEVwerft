//! Auswahlfragen einfach erklären (ADR-0107).

use std::collections::VecDeque;

use devwerft_core::explain::{Choice, ChoiceOption, ExplainError, explain};
use devwerft_core::flow::{Agent, AgentReply, AgentStep, FlowError};

/// Antwortet nach Drehbuch und merkt sich die Aufträge.
struct Scripted {
    replies: VecDeque<(bool, String)>,
    prompts: Vec<String>,
}

impl Scripted {
    fn new(replies: &[(bool, &str)]) -> Self {
        Self {
            replies: replies.iter().map(|(ok, t)| (*ok, t.to_string())).collect(),
            prompts: Vec::new(),
        }
    }
}

impl Agent for Scripted {
    fn run(
        &mut self,
        step: &AgentStep,
        _activity: &mut dyn FnMut(&str, &str),
    ) -> Result<AgentReply, FlowError> {
        assert!(step.read_only, "eine Erklärung ändert nie etwas");
        self.prompts.push(step.prompt.clone());
        let (success, summary) = self.replies.pop_front().expect("zu viele Schritte");
        Ok(AgentReply { success, summary })
    }
}

fn choice() -> Choice {
    let option = |label: &str, description: &str| ChoiceOption {
        label: label.into(),
        description: description.into(),
    };
    Choice {
        question: "Welche Datenbank?".into(),
        options: vec![option("SQLite", "eine Datei"), option("PostgreSQL", "")],
        topic: "Ein Rezeptbuch für die Familie".into(),
    }
}

const GOOD: &str = r#"Gern!
```json
{"about":"Wo deine Rezepte liegen.","options":[
 {"meaning":"Wie ein Heft in deiner Schublade.","good":"Für dich allein.","mind":"Nur an einem Ort."},
 {"meaning":"Wie ein Archiv mit Pförtner."}],"advice":"Nimm das Heft."}
```"#;

#[test]
fn erklaert_jede_moeglichkeit_in_ihrer_reihenfolge() {
    let mut agent = Scripted::new(&[(true, GOOD)]);
    let found = explain(&mut agent, &choice(), "de").unwrap();
    assert_eq!(found.about, "Wo deine Rezepte liegen.");
    assert_eq!(found.options[0].good, "Für dich allein.");
    assert!(found.options[1].meaning.contains("Archiv") && found.options[1].mind.is_empty());
    assert_eq!(found.advice, "Nimm das Heft.");

    let prompt = &agent.prompts[0];
    for part in [
        "Question: Welche Datenbank?",
        "Option 1: SQLite (eine Datei)",
        "Option 2: PostgreSQL\n",
        "Ein Rezeptbuch für die Familie",
        "in German",
        "Exactly 2 entries",
    ] {
        assert!(prompt.contains(part), "{part} fehlt in {prompt}");
    }
    let mut agent = Scripted::new(&[(true, GOOD)]);
    explain(&mut agent, &choice(), "en").unwrap();
    assert!(agent.prompts[0].contains("in English"));
}

#[test]
fn eine_unpassende_antwort_wird_einmal_nachgebessert() {
    let one = r#"{"about":"x","options":[{"meaning":"y"}]}"#;
    let mut agent = Scripted::new(&[(true, one), (true, GOOD)]);
    assert!(explain(&mut agent, &choice(), "de").is_ok());
    assert!(agent.prompts[1].contains("options needs exactly 2 entries"));

    for bad in [
        "Klar, mache ich",
        r#"{"about":" ","options":[{"meaning":"a"},{"meaning":"b"}]}"#,
        r#"{"about":"x","options":[{"meaning":"a"},{"meaning":""}]}"#,
        r#"{"about":"x","options":["a","b"]}"#,
    ] {
        let mut agent = Scripted::new(&[(true, bad), (true, bad)]);
        let end = explain(&mut agent, &choice(), "de");
        assert!(matches!(end, Err(ExplainError::Unreadable)), "{bad}");
    }
}

#[test]
fn ein_abbruch_nennt_den_grund() {
    let mut agent = Scripted::new(&[(false, "Nicht angemeldet")]);
    let err = explain(&mut agent, &choice(), "de").unwrap_err();
    assert_eq!(err.to_string(), "Nicht angemeldet");
    let mut agent = Scripted::new(&[(false, " ")]);
    let err = explain(&mut agent, &choice(), "de").unwrap_err();
    assert_eq!(err.to_string(), "Der Agent hat abgebrochen.");
}

#[test]
fn ohne_frage_oder_moeglichkeiten_startet_kein_agent() {
    let mut empty = choice();
    empty.options.clear();
    let mut blank = choice();
    blank.question = " ".into();
    let mut many = choice();
    many.options = vec![ChoiceOption::default(); 13];
    for choice in [empty, blank, many] {
        let mut agent = Scripted::new(&[]);
        let end = explain(&mut agent, &choice, "de");
        assert!(matches!(end, Err(ExplainError::Nothing)));
    }
}

#[test]
fn langes_wird_gekuerzt() {
    let mut long = choice();
    long.topic = "ä".repeat(50_000);
    long.options[0].description = "ö".repeat(50_000);
    let mut agent = Scripted::new(&[(true, GOOD)]);
    explain(&mut agent, &long, "de").unwrap();
    assert!(agent.prompts[0].chars().count() < 8_000);
}
