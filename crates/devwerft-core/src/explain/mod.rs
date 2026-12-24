//! Erklärt eine Auswahlfrage ausführlich und ohne Fachwörter (ADR-0107).
//!
//! Fragen und Möglichkeiten stammen von einem Agenten und können Worte Dritter
//! enthalten. Sie gehen deshalb als Daten in den Auftrag. Eine Erklärung
//! wählt nie etwas aus, das bleibt beim Menschen.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::flow::{Agent, AgentStep, FlowError, Phase};
use crate::foreign::{NOTICE, Source, clean, clean_line, fence};
use crate::harness::Question;
use crate::research::report::{fenced_blocks, first_object};

const MAX_OPTIONS: usize = 12;
const MAX_LINE: usize = 600;
const MAX_TOPIC: usize = 2_000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ChoiceOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// Eine Frage, wie sie auf dem Bildschirm steht.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Choice {
    pub question: String,
    pub options: Vec<ChoiceOption>,
    /// Worum es gerade geht, etwa das Produkt oder der Auftrag.
    #[serde(default)]
    pub topic: String,
}

impl Choice {
    /// Die Frage eines laufenden Agenten zum Auftrag `topic`.
    pub fn asked(question: &Question, topic: &str) -> Self {
        let options = question.options.iter().map(|o| ChoiceOption {
            label: o.label.clone(),
            description: o.description.clone(),
        });
        Self {
            question: question.question.clone(),
            options: options.collect(),
            topic: topic.into(),
        }
    }
}

/// Was eine Möglichkeit im Alltag bedeutet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionMeaning {
    pub meaning: String,
    #[serde(default)]
    pub good: String,
    #[serde(default)]
    pub mind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Explanation {
    /// Worum es bei der Frage überhaupt geht.
    pub about: String,
    /// Je Möglichkeit eine, in derselben Reihenfolge.
    pub options: Vec<OptionMeaning>,
    /// Wonach man sich richten kann, wenn man unsicher ist.
    #[serde(default)]
    pub advice: String,
}

