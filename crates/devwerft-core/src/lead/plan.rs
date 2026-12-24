//! Ein Zug der Leitung: der Auftrag an den Agenten und was aus seiner Antwort
//! wird. Der Auftrag enthält alles Nötige, eine fortgesetzte Unterhaltung
//! braucht es nicht.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use super::area::Area;
use super::board::{AT_ONCE, Board, Call, Message, Sort, Speaker, State, Thread};
use crate::flow::{Agent, AgentStep, FlowError, Phase};
use crate::harness::{Autonomy, shorten};
use crate::review::extract_json;

/// So viel vom Gespräch und von den Berichten steht im Auftrag.
const TALK: usize = 16;
const TEXT: usize = 3000;
const REPORT: usize = 1500;
/// Mehr Threads plant ein Zug nicht. Was nicht auf einmal läuft, wartet.
const THREADS: usize = 30;
const TITLE: usize = 72;

/// Ein geplanter Thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    pub task: String,
    pub sort: Sort,
    pub area: Area,
    /// Stellen in [`Plan::threads`], auf die er wartet.
    pub after: Vec<usize>,
    /// Threads, die es schon gibt.
    pub after_known: Vec<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub reply: String,
    pub threads: Vec<Draft>,
    pub notes: Vec<(u64, String)>,
    pub stop: Vec<u64>,
}

fn state_text(state: State) -> &'static str {
    match state {
        State::Waiting => "waiting",
        State::Running => "running",
        State::Ready => "checked, waits for the user to take it over",
        State::Stuck => "stuck",
        State::Paused => "paused",
        State::Done => "done, its work is on the project's branch",
        State::Dropped => "dropped by the user, its work is gone",
    }
}

fn area_text(area: &Area) -> String {
    if area.whole() {
        "the whole project".into()
    } else {
        area.paths().join(", ")
    }
}

fn describe(thread: &Thread, fresh: bool) -> String {
    let mut text = format!(
        "#{} \"{}\" [{}], owns: {}\n",
        thread.id,
        thread.title,
        state_text(thread.state),
        area_text(&thread.area)
    );
    if let Some(reason) = &thread.reason {
        text.push_str(&format!("  reason: {}\n", shorten(reason, REPORT)));
    }
    if fresh {
        let files = thread.files.join(", ");
        if !files.is_empty() {
            text.push_str(&format!("  changed: {}\n", shorten(&files, REPORT)));
        }
        let failed: Vec<&str> = thread
            .checks
            .iter()
            .filter(|c| c.outcome != crate::flow::CheckOutcome::Passed)
            .map(|c| c.name.as_str())
            .collect();
        if !failed.is_empty() {
            text.push_str(&format!("  checks not green: {}\n", failed.join(", ")));
        }
        text.push_str(&format!("  report: {}\n", shorten(&thread.report, REPORT)));
    }
    text
}

fn line(message: &Message) -> String {
    let who = match message.from {
        Speaker::User => "User",
        Speaker::Lead => "You",
        Speaker::App => "DEVwerft",
    };
    format!("{who}: {}\n", shorten(&message.text, TEXT))
}

const SHAPE: &str = r#"Reply with ONLY one JSON object, no other text, in this shape:
{"reply": "what you tell the user, in their language",
 "threads": [{"id": "a", "title": "short title in the user's language, at most 60 characters",
   "task": "the complete order for this thread", "kind": "feat" | "fix" | "docs" | "refactor" | "test" | "chore",
   "files": ["src/search", "docs/search.md"], "after": []}],
 "notes": [{"thread": 3, "text": "message for a thread that already exists"}],
 "stop": []}
All lists may be empty. If the user only asks something, just answer in "reply"."#;

