//! Antworten auf Freigaben und Fragen des Agenten (ADR-0026). Devwerft
//! antwortet im Steuerprotokoll von Claude Code mit einer `control_response`
//! auf stdin. Die vollständige Eingabe der Anfrage bleibt dabei auf dem
//! Desktop (siehe [`OpenRequest`]).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::stream::OpenRequest;

/// Höchstlänge einer frei geschriebenen Antwort oder Begründung.
const MAX_TEXT: usize = 2000;

/// Was Nutzer auf eine Anfrage antworten. Kommt vom Desktop oder vom Handy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Answer {
    /// Freigabe erteilen.
    Allow,
    /// Ablehnen, optional mit einem Hinweis an den Agenten.
    Deny {
        #[serde(default)]
        message: Option<String>,
    },
    /// Fragen beantworten: Frage → gewählte Antwort(en). Mehrere Antworten
    /// einer Mehrfachauswahl stehen durch Komma getrennt in einem Text, so
    /// wie Claude Code es erwartet. Eigener Text ist erlaubt.
    Choose { answers: BTreeMap<String, String> },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AnswerError {
    #[error("Diese Anfrage ist schon beantwortet oder nicht mehr offen.")]
    NotOpen,
    #[error("Auf eine Frage bitte mit einer Auswahl antworten oder sie ablehnen.")]
    QuestionNeedsChoice,
    #[error("Eine Freigabe kann nur erlaubt oder abgelehnt werden.")]
    ApprovalNeedsDecision,
    #[error("Bitte jede Frage beantworten.")]
    Incomplete,
    #[error("Der Agent hört nicht mehr zu.")]
    Closed,
}

/// So oft geht es nach einer Ablehnung ohne den Menschen weiter, falls der
/// Agent dafür seinen Durchgang abbricht. Danach versucht er nur noch dasselbe.
pub(super) const MAX_NUDGES: usize = 5;

/// Sagt dem Agenten nach einer Ablehnung, wie es weitergeht.
pub(super) const DENIED: &str = "The user denied this action. Do not retry it; continue another \
                                 way or explain what you need.";

/// Eine geprüfte Antwort, unabhängig vom Protokoll des Agenten.
pub(super) enum Decision {
    Allow,
    Deny {
        /// Was der Agent dazu erfährt.
        text: String,
        /// Der Mensch hat selbst etwas dazu geschrieben.
        noted: bool,
    },
    /// Frage → Antwort, für jede gestellte Frage.
    Choose(Map<String, Value>),
}

/// Prüft, ob die Antwort zur Anfrage passt, und fasst sie für Verlauf und Handy
/// zusammen.
pub(super) fn decide(
    open: &OpenRequest,
    answer: &Answer,
) -> Result<(Decision, String), AnswerError> {
    match (open.is_question(), answer) {
        (false, Answer::Allow) => Ok((Decision::Allow, "Erlaubt".into())),
        (question, Answer::Deny { message }) => {
            let note = message
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(|m| clip(m, MAX_TEXT));
            let (text, summary) = match (&note, question) {
                (Some(note), _) => (
                    format!("The user declined: {note}"),
                    format!("Abgelehnt: {note}"),
                ),
                (None, true) => (
                    "The user chose not to answer. Continue with your best judgment and say which assumption you made.".into(),
                    "Nicht beantwortet".into(),
                ),
                (None, false) => (DENIED.into(), "Abgelehnt".into()),
            };
            let noted = note.is_some();
            Ok((Decision::Deny { text, noted }, summary))
        }
        (true, Answer::Choose { answers }) => {
            let asked = open.input.get("questions").and_then(Value::as_array);
            let mut chosen = Map::new();
            for question in asked
                .into_iter()
                .flatten()
                .filter_map(|q| q.get("question").and_then(Value::as_str))
            {
                let answer = answers
                    .get(question)
                    .map(|a| a.trim())
                    .filter(|a| !a.is_empty())
                    .ok_or(AnswerError::Incomplete)?;
                chosen.insert(question.into(), Value::String(clip(answer, MAX_TEXT)));
            }
            if chosen.is_empty() {
                return Err(AnswerError::Incomplete);
            }
            let summary = chosen
                .values()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" · ");
            Ok((Decision::Choose(chosen), format!("Antwort: {summary}")))
        }
        (true, Answer::Allow) => Err(AnswerError::QuestionNeedsChoice),
        (false, Answer::Choose { .. }) => Err(AnswerError::ApprovalNeedsDecision),
    }
}

