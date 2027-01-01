//! Antworten auf Anfragen des Handys (ADR-0078). Ob eine Anfrage erlaubt ist,
//! prüft `devwerft_link` vorher. Hier gilt: Das Handy bekommt nur, was zu einem
//! bekannten Projekt gehört, und nennt dafür nur Kennungen.

use std::path::Path;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use devwerft_core::care::mask_secrets;
use devwerft_core::forge::{CiState, CiStatus};
use devwerft_core::git::Repo;
use devwerft_core::harness::Autonomy;
use devwerft_core::history::{Excerpt, HistoryStore, SessionRecord, SessionStatus, Window, Work};
use devwerft_core::journey::{Begun, Idea, IncomingPhotos, PhotoPiece, picture_piece};
use devwerft_core::project::ProjectEntry;
use devwerft_link::{Ask, MAX_LINE};
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};

use super::ciwatch::CiWatch;
use super::explain;
use super::history::{history_dir, project_of, sessions_of};
use super::journey;
use super::lead;
use super::sessions::{Sessions, follow_from_phone};

/// Platz für die Einträge, der Rest der Nachricht braucht auch welchen.
const MAX_ENTRY_BYTES: usize = MAX_LINE / 4 * 3;
/// So viele Pull Requests zeigt das Handy.
const MAX_PULLS: usize = 10;
const MAX_FAILURES: usize = 10;
const MAX_LOG_CHARS: usize = 3_000;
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
        Ask::Resume { id, text } => {
            if let Some(work) = super::resume::paused(app)?.into_iter().find(|p| p.id == id) {
                check_resumable(work.work)?;
                if work.work == Work::Session {
                    writable(app, &id)?;
                }
            }
            super::resume::from_phone(app, &id, &text)?;
            Ok(Value::Null)
        }
        Ask::Changes { project } => reply(
            &repo_of(app, &project)?
                .changes_from_afar()
                .map_err(|e| e.to_string())?,
        ),
        Ask::Change { project, key } => {
            let found = repo_of(app, &project)?.change_from_afar(&key, MAX_ENTRY_BYTES);
            let found = found.map_err(|e| e.to_string())?;
            reply(&found.ok_or("Diese Änderung gibt es nicht mehr.")?)
        }
        Ask::Checks { project } => reply(&checks(app, &project_by(app, &project)?.path)?),
        Ask::Product { project } => journey::from_afar(app, &project_by(app, &project)?.path),
        Ask::ProductPicture {
            project,
            name,
            from,
        } => reply(&picture_piece(
            &project_by(app, &project)?.path,
            &name,
            from,
        )?),
        Ask::ProductStep { project, step } => {
            let path = project_by(app, &project)?.path;
            journey::step_from_afar(app, &path, step)?;
            journey::from_afar(app, &path)
        }
        Ask::ExplainRequest {
            session,
            request,
            question,
            language,
        } => reply(&explain::request_from_afar(
            app, session, &request, question, &language,
        )?),
        Ask::ExplainPicture {
            project,
            seen,
            question,
            language,
        } => {
            let path = project_by(app, &project)?.path;
            reply(&explain::picture_from_afar(
                app, path, &seen, question, &language,
            )?)
        }
        Ask::Begin {
            key,
            name,
            idea,
            language,
            photos,
        } => {
            let idea = Idea {
                key,
                name,
                text: idea,
                language,
                photos,
            };
            Ok(match journey::begin_from_afar(app, &idea)? {
                Begun::Missing(photos) => serde_json::json!({ "missing": photos }),
                Begun::There { project, .. } => serde_json::json!({ "project": project.id }),
            })
        }
        Ask::BeginPhoto {
            key,
            photo,
            from,
            total,
            data,
        } => {
            let data = BASE64
                .decode(data)
                .map_err(|_| "Diese Anfrage vom Handy ist unvollständig.")?;
            let piece = PhotoPiece {
                key: &key,
                photo: &photo,
                from,
                total,
                data: &data,
            };
            let store = super::attachments::store(app)?;
            app.state::<IncomingPhotos>().add(&store, piece)?;
            Ok(Value::Null)
        }
        Ask::Pins { project } => pins(app, &project),
        Ask::PinNote { project, pin, text } => {
            lead::note_from_afar(app, &project_by(app, &project)?.path, pin, &text)?;
            pins(app, &project)
        }
        Ask::PinStop { project, pin } => {
            lead::stop(app, &project_by(app, &project)?.path, pin)?;
            pins(app, &project)
        }
        Ask::PinGoOn { project, pin } => {
            lead::go_on_from_afar(app, &project_by(app, &project)?.path, pin)?;
            pins(app, &project)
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

fn project_by(app: &AppHandle, id: &str) -> Result<ProjectEntry, String> {
    projects(app)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "Dieses Projekt ist auf dem Desktop nicht bekannt.".into())
}

fn pins(app: &AppHandle, project: &str) -> Result<Value, String> {
    let project = project_by(app, project)?;
    lead::from_afar(app, &project.path, &project.name)
}