/// Der Auftrag für einen Zug.
pub fn brief(board: &Board, call: Call) -> String {
    let mut text = String::from(
        "You lead this software project (PROJECT LEAD step). You talk with the user and give all \
         work to threads. A thread is an agent of its own that works in a separate copy of the \
         project, writes tests, gets checked by DEVwerft, fixes what fails and is then merged \
         into the project's branch. You only read. Never change files yourself.\n\n\
         How to split work:\n\
         - Look at the project first, so that you know which files each part concerns.\n",
    );
    text.push_str(&format!(
        "- Up to {} threads work at the same time. Split so that as many as sensible can, but do \
         not invent work and do not cut one small change into pieces.\n",
        board.settings.at_once.clamp(1, AT_ONCE)
    ));
    text.push_str(
        "- Every thread owns the files and folders in \"files\": existing ones and those it will \
         create, relative to the project folder, tests included. No file may belong to two \
         threads. DEVwerft enforces this: threads whose files overlap run one after the other, \
         and work on files of another thread is never merged.\n\
         - Files that several parts need, such as manifests, lockfiles, indexes, routes, \
         translations or a changelog, belong to exactly one thread. Give them to one that runs \
         first (shared groundwork) or last (wiring everything together) and connect the others \
         with \"after\".\n\
         - \"after\" lists ids from this reply or numbers of existing threads such as \"#3\" whose \
         result a thread needs. It then starts from a state that contains their work. Without a \
         real need leave it empty.\n\
         - A thread knows nothing but its own order. Write down the goal, relevant places in the \
         code, agreed names and interfaces, and how to tell that it is done.\n\
         - An empty \"files\" list means the whole project: that thread runs alone.\n",
    );
    text.push_str(match board.settings.autonomy {
        Autonomy::Autonomous => "- Threads may run commands in their copy.\n",
        _ => {
            "- Threads may change files but not run commands. DEVwerft runs the project's checks \
             for them.\n"
        }
    });
    if !board.settings.merge {
        text.push_str(
            "- The user takes finished work over by hand. A thread behind an \"after\" waits for \
             that.\n",
        );
    }
    text.push_str(
        "Use \"notes\" to give a waiting, running, stuck or checked thread more information; a stuck \
         one then tries again in the same copy. Use \"stop\" only if the user asks for it.\n",
    );
    if !board.threads.is_empty() {
        text.push_str("\n<threads>\n");
        for thread in &board.threads {
            text.push_str(&describe(thread, board.fresh.contains(&thread.id)));
        }
        text.push_str("</threads>\n");
    }
    text.push_str("\n<conversation>\n");
    let skip = board.talk.len().saturating_sub(TALK);
    for message in &board.talk[skip..] {
        text.push_str(&line(message));
    }
    text.push_str("</conversation>\n\n");
    text.push_str(match call {
        Call::User => "Answer the user's last message.\n\n",
        Call::Results => {
            "Nobody wrote to you: threads have ended and none can go on by itself. Read their \
             reports. Tell the user briefly what is finished and what is not. Start further \
             threads or send notes only if something the user asked for is still missing or \
             broken. If everything is done, say so and start nothing.\n\n"
        }
    });
    text.push_str(SHAPE);
    text
}

fn words(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_string()
}

/// Listen dürfen auch ein einzelner Wert sein.
fn items(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(list) => list.iter().collect(),
        Value::Null => Vec::new(),
        single => vec![single],
    }
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let text = value.as_str()?.trim();
        text.trim_start_matches('#').parse().ok()
    })
}

