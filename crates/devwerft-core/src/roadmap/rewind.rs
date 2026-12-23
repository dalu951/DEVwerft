//! Den Plan an einen früheren Stand des Produkts angleichen (ADR-0069): Was
//! damals noch nicht fertig war, ist es auch jetzt nicht mehr.

use std::collections::HashSet;

use chrono::NaiveDate;

use super::model::{Roadmap, Task, TaskStatus};

/// Was sich am Plan geändert hat, als Kennungen von Aufgaben.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rewound {
    /// Wieder offen oder, auf Wunsch, aus dem Plan genommen.
    pub undone: Vec<String>,
    /// Wieder erledigt, weil der gewählte Stand sie enthält.
    pub done: Vec<String>,
}

/// Dieselbe Aufgabe? Kennungen entfernter Aufgaben werden neu vergeben.
fn same(a: &Task, b: &Task) -> bool {
    a.id == b.id
        && (a.title == b.title || (!a.description.is_empty() && a.description == b.description))
}

/// Gleicht `plan` an `then` an, den Plan im gewählten Stand. Später geplante
/// Aufgaben bleiben erhalten. Mit `leave_out` verschwinden die Aufgaben, die
/// erst nach dem Stand fertig wurden, statt wieder offen zu sein.
pub fn rewind(
    plan: &mut Roadmap,
    then: Option<&Roadmap>,
    leave_out: bool,
    today: NaiveDate,
) -> Rewound {
    let done_then: Vec<&Task> = then
        .into_iter()
        .flat_map(Roadmap::leaves)
        .filter(|t| t.status == TaskStatus::Done)
        .collect();
    let containers: HashSet<String> = plan
        .tasks
        .iter()
        .filter(|t| plan.is_container(&t.id))
        .map(|t| t.id.clone())
        .collect();
    let mut result = Rewound::default();
    let mut gone = Vec::new();
    for task in &mut plan.tasks {
        if containers.contains(&task.id) {
            continue;
        }
        let was_done = done_then.iter().find(|t| same(t, task));
        match (task.status, was_done) {
            (TaskStatus::Done, Some(_)) => {}
            (_, Some(then)) => {
                task.status = TaskStatus::Done;
                task.blocked_reason = None;
                task.branch.clone_from(&then.branch);
                task.started = then.started;
                task.finished = then.finished;
                task.evidence.clone_from(&then.evidence);
                result.done.push(task.id.clone());
            }
            (TaskStatus::Done | TaskStatus::InProgress, None) => {
                if task.status == TaskStatus::Done {
                    result.undone.push(task.id.clone());
                    if leave_out {
                        gone.push(task.id.clone());
                    }
                }
                task.status = TaskStatus::Open;
                task.branch = None;
                task.started = None;
                task.finished = None;
                task.evidence.clear();
            }
            (TaskStatus::Open | TaskStatus::Blocked, None) => {}
        }
    }
    // Einmal weggelassen und jetzt wieder im Produkt.
    for task in done_then {
        if plan.task(&task.id).is_none()
            && let Some(then) = then
        {
            bring_back(plan, then, task);
            result.done.push(task.id.clone());
        }
    }
    for id in gone {
        remove(plan, &id, &containers);
    }
    if !result.undone.is_empty() || !result.done.is_empty() {
        let list = |ids: &[String]| ids.join(", ");
        let mut parts = Vec::new();
        if !result.undone.is_empty() {
            let what = if leave_out {
                "weggelassen"
            } else {
                "wieder offen"
            };
            parts.push(format!("{what}: {}", list(&result.undone)));
        }
        if !result.done.is_empty() {
            parts.push(format!("wieder erledigt: {}", list(&result.done)));
        }
        plan.log(
            today,
            format!(
                "Zu einem gesicherten Stand gewechselt, {}",
                parts.join("; ")
            ),
        );
    }
    result
}

fn bring_back(plan: &mut Roadmap, then: &Roadmap, task: &Task) {
    if plan.phase(&task.phase).is_none()
        && let Some(phase) = then.phase(&task.phase)
    {
        let mut phase = phase.clone();
        phase.depends_on.retain(|d| plan.phase(d).is_some());
        phase.lane = phase
            .lane
            .filter(|l| plan.lanes.iter().any(|lane| lane.id == *l));
        phase.stage = phase
            .stage
            .filter(|s| plan.stages.iter().any(|stage| stage.id == *s));
        plan.phases.push(phase);
    }
    let mut task = task.clone();
    task.depends_on.retain(|d| plan.task(d).is_some());
    task.parent = task.parent.filter(|p| plan.task(p).is_some());
    plan.tasks.push(task);
}

