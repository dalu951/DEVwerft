//! Hilfe für einen Schritt, der hakt (ADR-0112): die Ursache suchen, ihn in
//! Teile zerlegen und Vorschläge für den Menschen finden. Der Agent liest dabei
//! nur, geändert wird höchstens der Plan.

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::model::{Journey, TaskRef};
use super::picture::language_name;
use super::struggle::Way;
use super::trouble::Trouble;
use super::workshop::{Workshop, commit_all, failed, git};
use crate::care::DirRunner;
use crate::foreign::{NOTICE, Source, clean_diff, fence};
use crate::research::report::{fenced_blocks, first_object};
use crate::research::{Subtask, parse_report};
use crate::roadmap::{
    Change, NextTask, Origin, Roadmap, Task, TaskStatus, apply_changes, find_task, next_task_id,
    store,
};

/// So viel vom verworfenen Versuch sieht der Agent. Unter Windows darf ein
/// ganzer Auftrag nur rund 30.000 Zeichen haben.
const MAX_DIFF: usize = 12_000;
const MIN_PARTS: usize = 2;
const MAX_PARTS: usize = 4;
/// So viele Vorschläge bekommt der Mensch.
const WAYS: usize = 2;
const MAX_TITLE: usize = 160;
// Beides liest nur der Agent, der noch einmal antworten soll.
const NO_FINDING: &str = "cause or approach is empty";
const NO_WAYS: &str = "ways needs two different entries";

/// Liest das erste passende JSON-Objekt aus einer Antwort.
fn read_json<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    let mut reason = "no JSON object found".to_string();
    for candidate in fenced_blocks(text).into_iter().chain(first_object(text)) {
        match serde_json::from_str(&candidate) {
            Ok(value) => return Ok(value),
            Err(err) => reason = err.to_string(),
        }
    }
    Err(reason)
}

fn once_more(reason: &str) -> String {
    format!(
        "DEVwerft could not read your answer ({reason}). Reply again with ONLY the JSON object \
         in a ```json block, exactly in the requested form."
    )
}

fn parse_finding(text: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Finding {
        cause: String,
        approach: String,
    }
    let found: Finding = read_json(text)?;
    let (cause, approach) = (found.cause.trim(), found.approach.trim());
    if cause.is_empty() || approach.is_empty() {
        return Err(NO_FINDING.into());
    }
    Ok(format!("Cause: {cause}\nApproach: {approach}"))
}

fn parse_ways(text: &str) -> Result<Vec<Way>, String> {
    #[derive(Deserialize)]
    struct Ways {
        ways: Vec<Way>,
    }
    let found: Ways = read_json(text)?;
    let ways: Vec<Way> = found
        .ways
        .into_iter()
        .map(|way| Way {
            title: way.title.trim().chars().take(MAX_TITLE).collect(),
            order: way.order.trim().into(),
        })
        .filter(|way| !way.title.is_empty() && !way.order.is_empty())
        .take(WAYS)
        .collect();
    if ways.len() < WAYS || ways[0].title == ways[1].title {
        return Err(NO_WAYS.into());
    }
    Ok(ways)
}

/// Ersetzt eine Aufgabe durch ihre Teile. Sie bleibt als Sammelpunkt stehen,
/// was von ihr abhängt, wartet auf alle Teile. Jeder Teil baut auf dem vorigen
/// auf, damit nach dem ersten Fehlschlag nicht auch die übrigen Geld kosten.
fn part_changes(plan: &Roadmap, whole: &Task, parts: &[Subtask]) -> (Vec<Change>, Vec<String>) {
    let mut work = plan.clone();
    let mut ids: Vec<String> = Vec::new();
    let mut changes = Vec::new();
    for (nr, part) in (1..).zip(parts) {
        let id = next_task_id(&work);
        let hours = part.estimate_hours.clamp(0.5, 8.0);
        let mut task = Task::new(&id, &whole.phase, part.title.trim(), hours);
        task.parent = Some(whole.id.clone());
        task.priority = whole.priority;
        task.description = format!(
            "{}\n\nTeil {nr} von {} der Aufgabe „{}“. Baue nur diesen Teil.",
            part.description.trim(),
            parts.len(),
            whole.title
        )
        .trim()
        .into();
        task.acceptance.clone_from(&part.acceptance);
        if nr == parts.len() {
            // Nichts vom Ganzen geht beim Zerlegen verloren.
            for goal in &whole.acceptance {
                if !task.acceptance.contains(goal) {
                    task.acceptance.push(goal.clone());
                }
            }
        }
        task.depends_on = ids.last().cloned().into_iter().collect();
        work.tasks.push(task.clone());
        changes.push(Change::AddTask { task });
        ids.push(id);
    }
    (changes, ids)
}

