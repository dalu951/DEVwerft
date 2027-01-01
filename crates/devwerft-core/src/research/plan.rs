//! Große Features in die Roadmap einplanen (ADR-0013): eine neue Phase mit
//! den Teilaufgaben aus der Forschung, angehängt als Änderungsliste, nicht als
//! neuer Plan. Danach arbeitet der geführte Ablauf die Aufgaben ab.

use std::path::Path;

use chrono::NaiveDate;

use super::report::ResearchReport;
use crate::foreign::{Source, clean};
use crate::roadmap::{
    Change, Origin, Phase, Roadmap, RoadmapError, Task, apply_changes, next_task_id, store,
};

/// Ergebnis des Einplanens.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Planned {
    pub phase: String,
    /// Neue Aufgaben in Reihenfolge.
    pub tasks: Vec<String>,
    /// Ob die Roadmap dafür neu angelegt wurde.
    pub created: bool,
}

/// Änderungsliste für `roadmap` aus dem Bericht.
pub fn roadmap_changes(
    roadmap: &Roadmap,
    report: &ResearchReport,
    goal: &str,
) -> (Vec<Change>, Planned) {
    // Beim Bauen aus einem Issue ist das Ziel dessen Titel, und die Roadmap
    // geht später wieder in Aufträge (ADR-0046).
    let wish = clean(Source::Issue, goal).text.trim().to_string();
    let phase_id = unique_phase_id(roadmap, &report.title);
    let mut phase = Phase::new(
        &phase_id,
        if report.title.trim().is_empty() {
            "Neues Feature"
        } else {
            report.title.trim()
        },
        report.summary.trim(),
    );
    phase.deliverables = report.subtasks.iter().map(|t| t.title.clone()).collect();
    phase.notes = report
        .risks
        .iter()
        .map(|r| format!("Risiko: {r}"))
        .chain(std::iter::once(format!("Wunsch: {wish}")))
        .collect();
    let after = roadmap.phases.last().map(|p| p.id.clone());

    let mut work = roadmap.clone();
    work.phases.push(phase.clone());
    let mut changes = vec![Change::AddPhase { phase, after }];
    let mut ids = Vec::new();
    for sub in &report.subtasks {
        let id = next_task_id(&work);
        let mut task = Task::new(&id, &phase_id, sub.title.trim(), sub.estimate_hours);
        task.description = sub.description.clone();
        task.acceptance = sub.acceptance.clone();
        task.routine = sub.routine;
        task.depends_on = sub
            .depends_on
            .iter()
            .filter_map(|d| ids.get(d.checked_sub(1)?).cloned())
            .collect();
        work.tasks.push(task.clone());
        changes.push(Change::AddTask { task });
        ids.push(id);
    }
    (
        changes,
        Planned {
            phase: phase_id,
            tasks: ids,
            created: false,
        },
    )
}

/// Plant den Bericht in die Roadmap des Repos ein und speichert sie (mit
/// Sicherung für „Rückgängig“). Ohne Roadmap wird eine angelegt.
pub fn plan_into_roadmap(
    repo: &Path,
    report: &ResearchReport,
    goal: &str,
    today: NaiveDate,
) -> Result<Planned, RoadmapError> {
    if report.subtasks.is_empty() {
        return Err(RoadmapError::Invalid(
            "Die Forschung hat keine Teilaufgaben ergeben".into(),
        ));
    }
    let (mut roadmap, created) = match store::load(repo)? {
        Some(r) => (r, false),
        None => {
            let name = repo
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Projekt".into());
            (Roadmap::new(&format!("Roadmap {name}"), today), true)
        }
    };
    let (changes, mut planned) = roadmap_changes(&roadmap, report, goal);
    apply_changes(&mut roadmap, &changes, Origin::Agent, today)?;
    store::save_version(repo, &roadmap)?;
    planned.created = created;
    Ok(planned)
}

fn unique_phase_id(roadmap: &Roadmap, title: &str) -> String {
    let slug = crate::flow::branch_name(title);
    let base = slug.trim_start_matches("devwerft/");
    let base: String = base.chars().take(24).collect();
    let base = base.trim_end_matches('-');
    let base = if base.is_empty() || base == "feature" {
        "feature".to_string()
    } else {
        base.to_string()
    };
    let mut id = base.clone();
    let mut n = 2;
    while roadmap.phase(&id).is_some() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::research::Subtask;

    fn report() -> ResearchReport {
        ResearchReport {
            title: "Suche über Repos".into(),
            summary: "Suche bauen".into(),
            risks: vec!["Index groß".into()],
            subtasks: vec![
                Subtask {
                    title: "Index".into(),
                    estimate_hours: 6.0,
                    ..Default::default()
                },
                Subtask {
                    title: "Abfrage".into(),
                    depends_on: vec![1],
                    acceptance: vec!["findet Branches".into()],
                    estimate_hours: 4.0,
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn neue_roadmap_mit_phase_und_aufgaben() {
        let dir = tempfile::tempdir().unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let planned = plan_into_roadmap(dir.path(), &report(), "Suche", today).unwrap();
        assert!(planned.created);
        assert_eq!(planned.phase, "suche-ueber-repos");
        assert_eq!(planned.tasks, ["T-001", "T-002"]);
        let roadmap = store::load(dir.path()).unwrap().unwrap();
        let t2 = roadmap.task("T-002").unwrap();
        assert_eq!(t2.depends_on, ["T-001"]);
        assert_eq!(t2.phase, "suche-ueber-repos");
        assert_eq!(t2.acceptance, ["findet Branches"]);
        let phase = roadmap.phase("suche-ueber-repos").unwrap();
        assert!(phase.notes.iter().any(|n| n == "Risiko: Index groß"));

        // Ein zweites Mal: eigene Phase, fortlaufende Aufgaben.
        let again = plan_into_roadmap(dir.path(), &report(), "Suche", today).unwrap();
        assert!(!again.created);
        assert_eq!(again.phase, "suche-ueber-repos-2");
        assert_eq!(again.tasks, ["T-003", "T-004"]);
        let roadmap = store::load(dir.path()).unwrap().unwrap();
        assert_eq!(roadmap.task("T-004").unwrap().depends_on, ["T-003"]);
    }

    #[test]
    fn ohne_teilaufgaben_nichts_einplanen() {
        let dir = tempfile::tempdir().unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let mut r = report();
        r.subtasks.clear();
        assert!(plan_into_roadmap(dir.path(), &r, "x", today).is_err());
        assert!(store::load(dir.path()).unwrap().is_none());
    }
}