/// Wer von der Aufgabe abhing, hängt danach von ihren Abhängigkeiten ab.
/// Sammelpunkte ohne Unteraufgaben gehen mit.
fn remove(plan: &mut Roadmap, id: &str, containers: &HashSet<String>) {
    let Some(at) = plan.tasks.iter().position(|t| t.id == id) else {
        return;
    };
    let task = plan.tasks.remove(at);
    for other in &mut plan.tasks {
        if other.depends_on.iter().any(|d| d == id) {
            other.depends_on.retain(|d| d != id);
            for d in &task.depends_on {
                if !other.depends_on.contains(d) && *d != other.id {
                    other.depends_on.push(d.clone());
                }
            }
        }
    }
    if let Some(parent) = task.parent
        && containers.contains(&parent)
        && !plan.is_container(&parent)
    {
        remove(plan, &parent, containers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roadmap::Phase;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()
    }

    /// Aufgaben in einer Kette, die ersten `done` davon erledigt.
    fn plan(titles: &[&str], done: usize) -> Roadmap {
        let mut plan = Roadmap::new("Plan", day());
        plan.phases.push(Phase::new("p", "Bauen", "läuft"));
        for (i, title) in titles.iter().enumerate() {
            let mut task = Task::new(&format!("T-{}", i + 1), "p", title, 2.0);
            if i > 0 {
                task.depends_on.push(format!("T-{i}"));
            }
            if i < done {
                task.status = TaskStatus::Done;
                task.finished = Some(day());
            }
            plan.tasks.push(task);
        }
        plan
    }

    fn state(plan: &Roadmap) -> String {
        plan.tasks
            .iter()
            .map(|t| match t.status {
                TaskStatus::Done => 'x',
                TaskStatus::Blocked => '!',
                TaskStatus::InProgress => '~',
                TaskStatus::Open => 'o',
            })
            .collect()
    }

    #[test]
    fn spaetere_schritte_sind_wieder_offen_und_vorwaerts_wieder_fertig() {
        let then = plan(&["A", "B"], 1);
        let full = plan(&["A", "B", "Wunsch", "D"], 3);
        let mut now = full.clone();
        let result = rewind(&mut now, Some(&then), false, day());
        assert_eq!(state(&now), "xooo");
        assert_eq!(result.undone, ["T-2", "T-3"]);
        assert!(now.task("T-2").unwrap().finished.is_none());
        now.validate().unwrap();

        let result = rewind(&mut now, Some(&full), false, day());
        assert_eq!(state(&now), "xxxo");
        assert_eq!(result.done, ["T-2", "T-3"]);
        assert_eq!(
            rewind(&mut now, Some(&full), false, day()),
            Rewound::default()
        );
        assert_eq!(now.history.len(), 2);
    }

    #[test]
    fn weggelassene_schritte_kommen_mit_ihrem_stand_zurueck() {
        let then = plan(&["A", "B", "C"], 1);
        let full = plan(&["A", "B", "C"], 2);
        let mut now = full.clone();
        rewind(&mut now, Some(&then), true, day());
        assert_eq!(state(&now), "xo");
        assert_eq!(now.task("T-3").unwrap().depends_on, ["T-1"]);
        now.validate().unwrap();

        rewind(&mut now, Some(&full), false, day());
        assert_eq!(now.task("T-2").unwrap().status, TaskStatus::Done);
        now.validate().unwrap();
    }

    #[test]
    fn neu_vergebene_kennung_gilt_nicht_als_erledigt() {
        let then = plan(&["A", "B"], 2);
        let mut now = plan(&["A", "Etwas anderes"], 1);
        rewind(&mut now, Some(&then), false, day());
        assert_eq!(state(&now), "xo");
    }

    #[test]
    fn leere_sammelpunkte_gehen_mit_und_angefangenes_ist_offen() {
        let mut now = plan(&["Gruppe", "Teil", "Rest"], 0);
        now.tasks[1].parent = Some("T-1".into());
        now.tasks[1].depends_on.clear();
        now.tasks[1].status = TaskStatus::Done;
        now.tasks[2].depends_on = vec!["T-1".into()];
        now.tasks[2].status = TaskStatus::InProgress;
        let result = rewind(&mut now, None, true, day());
        assert_eq!(result.undone, ["T-2"]);
        assert_eq!(now.tasks.len(), 1);
        assert_eq!(now.tasks[0].status, TaskStatus::Open);
        now.validate().unwrap();
    }
}
