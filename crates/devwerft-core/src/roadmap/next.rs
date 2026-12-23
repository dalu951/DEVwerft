//! Schnittstelle zum geführten Ablauf (ADR-0013).
//!
//! Der geführte Ablauf fragt mit [`next_tasks`] nach den nächsten Aufgaben,
//! meldet mit [`task_started`] den Beginn und mit [`task_finished`] das Ende.
//! Mehr braucht er von der Roadmap nicht.

use chrono::NaiveDate;
use serde::Serialize;

use super::RoadmapError;
use super::model::{Evidence, Priority, Roadmap, TaskStatus};

/// Eine Aufgabe, die jetzt bearbeitet werden kann.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NextTask {
    pub id: String,
    pub title: String,
    pub description: String,
    pub acceptance: Vec<String>,
    pub estimate_hours: f32,
    pub phase_id: String,
    pub phase_name: String,
    /// Kurzform der Stufe, z. B. „Stufe 1“ (leer ohne Stufe).
    pub stage: String,
    /// `true`, wenn die Aufgabe schon begonnen wurde und fortgesetzt wird.
    pub resume: bool,
    /// Branch, auf dem gearbeitet wird oder gearbeitet werden soll.
    pub branch: String,
    /// Fertiger Arbeitsauftrag für den Agenten, ohne ECC-Begriffe.
    pub brief: String,
}

/// Liefert bis zu `limit` Aufgaben, die jetzt bearbeitet werden können.
///
/// Begonnene Aufgaben kommen zuerst. Danach folgen offene Aufgaben, deren
/// Abhängigkeiten erledigt sind, sortiert nach Phase, Priorität und
/// Reihenfolge im Plan. Blockierte und erledigte Aufgaben fehlen.
pub fn next_tasks(roadmap: &Roadmap, limit: usize) -> Vec<NextTask> {
    let done = |id: &str| {
        roadmap
            .task(id)
            .is_some_and(|t| t.status == TaskStatus::Done)
    };
    let rank = |p: Priority| match p {
        Priority::High => 0,
        Priority::Normal => 1,
        Priority::Low => 2,
    };
    let mut ready: Vec<(usize, &super::model::Task)> = roadmap
        .tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| !roadmap.is_container(&t.id))
        .filter(|(_, t)| match t.status {
            TaskStatus::InProgress => true,
            TaskStatus::Open => {
                roadmap.effective_deps(&t.id).iter().all(|d| done(d))
                    && phase_ready(roadmap, &t.phase)
            }
            TaskStatus::Done | TaskStatus::Blocked => false,
        })
        .collect();
    ready.sort_by_key(|(i, t)| {
        (
            t.status != TaskStatus::InProgress,
            roadmap.phase_index(&t.phase),
            rank(t.priority),
            *i,
        )
    });
    ready
        .into_iter()
        .take(limit)
        .map(|(_, t)| describe(roadmap, t))
        .collect()
}

/// Eine bestimmte Aufgabe in jedem Zustand, um begonnene Arbeit fortzusetzen.
pub fn find_task(roadmap: &Roadmap, id: &str) -> Option<NextTask> {
    roadmap.task(id).map(|t| describe(roadmap, t))
}

fn describe(roadmap: &Roadmap, t: &super::model::Task) -> NextTask {
    let phase = roadmap.phase(&t.phase);
    let stage = phase
        .and_then(|p| p.stage)
        .and_then(|s| roadmap.stage(s))
        .map(|s| s.short.clone())
        .unwrap_or_default();
    NextTask {
        id: t.id.clone(),
        title: t.title.clone(),
        description: t.description.clone(),
        acceptance: t.acceptance.clone(),
        estimate_hours: t.estimate_hours,
        phase_id: t.phase.clone(),
        phase_name: phase.map(|p| p.name.clone()).unwrap_or_default(),
        stage,
        resume: t.status == TaskStatus::InProgress,
        branch: t
            .branch
            .clone()
            .unwrap_or_else(|| branch_name(&t.id, &t.title)),
        brief: brief(roadmap, t),
    }
}

/// Alle Phasen, von denen `phase` abhängt, sind erledigt (alle Blätter fertig).
fn phase_ready(roadmap: &Roadmap, phase: &str) -> bool {
    roadmap.phase(phase).is_none_or(|p| {
        p.depends_on.iter().all(|dep| {
            roadmap
                .leaves()
                .filter(|t| t.phase == *dep)
                .all(|t| t.status == TaskStatus::Done)
        })
    })
}

