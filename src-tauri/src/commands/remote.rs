//! Antworten auf Anfragen des Handys (ADR-0078). Ob eine Anfrage erlaubt ist,
//! prüft `devwerft_link` vorher. Hier gilt: Das Handy bekommt nur, was zu einem
//! bekannten Projekt gehört, und nennt dafür nur Kennungen.

use std::path::Path;

use devwerft_core::harness::Autonomy;
use devwerft_core::history::{Excerpt, HistoryStore, SessionRecord, SessionStatus, Window};
use devwerft_core::project::ProjectEntry;
use devwerft_link::{Ask, MAX_LINE};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};

use super::history::{history_dir, project_of, sessions_of};
use super::sessions::{Sessions, follow_from_phone};

/// Platz für die Einträge, der Rest der Nachricht braucht auch welchen.
const MAX_ENTRY_BYTES: usize = MAX_LINE / 4 * 3;
/// So viel zeigt das Handy von einer wartenden Nachricht.
const MAX_WAITING_CHARS: usize = 400;

pub fn answer(app: &AppHandle, ask: Ask) -> Result<Value, String> {
    match ask {
        Ask::History { project } => reply(&history(app, &project)?),
        Ask::Conversation { id, from, before } => {
            let window = match (from, before) {
                (Some(at), _) => Window::From(at),
                (None, Some(at)) => Window::Before(at),
                (None, None) => Window::End,
            };
            reply(&conversation(app, &id, window)?)
        }
        Ask::FollowUp { conversation, text } => {
            writable(app, &conversation)?;
            follow_from_phone(app, &conversation, Some(&text))?;
            Ok(Value::Null)
        }
        Ask::Withdraw {
            conversation,
            message,
        } => {
            writable(app, &conversation)?;
            super::queue::withdraw(app, &app.state::<Sessions>(), &conversation, &message)?;
            Ok(Value::Null)
        }
        Ask::SendWaiting { conversation } => {
            writable(app, &conversation)?;
            follow_from_phone(app, &conversation, None)?;
            Ok(Value::Null)
        }
    }
}

fn reply(what: &impl Serialize) -> Result<Value, String> {
    serde_json::to_value(what).map_err(|e| e.to_string())
}

fn projects(app: &AppHandle) -> Result<Vec<ProjectEntry>, String> {
    let list = super::projects::registry(app)?.load();
    list.map(|l| l.projects).map_err(|e| e.to_string())
}

/// Eine Zeile in der Liste früherer Unterhaltungen.
#[derive(Serialize)]
struct Past {
    id: String,
    title: String,
    agent: &'static str,
    status: SessionStatus,
    updated_at: i64,
    turns: usize,
}

fn history(app: &AppHandle, project: &str) -> Result<Vec<Past>, String> {
    let project = projects(app)?
        .into_iter()
        .find(|p| p.id == project)
        .ok_or("Dieses Projekt ist auf dem Desktop nicht bekannt.")?;
    let live = app.state::<Sessions>().live_ids();
    let list = sessions_of(app, &project.path, &live)?;
    let list = list.into_iter().map(|s| Past {
        id: s.id,
        title: s.title,
        agent: s.harness.label(),
        status: s.status,
        updated_at: s.updated_at,
        turns: s.turns,
    });
    Ok(list.collect())
}

/// Eine Unterhaltung, wie das Handy sie zeigt.
#[derive(Serialize)]
struct Conversation {
    id: String,
    title: String,
    project: String,
    agent: &'static str,
    status: SessionStatus,
    /// Nummer des laufenden Auftrags, zum Antworten und Anhalten.
    session: Option<u64>,
    /// Ob eine Nachricht hier noch etwas bewirken kann.
    can_follow: bool,
    waiting: Vec<Waiting>,
    #[serde(flatten)]
    excerpt: Excerpt,
}

#[derive(Serialize)]
struct Waiting {
    id: String,
    text: String,
}

fn conversation(app: &AppHandle, id: &str, window: Window) -> Result<Conversation, String> {
    let live = app.state::<Sessions>().live(id);
    if let Some(live) = live {
        let live = live.lock().map_err(|e| e.to_string())?;
        // Zwischen zwei Aufträgen ist die Sitzung nicht zu Ende.
        let session = (!live.over).then_some(live.process);
        return show(app, &live.record, session, window);
    }
    let record = HistoryStore::new(&history_dir(app)?).load(id);
    show(app, &record.map_err(|e| e.to_string())?, None, window)
}

fn show(
    app: &AppHandle,
    record: &SessionRecord,
    session: Option<u64>,
    window: Window,
) -> Result<Conversation, String> {
    let project = project_with(app, record)?;
    let status = match (session, record.status) {
        (Some(_), _) => SessionStatus::Running,
        (None, SessionStatus::Running) => SessionStatus::Interrupted,
        (None, status) => status,
    };
    let waiting = record.queue.iter().map(|q| Waiting {
        id: q.id.clone(),
        text: q.text.chars().take(MAX_WAITING_CHARS).collect(),
    });
    Ok(Conversation {
        id: record.id.clone(),
        title: record.title.clone(),
        agent: record.harness.label(),
        status,
        session,
        can_follow: project.path == record.project
            && record.harness.supports(Autonomy::Careful)
            && (session.is_some() || record.resume_id.is_some() || !record.queue.is_empty()),
        project: project.name,
        waiting: waiting.collect(),
        excerpt: record.excerpt(window, MAX_ENTRY_BYTES),
    })
}

/// Das bekannte Projekt, zu dem die Unterhaltung gehört.
fn project_with(app: &AppHandle, record: &SessionRecord) -> Result<ProjectEntry, String> {
    let known = projects(app)?;
    let at = |path: &Path| known.iter().find(|p| p.path == path).cloned();
    at(&record.project)
        .or_else(|| at(&project_of(&record.project)))
        .ok_or_else(|| "Diese Unterhaltung gehört zu keinem bekannten Projekt.".into())
}

/// Arbeitskopien (ADR-0019) führt „Parallel“ selbst zusammen. Dort schreibt das
/// Handy nicht dazwischen.
fn writable(app: &AppHandle, id: &str) -> Result<(), String> {
    let live = app.state::<Sessions>().live(id);
    let record = match live {
        Some(live) => live.lock().map_err(|e| e.to_string())?.record.clone(),
        None => HistoryStore::new(&history_dir(app)?)
            .load(id)
            .map_err(|e| e.to_string())?,
    };
    if project_with(app, &record)?.path == record.project {
        Ok(())
    } else {
        Err("In „Parallel“ schreibst du nur am Rechner.".into())
    }
}