fn repo_of(app: &AppHandle, project: &str) -> Result<Repo, String> {
    Repo::open(&project_by(app, project)?.path).map_err(|e| e.to_string())
}

/// Pull Requests und CI, wie das Handy sie zeigt.
#[derive(Serialize)]
struct Checks {
    branch: Option<String>,
    /// Stand des aktuellen Commits. `None`, wenn der Dienst ihn nicht kennt.
    ci: Option<CiStatus>,
    failures: Vec<Failed>,
    /// Warum nicht von selbst repariert wird.
    hold: Option<String>,
    fixing: bool,
    pulls: Vec<Pull>,
    /// Offene Pull Requests, auch die in `pulls` fehlenden.
    total: usize,
    problem: Option<String>,
}

#[derive(Serialize)]
struct Failed {
    name: String,
    excerpt: Option<String>,
}

#[derive(Serialize)]
struct Pull {
    number: u64,
    title: String,
    author: String,
    head: String,
    base: String,
    draft: bool,
    ci: Option<CiState>,
}

fn checks(app: &AppHandle, project: &Path) -> Result<Checks, String> {
    let path = project.to_string_lossy();
    let mut remote = super::projects::remote_now(app, &path, MAX_PULLS)?;
    let head = Repo::open(project)
        .ok()
        .and_then(|repo| repo.log(1).ok()?.pop())
        .map(|commit| commit.id);
    // Der Wächter kennt Einzelheiten, aber vielleicht noch zum vorigen Commit.
    let watched = app
        .state::<Arc<CiWatch>>()
        .report(project)
        .filter(|r| r.sha.is_some() && r.sha == head);
    let red = remote
        .ci
        .as_ref()
        .is_some_and(|ci| ci.state == CiState::Failure);
    let (failures, hold, fixing) = match watched {
        Some(r) if red => (r.failures, r.hold, r.fix.is_some_and(|fix| fix.running)),
        _ => (Vec::new(), None, false),
    };
    remote.pull_ci.resize(remote.pull_requests.len(), None);
    Ok(Checks {
        branch: remote.ci_branch,
        ci: remote.ci,
        failures: failures
            .into_iter()
            .take(MAX_FAILURES)
            .map(|f| Failed {
                name: f.name,
                excerpt: f.excerpt.map(|text| ending(&text)),
            })
            .collect(),
        hold,
        fixing,
        total: remote.pull_requests.len(),
        pulls: remote
            .pull_requests
            .into_iter()
            .zip(remote.pull_ci)
            .take(MAX_PULLS)
            .map(|(pull, ci)| Pull {
                number: pull.number,
                title: pull.title,
                author: pull.author,
                head: pull.head,
                base: pull.base,
                draft: pull.draft,
                ci: ci.map(|ci| ci.state),
            })
            .collect(),
        problem: remote.problem,
    })
}

/// Das Ende eines Protokolls, dort steht meist der Grund. Zugangsdaten werden
/// vor dem Kürzen verdeckt, sonst bliebe ein halber Schlüssel unerkannt.
fn ending(text: &str) -> String {
    let text = mask_secrets(text, "••••••");
    let count = text.chars().count();
    if count <= MAX_LOG_CHARS {
        return text;
    }
    let rest: String = text.chars().skip(count - MAX_LOG_CHARS).collect();
    format!("… {rest}")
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
    let project = project_by(app, project)?;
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

const PARALLEL_ONLY_LOCAL: &str = "In „Parallel“ schreibst du nur am Rechner.";

fn check_resumable(work: Work) -> Result<(), String> {
    if work == Work::Parallel {
        Err(PARALLEL_ONLY_LOCAL.into())
    } else {
        Ok(())
    }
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
        Err(PARALLEL_ONLY_LOCAL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vom_protokoll_bleibt_das_ende() {
        assert_eq!(ending("kurz"), "kurz");
        let long = format!("{}Fehler ä", "x".repeat(MAX_LOG_CHARS));
        let end = ending(&long);
        assert!(end.starts_with("… x") && end.ends_with("Fehler ä"));
        assert_eq!(end.chars().count(), MAX_LOG_CHARS + 2);
    }

    #[test]
    fn zugangsdaten_im_protokoll_bleiben_am_rechner() {
        let token = format!("{}{}", "ghp_", "a1B2".repeat(9));
        // Auch dann, wenn der Schnitt mitten hindurchgeht.
        for filler in [0, MAX_LOG_CHARS - 20] {
            let end = ending(&format!("Anmeldung mit {token}\n{}", "x".repeat(filler)));
            assert!(!end.contains("a1B2"), "{end}");
        }
    }

    #[test]
    fn parallel_arbeitskopien_werden_nicht_vom_handy_fortgesetzt() {
        assert!(check_resumable(Work::Parallel).is_err());
        assert!(check_resumable(Work::Session).is_ok());
        assert!(check_resumable(Work::Flow).is_ok());
    }
}