/// Markiert eine Aufgabe als begonnen.
pub fn task_started(
    roadmap: &mut Roadmap,
    id: &str,
    branch: Option<String>,
    today: NaiveDate,
) -> Result<(), RoadmapError> {
    let open_deps: Vec<String> = {
        let task = roadmap
            .task(id)
            .ok_or_else(|| RoadmapError::UnknownTask(id.into()))?;
        if roadmap.is_container(&task.id) {
            return Err(RoadmapError::Invalid(format!(
                "{id} ist ein Sammelpunkt; begonnen werden seine Unteraufgaben"
            )));
        }
        roadmap
            .effective_deps(&task.id)
            .into_iter()
            .filter(|d| roadmap.task(d).is_none_or(|t| t.status != TaskStatus::Done))
            .collect()
    };
    if !open_deps.is_empty() {
        return Err(RoadmapError::NotReady {
            task: id.into(),
            waiting_for: open_deps,
        });
    }
    let task = roadmap.task_mut(id)?;
    if task.status == TaskStatus::Done {
        return Err(RoadmapError::AlreadyDone(id.into()));
    }
    task.status = TaskStatus::InProgress;
    task.blocked_reason = None;
    task.started.get_or_insert(today);
    if let Some(branch) = branch.filter(|b| !b.trim().is_empty()) {
        task.branch = Some(branch);
    }
    let text = format!("{} begonnen", task.id);
    roadmap.log(today, text);
    Ok(())
}

/// Markiert eine Aufgabe als erledigt und hängt den Beleg an.
pub fn task_finished(
    roadmap: &mut Roadmap,
    id: &str,
    evidence: Evidence,
    today: NaiveDate,
) -> Result<(), RoadmapError> {
    let task = roadmap.task_mut(id)?;
    task.status = TaskStatus::Done;
    task.blocked_reason = None;
    task.started.get_or_insert(today);
    task.finished = Some(today);
    if !task.evidence.contains(&evidence) {
        task.evidence.push(evidence);
    }
    let text = format!("{} erledigt", task.id);
    roadmap.log(today, text);
    Ok(())
}

/// Markiert eine Aufgabe als blockiert, z. B. wenn der Agent nicht weiterkommt.
pub fn task_blocked(
    roadmap: &mut Roadmap,
    id: &str,
    reason: &str,
    today: NaiveDate,
) -> Result<(), RoadmapError> {
    let task = roadmap.task_mut(id)?;
    if task.status == TaskStatus::Done {
        return Err(RoadmapError::AlreadyDone(id.into()));
    }
    task.status = TaskStatus::Blocked;
    task.blocked_reason = Some(reason.trim().to_string());
    let text = format!("{} blockiert: {}", task.id, reason.trim());
    roadmap.log(today, text);
    Ok(())
}

/// Branch-Name nach der Konvention `roadmap/<id>-<kurztitel>`.
pub fn branch_name(id: &str, title: &str) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        let mapped = match c {
            'ä' => "ae".to_string(),
            'ö' => "oe".to_string(),
            'ü' => "ue".to_string(),
            'ß' => "ss".to_string(),
            c if c.is_ascii_alphanumeric() => c.to_string(),
            _ => "-".to_string(),
        };
        slug.push_str(&mapped);
    }
    let slug: Vec<&str> = slug.split('-').filter(|s| !s.is_empty()).collect();
    let mut short = String::new();
    for part in slug {
        if short.len() + part.len() > 40 {
            break;
        }
        if !short.is_empty() {
            short.push('-');
        }
        short.push_str(part);
    }
    let id = id.to_lowercase();
    if short.is_empty() {
        format!("roadmap/{id}")
    } else {
        format!("roadmap/{id}-{short}")
    }
}