fn key(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.trim().to_string()).filter(|t| !t.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

/// Liest eine Antwort. Der zweite Wert nennt, was die Leitung besser machen
/// soll (englisch, für den Agenten). Brauchbar ist der Plan trotzdem.
pub fn read(text: &str, board: &Board) -> Option<(Plan, Vec<String>)> {
    let json = extract_json(text, &["reply", "threads"])?;
    let mut problems = Vec::new();
    let mut plan = Plan {
        reply: words(&json["reply"]),
        ..Plan::default()
    };
    let raw: Vec<&Value> = items(&json["threads"])
        .into_iter()
        .filter(|t| !words(&t["task"]).is_empty() || !words(&t["title"]).is_empty())
        .collect();
    if raw.len() > THREADS {
        problems.push(format!(
            "At most {THREADS} threads per reply. Plan the rest later."
        ));
    }
    let raw = &raw[..raw.len().min(THREADS)];
    let ids: HashMap<String, usize> = raw
        .iter()
        .enumerate()
        .filter_map(|(at, t)| Some((key(&t["id"])?, at)))
        .collect();
    for (at, item) in raw.iter().enumerate() {
        let task = words(&item["task"]);
        let title = words(&item["title"]);
        let title = title.lines().next().filter(|t| !t.is_empty());
        let title = title.or(task.lines().next()).unwrap_or_default();
        let title = shorten(title, TITLE);
        let files: Vec<&str> = items(&item["files"])
            .into_iter()
            .filter_map(Value::as_str)
            .collect();
        let (area, wrong) = Area::read(&files);
        if !wrong.is_empty() {
            problems.push(format!(
                "Thread \"{title}\": these are no paths inside the project: {}",
                wrong.join(", ")
            ));
        }
        let (mut after, mut after_known) = (Vec::new(), Vec::new());
        for wanted in items(&item["after"]) {
            let new = key(wanted).and_then(|k| ids.get(&k).copied());
            let known = number(wanted).filter(|id| board.thread(*id).is_some());
            match (new, known) {
                (Some(new), _) if new != at => after.push(new),
                (_, Some(id)) => after_known.push(id),
                _ => problems.push(format!("Thread \"{title}\": unknown \"after\": {wanted}")),
            }
        }
        plan.threads.push(Draft {
            task: if task.is_empty() { title.clone() } else { task },
            title,
            sort: serde_json::from_value(item["kind"].clone()).unwrap_or_default(),
            area,
            after,
            after_known,
        });
    }
    break_circles(&mut plan.threads, &mut problems);
    for (a, first) in plan.threads.iter().enumerate() {
        for (b, second) in plan.threads.iter().enumerate().skip(a + 1) {
            if first.area.overlaps(&second.area)
                && !leads_to(&plan.threads, a, b)
                && !leads_to(&plan.threads, b, a)
            {
                problems.push(format!(
                    "\"{}\" ({}) and \"{}\" ({}) own the same files. Split them differently, or \
                     let one wait for the other with \"after\".",
                    first.title,
                    area_text(&first.area),
                    second.title,
                    area_text(&second.area)
                ));
            }
        }
    }
    for note in items(&json["notes"]) {
        let text = words(&note["text"]);
        match number(&note["thread"]).and_then(|id| board.thread(id)) {
            Some(thread) if !thread.over() && !text.is_empty() => {
                plan.notes.push((thread.id, text))
            }
            Some(thread) if thread.over() => problems.push(format!(
                "Thread #{} is over and reads no notes. Start a new thread instead.",
                thread.id
            )),
            _ => problems.push(format!("Unusable note: {note}")),
        }
    }
    plan.stop = items(&json["stop"])
        .into_iter()
        .filter_map(number)
        .collect();
    if plan.reply.is_empty() {
        problems.push("\"reply\" is missing. Tell the user what you do.".into());
    }
    Some((plan, problems))
}

/// Wartet `from` über beliebig viele Stationen auf `to`?
fn leads_to(threads: &[Draft], from: usize, to: usize) -> bool {
    let mut seen = vec![false; threads.len()];
    let mut open = vec![from];
    while let Some(at) = open.pop() {
        if at == to {
            return true;
        }
        if !std::mem::replace(&mut seen[at], true) {
            open.extend(&threads[at].after);
        }
    }
    false
}

/// Nimmt Abhängigkeiten heraus, mit denen Threads ewig aufeinander warteten.
fn break_circles(threads: &mut [Draft], problems: &mut Vec<String>) {
    for at in 0..threads.len() {
        for next in std::mem::take(&mut threads[at].after) {
            if leads_to(threads, next, at) {
                problems.push(format!(
                    "\"{}\" and \"{}\" wait for each other.",
                    threads[at].title, threads[next].title
                ));
            } else {
                threads[at].after.push(next);
            }
        }
    }
}

fn ask(
    agent: &mut dyn Agent,
    prompt: String,
    cancel: &AtomicBool,
    activity: &mut dyn FnMut(&str, &str),
) -> Result<String, FlowError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(FlowError::Cancelled);
    }
    let step = AgentStep {
        phase: Phase::Plan,
        prompt,
        read_only: true,
    };
    let reply = agent.run(&step, activity)?;
    if reply.success {
        Ok(reply.summary)
    } else if reply.summary.trim().is_empty() {
        Err(FlowError::Agent("Der Agent hat abgebrochen.".into()))
    } else {
        Err(FlowError::Agent(reply.summary))
    }
}

/// Ein Zug der Leitung. Ist etwas am Plan auszusetzen, bekommt sie ihn genau
/// einmal zurück.
pub fn think(
    agent: &mut dyn Agent,
    board: &Board,
    call: Call,
    cancel: &AtomicBool,
    activity: &mut dyn FnMut(&str, &str),
) -> Result<Plan, FlowError> {
    let order = brief(board, call);
    let first = ask(agent, order.clone(), cancel, activity)?;
    let read_first = read(&first, board);
    let problems = match &read_first {
        Some((plan, problems)) if problems.is_empty() => return Ok(plan.clone()),
        Some((_, problems)) => problems.clone(),
        None => vec!["Your reply was not the JSON object described above.".into()],
    };
    // Nicht jeder Agent erinnert sich an den ersten Auftrag.
    let again = format!(
        "{order}\n\nYou already answered this:\n<answer>\n{}\n</answer>\nDEVwerft cannot use it \
         as it is:\n- {}\nCorrect this and send the complete JSON object again.",
        shorten(&first, 4 * TEXT),
        problems.join("\n- ")
    );
    let second = match ask(agent, again, cancel, activity) {
        Ok(text) => read(&text, board),
        Err(FlowError::Cancelled) => return Err(FlowError::Cancelled),
        // Der erste Plan ist brauchbar, nur nicht ideal.
        Err(err) if read_first.is_none() => return Err(err),
        Err(_) => None,
    };
    match second.or(read_first) {
        Some((mut plan, _)) => {
            if plan.reply.is_empty() {
                plan.reply = "Die Threads sind geplant.".into();
            }
            Ok(plan)
        }
        // Eine Antwort in Worten ist besser als keine.
        None if !first.trim().is_empty() => Ok(Plan {
            reply: first.trim().to_string(),
            ..Plan::default()
        }),
        None => Err(FlowError::Agent(
            "Die Antwort des Agenten war nicht lesbar.".into(),
        )),
    }
}