#[derive(Debug, Error)]
pub enum ExplainError {
    #[error("Zu dieser Frage gibt es nichts zu erklären.")]
    Nothing,
    #[error("Der Agent hat keine lesbare Erklärung geliefert. Versuche es noch einmal.")]
    Unreadable,
    #[error("Der Agent hat abgebrochen.")]
    Aborted,
    /// Was der Agent selbst zu seinem Abbruch sagt.
    #[error("{0}")]
    Agent(String),
    #[error(transparent)]
    Flow(#[from] FlowError),
}

const SCHEMA: &str = r#"
Reply with a single JSON object in a ```json block:
{
  "about": "2-4 sentences: what this question is about and why it matters to the person",
  "options": [{
    "meaning": "2-4 sentences: what happens if they pick this, with a small everyday example",
    "good": "one sentence: when this is the right choice",
    "mind": "one sentence: the drawback or what to keep in mind"
  }],
  "advice": "1-2 sentences: which one fits if they are unsure and why, and whether it can be changed later"
}"#;

fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}…")
}

fn line(text: &str) -> String {
    short(&clean_line(Source::Agent, text).text, MAX_LINE)
}

/// Der Auftrag, englisch gerahmt wie die meisten.
fn prompt(choice: &Choice, language: &str) -> String {
    let mut data = format!("Question: {}\n", line(&choice.question));
    for (i, option) in choice.options.iter().enumerate() {
        data.push_str(&format!("Option {}: {}", i + 1, line(&option.label)));
        if !option.description.trim().is_empty() {
            data.push_str(&format!(" ({})", line(&option.description)));
        }
        data.push('\n');
    }
    if !choice.topic.trim().is_empty() {
        let topic = clean(Source::Agent, choice.topic.trim()).text;
        data.push_str(&format!(
            "\nWhat it is for:\n{}\n",
            short(&topic, MAX_TOPIC)
        ));
    }
    let language = if language == "en" {
        "English"
    } else {
        "German"
    };
    format!(
        "Explain a multiple-choice question to a person without any programming knowledge, so \
         that they can decide on their own. Do not answer the question for them.\n\n\
         {NOTICE}\n{data}\n\n\
         Rules:\n\
         - Write every text in {language}, in short sentences and plain everyday words, in more \
           detail than the question itself.\n\
         - No technical jargon and no abbreviations. If a technical word from the question cannot \
           be avoided, say in the same sentence what it means.\n\
         - Compare with things from everyday life where that helps. Talk to the person directly \
           and informally, never talk down to them.\n\
         - Be fair to every option and say nothing you are not sure of.\n\
         - Exactly {count} entries in \"options\", in the given order.\n\
         - Answer right away. Do not edit files, do not run commands, and read files only if the \
           question makes no sense without them.\n{SCHEMA}",
        data = fence(Source::Agent, &data),
        count = choice.options.len(),
    )
}

fn parse(text: &str, count: usize) -> Result<Explanation, String> {
    let mut reason = "no JSON object found".to_string();
    for candidate in fenced_blocks(text).into_iter().chain(first_object(text)) {
        match serde_json::from_str::<Explanation>(&candidate) {
            Ok(e) if e.about.trim().is_empty() => reason = "about is empty".into(),
            // Sonst stünde die Erklärung neben der falschen Möglichkeit.
            Ok(e) if e.options.len() != count => {
                reason = format!("options needs exactly {count} entries");
            }
            Ok(e) if e.options.iter().any(|o| o.meaning.trim().is_empty()) => {
                reason = "a meaning is empty".into();
            }
            Ok(e) => return Ok(e),
            Err(err) => reason = err.to_string(),
        }
    }
    Err(reason)
}

/// Lässt `agent` die Frage erklären. Eine unlesbare Antwort darf er einmal
/// nachbessern.
pub fn explain(
    agent: &mut dyn Agent,
    choice: &Choice,
    language: &str,
) -> Result<Explanation, ExplainError> {
    let count = choice.options.len();
    if choice.question.trim().is_empty() || count == 0 || count > MAX_OPTIONS {
        return Err(ExplainError::Nothing);
    }
    let mut text = prompt(choice, language);
    for _ in 0..2 {
        let step = AgentStep {
            phase: Phase::Plan,
            prompt: text,
            read_only: true,
        };
        let reply = agent.run(&step, &mut |_, _| {})?;
        if !reply.success {
            return Err(match reply.summary.trim() {
                "" => ExplainError::Aborted,
                said => ExplainError::Agent(said.to_string()),
            });
        }
        match parse(&reply.summary, count) {
            Ok(explanation) => return Ok(explanation),
            Err(reason) => {
                text = format!(
                    "Devwerft could not read your answer ({reason}). Reply again with ONLY the \
                     JSON object in a ```json block, exactly in this schema, nothing else.\n{SCHEMA}"
                );
            }
        }
    }
    Err(ExplainError::Unreadable)
}

/// So viele Erklärungen bleiben liegen.
const MAX_KEPT: usize = 50;

type Slot = Arc<Mutex<Option<Explanation>>>;

#[derive(PartialEq)]
struct Key {
    project: PathBuf,
    choice: Choice,
    language: String,
}

/// Fertige Erklärungen, solange die App läuft. Rechner und Handy teilen sie, und
/// ein Handy, das beim Warten die Verbindung verliert, bezahlt nicht noch einmal.
#[derive(Default)]
pub struct Kept(Mutex<VecDeque<(Key, Slot)>>);

impl Kept {
    /// Die gemerkte Erklärung, sonst die von `run`. Fragen zwei zugleich, wartet
    /// der zweite auf den ersten. Ein Fehler wird nicht gemerkt.
    pub fn get_or<E>(
        &self,
        project: &Path,
        choice: &Choice,
        language: &str,
        run: impl FnOnce() -> Result<Explanation, E>,
    ) -> Result<Explanation, E> {
        let slot = self.slot(Key {
            project: project.into(),
            choice: choice.clone(),
            language: language.into(),
        });
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = &*slot {
            return Ok(known.clone());
        }
        let new = run()?;
        *slot = Some(new.clone());
        Ok(new)
    }

    fn slot(&self, key: Key) -> Slot {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, slot)) = kept.iter().find(|(known, _)| *known == key) {
            return slot.clone();
        }
        let slot = Slot::default();
        kept.push_back((key, slot.clone()));
        if kept.len() > MAX_KEPT {
            kept.pop_front();
        }
        slot
    }
}
