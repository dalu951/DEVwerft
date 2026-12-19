//! Eine Idee wird zur Roadmap-Aufgabe.

use std::path::Path;

use chrono::NaiveDate;

use super::IdeaError;
use super::book::{Idea, IdeaBook, IdeaKind, IdeaStatus};
use crate::roadmap::{
    Applied, Change, Priority, Roadmap, Task, TaskStatus, edit, next_task_id, next_tasks, store,
};

/// Phase für die neue Aufgabe: die vom Agenten genannte, wenn es sie gibt und
/// sie noch offen ist; sonst die Phase der nächsten Aufgabe; sonst die erste
/// offene; sonst die letzte.
pub fn choose_phase(roadmap: &Roadmap, idea: &Idea) -> Option<String> {
    let open = |id: &str| {
        let mut tasks = roadmap.tasks.iter().filter(|t| t.phase == id).peekable();
        tasks.peek().is_none() || tasks.any(|t| t.status != TaskStatus::Done)
    };
    if let Some(wanted) = &idea.phase
        && roadmap.phase(wanted).is_some()
        && open(wanted)
    {
        return Some(wanted.clone());
    }
    if let Some(next) = next_tasks(roadmap, 1).into_iter().next() {
        return Some(next.phase_id);
    }
    roadmap
        .phases
        .iter()
        .find(|p| open(&p.id))
        .or_else(|| roadmap.phases.last())
        .map(|p| p.id.clone())
}

/// Die Aufgabe, die aus der Idee wird.
pub fn to_task(roadmap: &Roadmap, idea: &Idea) -> Result<Task, IdeaError> {
    let phase = choose_phase(roadmap, idea).ok_or(IdeaError::NoPhase)?;
    let mut task = Task::new(
        &next_task_id(roadmap),
        &phase,
        &idea.title,
        idea.effort.hours(),
    );
    task.description = match (idea.detail.trim(), idea.why.trim()) {
        ("", "") => String::new(),
        (d, "") => d.to_string(),
        ("", w) => format!("Warum: {w}"),
        (d, w) => format!("{d}\n\nWarum: {w}"),
    };
    task.acceptance = idea.acceptance.clone();
    task.priority = match idea.kind {
        IdeaKind::NextStep => Priority::High,
        IdeaKind::Improvement | IdeaKind::Quality => Priority::Normal,
    };
    Ok(task)
}

/// Übernimmt die Idee als Aufgabe in die Roadmap (mit Sicherung für
/// „Rückgängig“) und merkt sie in der Ideenliste. Liefert die neue Roadmap,
/// was geändert wurde, und die Aufgaben-ID. Das Einplanen der Nachbarn
/// übernimmt der Aufrufer wie bei jeder Nutzer-Änderung.
pub fn adopt(
    repo: &Path,
    book: &mut IdeaBook,
    id: &str,
    today: NaiveDate,
    now: i64,
) -> Result<(Roadmap, Applied, String), IdeaError> {
    let idea = book
        .get(id)
        .cloned()
        .ok_or_else(|| IdeaError::Unknown(id.into()))?;
    if idea.status == IdeaStatus::Adopted {
        return Err(IdeaError::AlreadyAdopted(idea.task.unwrap_or_default()));
    }
    let roadmap = store::load(repo)?.ok_or(IdeaError::NoRoadmap)?;
    let task = to_task(&roadmap, &idea)?;
    let task_id = task.id.clone();
    let (roadmap, applied) = edit(repo, &[Change::AddTask { task }], today)?;
    book.mark_adopted(id, &task_id, now)?;
    Ok((roadmap, applied, task_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ideas::{Effort, Proposal, Trigger};
    use crate::roadmap::Phase;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    }

    fn roadmap() -> Roadmap {
        let mut r = Roadmap::new("App", today());
        r.phases.push(Phase::new("basis", "Grundlage", "Steht"));
        r.phases.push(Phase::new("ausbau", "Ausbau", "Mehr"));
        let mut done = Task::new("T-001", "basis", "Gerüst", 2.0);
        done.status = TaskStatus::Done;
        r.tasks.push(done);
        r.tasks.push(Task::new("T-002", "ausbau", "Export", 3.0));
        r
    }

    fn idea(phase: Option<&str>) -> Idea {
        let mut book = IdeaBook::default();
        book.add(
            vec![Proposal {
                kind: IdeaKind::NextStep,
                title: "PDF-Export".into(),
                detail: "Export als PDF".into(),
                why: "Nutzer fragen danach".into(),
                effort: Effort::Large,
                phase: phase.map(str::to_string),
                acceptance: vec!["PDF öffnet sich".into()],
            }],
            Trigger::Manual,
            1,
        );
        book.ideas.remove(0)
    }

    #[test]
    fn waehlt_genannte_offene_phase() {
        assert_eq!(
            choose_phase(&roadmap(), &idea(Some("ausbau"))).as_deref(),
            Some("ausbau")
        );
    }

    #[test]
    fn erledigte_oder_unbekannte_phase_faellt_auf_naechste_aufgabe() {
        let r = roadmap();
        assert_eq!(
            choose_phase(&r, &idea(Some("basis"))).as_deref(),
            Some("ausbau")
        );
        assert_eq!(
            choose_phase(&r, &idea(Some("gibtsnicht"))).as_deref(),
            Some("ausbau")
        );
        let empty = Roadmap::new("Leer", today());
        assert_eq!(choose_phase(&empty, &idea(None)), None);
        assert!(matches!(
            to_task(&empty, &idea(None)),
            Err(IdeaError::NoPhase)
        ));
    }

    #[test]
    fn baut_die_aufgabe() {
        let task = to_task(&roadmap(), &idea(None)).unwrap();
        assert_eq!(task.id, "T-003");
        assert_eq!(task.phase, "ausbau");
        assert_eq!(task.estimate_hours, 8.0);
        assert_eq!(task.priority, Priority::High);
        assert_eq!(
            task.description,
            "Export als PDF\n\nWarum: Nutzer fragen danach"
        );
        assert_eq!(task.acceptance, vec!["PDF öffnet sich"]);
    }

    #[test]
    fn uebernimmt_in_die_roadmap_und_merkt_es() {
        let dir = tempfile::tempdir().unwrap();
        store::save(dir.path(), &roadmap()).unwrap();
        let mut book = IdeaBook {
            ideas: vec![idea(Some("ausbau"))],
            ..IdeaBook::default()
        };
        let (r, applied, task) = adopt(dir.path(), &mut book, "I-001", today(), 5).unwrap();
        assert_eq!(task, "T-003");
        assert!(r.task("T-003").is_some());
        assert!(applied.needs_ripple);
        assert_eq!(store::load(dir.path()).unwrap().unwrap().tasks.len(), 3);
        let stored = book.get("I-001").unwrap();
        assert_eq!(stored.status, IdeaStatus::Adopted);
        assert_eq!(stored.task.as_deref(), Some("T-003"));
        // Zweimal geht nicht.
        assert!(matches!(
            adopt(dir.path(), &mut book, "I-001", today(), 6),
            Err(IdeaError::AlreadyAdopted(t)) if t == "T-003"
        ));
    }

    #[test]
    fn ohne_roadmap_klare_meldung() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = IdeaBook {
            ideas: vec![idea(None)],
            ..IdeaBook::default()
        };
        assert!(matches!(
            adopt(dir.path(), &mut book, "I-001", today(), 1),
            Err(IdeaError::NoRoadmap)
        ));
        assert!(matches!(
            adopt(dir.path(), &mut book, "I-9", today(), 1),
            Err(IdeaError::Unknown(_))
        ));
    }
}