/// Baut die Antwortzeile für stdin und eine kurze Zusammenfassung für
/// Verlauf und Handy.
pub fn control_response(
    open: &OpenRequest,
    answer: &Answer,
) -> Result<(String, String), AnswerError> {
    let (decision, summary) = decide(open, answer)?;
    let response = match decision {
        Decision::Allow => json!({ "behavior": "allow", "updatedInput": open.input }),
        Decision::Deny { text, .. } => json!({ "behavior": "deny", "message": text }),
        Decision::Choose(chosen) => {
            let mut input = open.input.clone();
            input["answers"] = Value::Object(chosen);
            json!({ "behavior": "allow", "updatedInput": input })
        }
    };
    let line = json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": open.request_id,
            "response": response,
        },
    })
    .to_string();
    Ok((line, summary))
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approval() -> OpenRequest {
        OpenRequest {
            request_id: "r1".into(),
            tool: "Bash".into(),
            input: json!({ "command": "npm test" }),
        }
    }

    fn question() -> OpenRequest {
        OpenRequest {
            request_id: "r2".into(),
            tool: "AskUserQuestion".into(),
            input: json!({ "questions": [
                { "question": "Welche Datenbank?", "header": "DB", "multiSelect": false,
                  "options": [{ "label": "SQLite", "description": "" }] },
                { "question": "Welche Tests?", "header": "Tests", "multiSelect": true,
                  "options": [{ "label": "Unit", "description": "" }] }
            ] }),
        }
    }

    fn parse(line: &str) -> Value {
        serde_json::from_str(line).unwrap()
    }

    #[test]
    fn erlauben_gibt_die_eingabe_unveraendert_zurueck() {
        let (line, summary) = control_response(&approval(), &Answer::Allow).unwrap();
        let v = parse(&line);
        assert_eq!(v["type"], "control_response");
        assert_eq!(v["response"]["request_id"], "r1");
        assert_eq!(v["response"]["response"]["behavior"], "allow");
        assert_eq!(
            v["response"]["response"]["updatedInput"]["command"],
            "npm test"
        );
        assert_eq!(summary, "Erlaubt");
        assert!(!line.contains('\n'));
    }

    #[test]
    fn ablehnen_mit_und_ohne_hinweis() {
        let (line, summary) =
            control_response(&approval(), &Answer::Deny { message: None }).unwrap();
        let v = parse(&line);
        assert_eq!(v["response"]["response"]["behavior"], "deny");
        assert!(
            v["response"]["response"]["message"]
                .as_str()
                .unwrap()
                .contains("denied")
        );
        assert_eq!(summary, "Abgelehnt");

        let deny = Answer::Deny {
            message: Some(" Bitte erst die Tests ".into()),
        };
        let (line, summary) = control_response(&approval(), &deny).unwrap();
        assert!(
            parse(&line)["response"]["response"]["message"]
                .as_str()
                .unwrap()
                .ends_with("Bitte erst die Tests")
        );
        assert_eq!(summary, "Abgelehnt: Bitte erst die Tests");
    }

    #[test]
    fn fragen_werden_mit_answers_beantwortet() {
        let answers = BTreeMap::from([
            ("Welche Datenbank?".to_string(), "SQLite".to_string()),
            ("Welche Tests?".to_string(), "Unit, E2E".to_string()),
            ("Nicht gefragt".to_string(), "egal".to_string()),
        ]);
        let (line, summary) = control_response(&question(), &Answer::Choose { answers }).unwrap();
        let v = parse(&line);
        let input = &v["response"]["response"]["updatedInput"];
        assert_eq!(v["response"]["response"]["behavior"], "allow");
        assert_eq!(input["answers"]["Welche Datenbank?"], "SQLite");
        assert_eq!(input["answers"]["Welche Tests?"], "Unit, E2E");
        assert!(input["answers"].get("Nicht gefragt").is_none());
        assert_eq!(input["questions"].as_array().unwrap().len(), 2);
        assert_eq!(summary, "Antwort: SQLite · Unit, E2E");
    }

    #[test]
    fn unvollstaendige_oder_falsche_antworten_werden_abgelehnt() {
        let partial = BTreeMap::from([("Welche Datenbank?".to_string(), "SQLite".to_string())]);
        assert_eq!(
            control_response(&question(), &Answer::Choose { answers: partial }),
            Err(AnswerError::Incomplete)
        );
        assert_eq!(
            control_response(&question(), &Answer::Allow),
            Err(AnswerError::QuestionNeedsChoice)
        );
        assert_eq!(
            control_response(
                &approval(),
                &Answer::Choose {
                    answers: BTreeMap::new()
                }
            ),
            Err(AnswerError::ApprovalNeedsDecision)
        );
        let (_, summary) = control_response(&question(), &Answer::Deny { message: None }).unwrap();
        assert_eq!(summary, "Nicht beantwortet");
    }

    #[test]
    fn antwort_kommt_als_json_vom_handy() {
        let answer: Answer =
            serde_json::from_value(json!({ "kind": "choose", "answers": { "a": "b" } })).unwrap();
        assert!(matches!(answer, Answer::Choose { .. }));
        let answer: Answer = serde_json::from_value(json!({ "kind": "deny" })).unwrap();
        assert_eq!(answer, Answer::Deny { message: None });
    }
}
