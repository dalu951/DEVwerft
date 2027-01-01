//! Wenn DEVwerft einen Satz nicht versteht, darf auf Klick ein Agent helfen. Er setzt nie eine
//! Uhrzeit fest, sondern schlägt höchstens eine vor.

use std::sync::atomic::AtomicBool;

use serde_json::Value;

use super::super::work::ask;
use super::super::{CiResult, ProductChange};
use super::{Answers, Clock, Kind, WordsError};
use crate::flow::Agent;
use crate::review::extract_json;

const RULES: &str = r#"Only find out when it should run. Do not do the job, and do not read or change any files.

Reply with a single JSON object in a ```json block:
{
  "kind": "schedule" | "monthly" | "issue" | "comment" | "ci" | "merged" | "release" | "product" | "care" | "after" | "unknown",
  "days": [0],
  "month_day": 1,
  "times": ["08:00"],
  "ci": "red" | "green" | "any" | null,
  "product": "down" | "up" | "any" | null,
  "task": "the job without the part that says when, in the user's own words and language"
}

- "schedule" runs on weekdays at one time of day. "days" are the weekdays, 0 is Monday and 6 is Sunday.
- "monthly" runs once a month. "month_day" is the day from 1 to 31, and 31 means the last day of the month.
- "issue" waits for a new issue, "comment" for a new comment, "ci" for a finished CI run with that result.
- "merged" waits for a merged pull request, "release" for a new version of the project, "product" for the published website going down or coming back up, "care" for the end of DEVwerft's repository check, "after" for another automation to finish.
- "times" are up to three suggestions in 24-hour format. The user picks one. Leave it empty if nothing hints at a time of day.
- Use "unknown" if the text does not say when, or if it asks for something else, such as every two weeks or another event. Never guess."#;

/// Fragt den Agenten, wann der Auftrag laufen soll. Einmal darf er nachbessern.
pub fn ask_agent(
    agent: &mut dyn Agent,
    sentence: &str,
    cancel: &AtomicBool,
) -> Result<Answers, WordsError> {
    let prompt = format!(
        "The user of DEVwerft wrote down a job that should run by itself, and DEVwerft could not \
         tell when.\n\n<sentence>\n{}\n</sentence>\n\n{RULES}",
        sentence.trim()
    );
    let reply = ask(agent, prompt.clone(), true, cancel)?;
    let value = match extract_json(&reply, &["kind"]) {
        Some(value) => value,
        None => {
            let again =
                format!("{prompt}\n\nYour last reply had no JSON object. Reply with it now.");
            let reply = ask(agent, again, true, cancel)?;
            extract_json(&reply, &["kind"]).ok_or(WordsError::NotFound)?
        }
    };
    parse(&value).ok_or(WordsError::NotFound)
}

fn parse(value: &Value) -> Option<Answers> {
    let kind: Kind = serde_json::from_value(value["kind"].clone()).ok()?;
    let items = |name: &str| value[name].as_array().cloned().unwrap_or_default();
    let mut days: Vec<u8> = items("days")
        .iter()
        .filter_map(Value::as_u64)
        .filter_map(|day| u8::try_from(day).ok().filter(|day| *day < 7))
        .collect();
    days.sort_unstable();
    days.dedup();
    let likely: Vec<Clock> = items("times")
        .iter()
        .filter_map(|time| Clock::parse(time.as_str()?))
        .take(3)
        .collect();
    let ci: Option<CiResult> = serde_json::from_value(value["ci"].clone()).ok();
    let product: Option<ProductChange> = serde_json::from_value(value["product"].clone()).ok();
    let month_day = value["month_day"]
        .as_u64()
        .and_then(|day| u8::try_from(day).ok())
        .filter(|day| kind == Kind::Monthly && (1..=31).contains(day));
    let days = (kind == Kind::Schedule && !days.is_empty()).then_some(days);
    // Ohne einen Hinweis auf Tage oder Uhrzeit hat er auch nichts verstanden.
    if kind == Kind::Schedule && days.is_none() && likely.is_empty() {
        return None;
    }
    let task = value["task"].as_str().unwrap_or_default().trim();
    Some(Answers {
        kind: Some(kind),
        days,
        ci,
        month_day,
        product,
        likely,
        task: (!task.is_empty()).then(|| task.to_string()),
        ..Answers::default()
    })
}