fn brief(roadmap: &Roadmap, task: &super::model::Task) -> String {
    let mut out = format!("Aufgabe {}: {}\n", task.id, task.title);
    if let Some(p) = roadmap.phase(&task.phase) {
        out.push_str(&format!("Phase: {} ({})\n", p.name, p.goal));
    }
    if !task.description.trim().is_empty() {
        out.push_str(&format!("\n{}\n", task.description.trim()));
    }
    if !task.acceptance.is_empty() {
        out.push_str("\nFertig, wenn:\n");
        for a in &task.acceptance {
            out.push_str(&format!("- {a}\n"));
        }
    }
    out.push_str(&format!(
        "\nCommits bekommen die Zeile `Roadmap-Task: {}` am Ende der Nachricht.\n",
        task.id
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roadmap::model::{EvidenceKind, Phase, Stage, Task};

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 1, d).unwrap()
    }

    fn sample() -> Roadmap {
        let mut r = Roadmap::new("Demo", day(4));
        r.stages = vec![Stage {
            id: 1,
            short: "Stufe 1".into(),
            label: String::new(),
            date: None,
            detail: String::new(),
        }];
        let mut m1 = Phase::new("M1", "Fundament", "App startet");
        m1.stage = Some(1);
        r.phases = vec![m1, Phase::new("M2", "Funktionen", "Kernfunktionen laufen")];
        let mut t1 = Task::new("T1", "M1", "Gerüst anlegen", 4.0);
        t1.acceptance = vec!["cargo test läuft".into()];
        let mut t2 = Task::new("T2", "M1", "CI einrichten", 2.0);
        t2.depends_on = vec!["T1".into()];
        let mut t3 = Task::new("T3", "M2", "Login bauen", 8.0);
        t3.priority = Priority::High;
        let t4 = Task::new("T4", "M1", "Lizenz wählen", 1.0);
        r.tasks = vec![t1, t2, t3, t4];
        r
    }

    fn ids(tasks: &[NextTask]) -> Vec<&str> {
        tasks.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn liefert_nur_bereite_aufgaben_in_phasen_reihenfolge() {
        let r = sample();
        assert_eq!(ids(&next_tasks(&r, 10)), ["T1", "T4", "T3"]);
        assert_eq!(ids(&next_tasks(&r, 1)), ["T1"]);
    }

    #[test]
    fn begonnene_aufgaben_kommen_zuerst() {
        let mut r = sample();
        task_started(&mut r, "T3", None, day(5)).unwrap();
        let next = next_tasks(&r, 10);
        assert_eq!(ids(&next), ["T3", "T1", "T4"]);
        assert!(next[0].resume);
        assert_eq!(r.task("T3").unwrap().started, Some(day(5)));
    }

    #[test]
    fn erledigte_aufgabe_gibt_abhaengige_frei() {
        let mut r = sample();
        let ev = Evidence {
            kind: EvidenceKind::Commit,
            reference: "abc123".into(),
            note: String::new(),
        };
        task_finished(&mut r, "T1", ev.clone(), day(6)).unwrap();
        task_finished(&mut r, "T1", ev, day(6)).unwrap();
        assert_eq!(r.task("T1").unwrap().evidence.len(), 1);
        assert_eq!(ids(&next_tasks(&r, 10)), ["T2", "T4", "T3"]);
        assert_eq!(r.history.len(), 2);
    }

    #[test]
    fn start_vor_abhaengigkeit_wird_abgelehnt() {
        let mut r = sample();
        let err = task_started(&mut r, "T2", None, day(5)).unwrap_err();
        assert!(
            matches!(err, RoadmapError::NotReady { ref waiting_for, .. } if waiting_for == &["T1"])
        );
        assert!(matches!(
            task_started(&mut r, "X", None, day(5)),
            Err(RoadmapError::UnknownTask(_))
        ));
    }

    #[test]
    fn blockierte_aufgaben_fehlen_bis_zum_neustart() {
        let mut r = sample();
        task_blocked(&mut r, "T1", "Zugang fehlt", day(5)).unwrap();
        assert_eq!(ids(&next_tasks(&r, 10)), ["T4", "T3"]);
        assert_eq!(
            r.task("T1").unwrap().blocked_reason.as_deref(),
            Some("Zugang fehlt")
        );
        task_started(&mut r, "T1", Some("feat/geruest".into()), day(6)).unwrap();
        let next = next_tasks(&r, 1);
        assert_eq!(next[0].branch, "feat/geruest");
        assert!(r.task("T1").unwrap().blocked_reason.is_none());
    }

    #[test]
    fn erledigte_aufgabe_kann_nicht_erneut_starten_oder_blockieren() {
        let mut r = sample();
        let ev = Evidence {
            kind: EvidenceKind::Manual,
            reference: "von Hand".into(),
            note: String::new(),
        };
        task_finished(&mut r, "T4", ev, day(5)).unwrap();
        assert!(matches!(
            task_started(&mut r, "T4", None, day(6)),
            Err(RoadmapError::AlreadyDone(_))
        ));
        assert!(matches!(
            task_blocked(&mut r, "T4", "x", day(6)),
            Err(RoadmapError::AlreadyDone(_))
        ));
    }

    #[test]
    fn auftrag_enthaelt_abnahme_und_commit_konvention() {
        let next = next_tasks(&sample(), 1);
        let brief = &next[0].brief;
        assert!(brief.contains("Aufgabe T1: Gerüst anlegen"));
        assert!(brief.contains("Phase: Fundament (App startet)"));
        assert_eq!(next[0].stage, "Stufe 1");
        assert_eq!(next[0].phase_name, "Fundament");
        assert!(brief.contains("- cargo test läuft"));
        assert!(brief.contains("Roadmap-Task: T1"));
        assert!(!brief.to_lowercase().contains("ecc"));
        assert_eq!(next[0].branch, "roadmap/t1-geruest-anlegen");
    }

    #[test]
    fn branch_namen_sind_kurz_und_sauber() {
        assert_eq!(
            branch_name("T-12", "Größe ändern & prüfen!"),
            "roadmap/t-12-groesse-aendern-pruefen"
        );
        assert_eq!(branch_name("T9", "???"), "roadmap/t9");
        let long = branch_name("T1", &"wort ".repeat(30));
        assert!(long.len() <= "roadmap/t1-".len() + 40);
    }
}