impl<R: DirRunner + Clone> Workshop<'_, R> {
    fn planned(&self, task: &TaskRef) -> Result<(Roadmap, NextTask), Trouble> {
        let plan = store::load(&self.root)
            .map_err(failed)?
            .ok_or_else(|| failed(crate::roadmap::RoadmapError::Missing))?;
        let found = find_task(&plan, &task.id)
            .ok_or_else(|| failed(crate::roadmap::RoadmapError::UnknownTask(task.id.clone())))?;
        Ok((plan, found))
    }

    /// Was der letzte Versuch geändert hatte. Sein Branch bleibt bis zum Erfolg
    /// liegen, auch wenn das Projekt längst wieder auf dem Hauptstand steht.
    fn discarded(&self, base: &str, wanted: &str) -> Option<String> {
        let numbered = format!("{wanted}-");
        let number = |name: &str| match name.strip_prefix(&numbered) {
            Some(rest) => rest.parse::<u32>().ok(),
            None => (name == wanted).then_some(1),
        };
        let branches = self.repo().ok()?.branches().ok()?;
        let (_, last) = branches
            .into_iter()
            .filter_map(|b| Some((number(&b.name)?, b.name)))
            .max()?;
        let range = format!("{base}...{last}");
        let args = [
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            &range,
            "--",
            ".",
            ":(exclude).devwerft",
            ":(exclude,glob)**/*lock*",
        ];
        let diff = clean_diff(&git(&self.root, &args).ok()?).text;
        if diff.trim().is_empty() {
            return None;
        }
        let mut short: String = diff.chars().take(MAX_DIFF).collect();
        if short.len() < diff.len() {
            short.push_str("\n[shortened]");
        }
        Some(short)
    }

    /// Worum es ging und was bisher schiefging, für alle drei Aufträge gleich.
    fn case(
        &self,
        journey: &Journey,
        found: &NextTask,
        tried: &[String],
        with_diff: bool,
    ) -> String {
        let reasons: String = (1..)
            .zip(tried)
            .map(|(nr, reason)| format!("Attempt {nr}:\n{}\n", fence(Source::Agent, reason)))
            .collect();
        let diff = with_diff
            .then(|| self.discarded(&journey.base, &found.branch))
            .flatten()
            .map_or_else(String::new, |diff| {
                format!(
                    "\nThe last attempt changed this:\n{}\n",
                    fence(Source::Agent, &diff)
                )
            });
        format!(
            "The step:\n<step>\n{}\n</step>\nIt belongs to this product:\n<product>\n{}\n\
             </product>\n\n{NOTICE}\nWhy the attempts failed:\n{reasons}{diff}",
            found.brief,
            journey.goal()
        )
    }

    pub(super) fn find_cause(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<String, Trouble> {
        let (_, found) = self.planned(task)?;
        let prompt = format!(
            "You are the INVESTIGATOR of a failed step. Another agent tried to build it, DEVwerft \
             discarded the result, and the repository is back at the last working state. Before \
             anyone tries again, find out why it failed. Do not edit files.\n\n{}\n\
             Read the code this step touches and look for the root cause, not the symptom: wrong \
             assumption about existing code, a tool that is missing here, a test that cannot pass \
             the way it is written, a step that is too large. Then describe a different approach \
             that avoids it, concrete enough to follow: which files, which technique, what to \
             leave alone. Never suggest to skip, weaken or delete tests.\n\
             Reply with a single JSON object in a ```json block:\n\
             {{\"cause\": \"the root cause\", \"approach\": \"what to do instead\"}}",
            self.case(journey, &found, tried, true)
        );
        self.ask(journey, prompt, parse_finding, once_more)
    }

    pub(super) fn take_apart(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<Vec<String>, Trouble> {
        let (plan, found) = self.planned(task)?;
        // Ein Teil wird nicht noch einmal zerlegt, sonst nähme es kein Ende.
        let whole = match plan.task(&task.id) {
            Some(whole) if whole.parent.is_none() => whole.clone(),
            _ => return Ok(Vec::new()),
        };
        let prompt = format!(
            "You SPLIT a step that is too hard. Several attempts to build it in one go failed. \
             Divide it into smaller parts that are built one after the other. Do not edit \
             files.\n\n{}\n\
             Rules:\n\
             - {MIN_PARTS} to {MAX_PARTS} parts, in building order, each clearly easier than the \
             whole. Together they are exactly this step, nothing more.\n\
             - After every part the product runs and all tests pass. Every part contains behaviour \
             that automated tests can prove.\n\
             - Isolate whatever made the attempts fail in a part of its own, with the plainest \
             technique.\n\
             - Write titles as short results the user understands, in {}, without jargon.\n\
             - If it cannot be divided sensibly, return an empty list.\n\
             Reply with a single JSON object in a ```json block:\n\
             {{\"title\": \"short title\", \"summary\": \"one sentence\", \"subtasks\": [{{\
             \"title\": \"...\", \"description\": \"what to build and how\", \"acceptance\": \
             [\"provable by an automated test\"], \"estimate_hours\": 1}}]}}",
            self.case(journey, &found, tried, false),
            language_name(&journey.language)
        );
        let mut parts = self.ask(journey, prompt, parse_report, once_more)?.subtasks;
        parts.retain(|part| !part.title.trim().is_empty());
        if !(MIN_PARTS..=MAX_PARTS).contains(&parts.len()) {
            return Ok(Vec::new());
        }
        let (changes, ids) = part_changes(&plan, &whole, &parts);
        let today = (self.supplies.today)();
        store::update(&self.root, |plan| {
            apply_changes(plan, &changes, Origin::Agent, today).map(drop)
        })
        .map_err(failed)?;
        commit_all(
            &self.repo()?,
            &format!("chore: Aufgabe {} in {} Teile zerlegt", task.id, ids.len()),
        )?;
        Ok(ids)
    }

    pub(super) fn find_ways(
        &mut self,
        journey: &Journey,
        task: &TaskRef,
        tried: &[String],
    ) -> Result<Vec<Way>, Trouble> {
        let (_, found) = self.planned(task)?;
        let prompt = format!(
            "You ADVISE a user who cannot program. A step of their product failed several times \
             and will be set aside until they decide. Do not edit files.\n\n{}\n\
             Suggest exactly {WAYS} different ways to go on that are likely to work, for example a \
             simpler version, another behaviour for the user, or doing without one detail. Each \
             must still be useful. Leaving the step out completely is offered separately. Never \
             suggest accounts, keys or purchases.\n\
             \"title\" is what the user reads: one short sentence in {} that says what they get \
             and what they give up, no jargon. \"order\" is the instruction for the agent that \
             builds it: concrete, in English.\n\
             Reply with a single JSON object in a ```json block:\n\
             {{\"ways\": [{{\"title\": \"...\", \"order\": \"...\"}}, {{\"title\": \"...\", \
             \"order\": \"...\"}}]}}",
            self.case(journey, &found, tried, false),
            language_name(&journey.language)
        );
        self.ask(journey, prompt, parse_ways, once_more)
    }
}

/// Alles, was mit einer zurückgestellten Aufgabe wegfällt: bei einem Teil auch
/// die späteren, die auf ihm aufbauen, und der Sammelpunkt, wenn von ihm nichts
/// fertig wurde. Sonst stünde er danach wieder als ganze Aufgabe da.
pub(super) fn dropped_with(plan: &Roadmap, id: &str) -> Vec<String> {
    let parent = plan.task(id).and_then(|t| t.parent.clone());
    let Some(parent) = parent else {
        return vec![id.into()];
    };
    let done = |t: &&Task| t.status == TaskStatus::Done;
    let mut gone: Vec<String> = plan
        .children(&parent)
        .filter(|t| !done(t))
        .map(|t| t.id.clone())
        .collect();
    if !plan.children(&parent).any(|t| done(&t)) {
        gone.push(parent);
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    use crate::roadmap::{Phase, next_tasks};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()
    }

    fn plan() -> Roadmap {
        let mut plan = Roadmap::new("Plan", day());
        plan.phases = vec![Phase::new("p", "P", "läuft")];
        let mut whole = Task::new("T-001", "p", "Suche", 4.0);
        whole.acceptance = vec!["findet alles".into()];
        let mut after = Task::new("T-002", "p", "Export", 1.0);
        after.depends_on = vec!["T-001".into()];
        plan.tasks = vec![whole, after];
        plan
    }

    fn split(plan: &mut Roadmap) -> Vec<String> {
        let part = |title: &str| Subtask {
            title: title.into(),
            ..Subtask::default()
        };
        let whole = plan.task("T-001").unwrap().clone();
        let (changes, ids) = part_changes(plan, &whole, &[part("Index"), part("Feld")]);
        apply_changes(plan, &changes, Origin::Agent, day()).unwrap();
        ids
    }

    fn ready(plan: &Roadmap) -> Vec<String> {
        next_tasks(plan, 9).into_iter().map(|t| t.id).collect()
    }

    #[test]
    fn teile_kommen_nacheinander_und_vor_allem_was_auf_das_ganze_wartet() {
        let mut plan = plan();
        let ids = split(&mut plan);
        assert_eq!(ids, ["T-003", "T-004"]);
        for id in ["T-003", "T-004", "T-002"] {
            assert_eq!(ready(&plan), [id]);
            plan.task_mut(id).unwrap().status = TaskStatus::Done;
        }
        assert_eq!(plan.rolled_status("T-001"), TaskStatus::Done);
        // Die Abnahme des Ganzen gilt am Ende weiter.
        assert_eq!(plan.task("T-004").unwrap().acceptance, ["findet alles"]);
        assert!(plan.task("T-003").unwrap().acceptance.is_empty());
    }

    #[test]
    fn weglassen_nimmt_die_uebrigen_teile_mit() {
        let mut plan = plan();
        assert_eq!(dropped_with(&plan, "T-001"), ["T-001"]);
        split(&mut plan);
        assert_eq!(
            dropped_with(&plan, "T-003"),
            ["T-003", "T-004", "T-001"],
            "nichts fertig, das Ganze entfällt"
        );
        plan.task_mut("T-003").unwrap().status = TaskStatus::Done;
        assert_eq!(dropped_with(&plan, "T-004"), ["T-004"]);
    }

    #[test]
    fn liest_ursache_und_vorschlaege() {
        let found = parse_finding("Also:\n```json\n{\"cause\":\"a\",\"approach\":\"b\"}\n```");
        assert_eq!(found.unwrap(), "Cause: a\nApproach: b");
        assert!(parse_finding("{\"cause\":\"a\",\"approach\":\" \"}").is_err());
        assert!(parse_finding("keine Ahnung").is_err());

        let way = |title: &str| format!("{{\"title\":\"{title}\",\"order\":\"do\"}}");
        let ways = |list: &[String]| parse_ways(&format!("{{\"ways\":[{}]}}", list.join(",")));
        let read = ways(&[way("eins"), way("zwei"), way("drei")]).unwrap();
        assert_eq!(read.len(), WAYS);
        assert!(ways(&[way("eins"), way("eins")]).is_err());
        assert!(ways(&[way("eins"), way("")]).is_err());
    }
}
