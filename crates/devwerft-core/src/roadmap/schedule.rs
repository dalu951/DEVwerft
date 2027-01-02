//! Terminrechnung: aus Schätzungen, Kapazität, Pausen und Abhängigkeiten
//! werden realistische Termine für Aufgaben, Phasen, Meilensteine und Stufen.
//!
//! Annahme wie in der Kunden-Roadmap-Vorlage: eine Person arbeitet die Aufgaben der
//! Reihe nach ab. Jede Schätzung bekommt den Puffer aus der Kapazität
//! aufgeschlagen. Erledigte Aufgaben behalten ihre echten Daten, offene werden
//! ab heute (frühestens ab Planstart) eingeplant.

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use super::RoadmapError;
use super::model::{Placement, Roadmap, TaskStatus};

/// Ein Arbeitskalender mit Arbeitstagen und Pausen.
#[derive(Debug, Clone)]
pub struct Calendar {
    days_per_week: u8,
    pauses: Vec<(NaiveDate, NaiveDate)>,
}

impl Calendar {
    pub fn new(roadmap: &Roadmap) -> Self {
        Self {
            days_per_week: roadmap.capacity.days_per_week,
            pauses: roadmap.pauses.iter().map(|p| (p.from, p.to)).collect(),
        }
    }

    pub fn is_workday(&self, day: NaiveDate) -> bool {
        let weekday = day.weekday().num_days_from_monday() as u8;
        weekday < self.days_per_week && !self.pauses.iter().any(|(f, t)| *f <= day && day <= *t)
    }

    /// Der Tag selbst, falls Arbeitstag, sonst der nächste Arbeitstag.
    pub fn next_workday(&self, mut day: NaiveDate) -> NaiveDate {
        // Höchstens ein paar Jahre suchen, falls Pausen alles abdecken.
        for _ in 0..3660 {
            if self.is_workday(day) {
                return day;
            }
            let Some(next) = day.checked_add_signed(Duration::days(1)) else {
                return day;
            };
            day = next;
        }
        day
    }

    /// Arbeitstage von `from` bis `to` (beide eingeschlossen).
    pub fn workdays(&self, from: NaiveDate, to: NaiveDate) -> i64 {
        if to < from {
            return -self.workdays(to, from);
        }
        let mut count = 0;
        let mut day = from;
        while day <= to {
            if self.is_workday(day) {
                count += 1;
            }
            let Some(next) = day.checked_add_signed(Duration::days(1)) else {
                break;
            };
            day = next;
        }
        count
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaskDates {
    pub id: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// Geplante Stunden inklusive Puffer.
    pub hours: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PhaseDates {
    pub id: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub progress: f32,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    /// Prognose mit Reserve vor dem Zieltermin.
    OnTrack,
    /// Prognose trifft den Zieltermin nur knapp (weniger als 3 Arbeitstage Reserve).
    Tight,
    /// Prognose liegt nach dem Zieltermin.
    Late,
    /// Kein Zieltermin gesetzt.
    Open,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StageForecast {
    pub id: u32,
    pub short: String,
    pub target: Option<NaiveDate>,
    pub forecast: Option<NaiveDate>,
    /// Arbeitstage zwischen Prognose und Zieltermin (negativ = Verzug).
    pub slack_days: Option<i64>,
    pub health: Health,
}

/// Kennzahlen für den Kopf der Roadmap („Ziele und Eckdaten“).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Facts {
    /// Fortschritt nach geschätzten Stunden, 0 bis 1.
    pub progress: f32,
    pub hours_done: f32,
    pub hours_left: f32,
    pub tasks_done: usize,
    pub tasks_total: usize,
    /// Arbeitswochen von heute bis zur Prognose der ersten offenen Stufe.
    pub weeks_to_next_stage: Option<f32>,
    pub open_questions: usize,
    pub requirements_total: usize,
    pub requirements_by_stage: Vec<(u32, usize)>,
    pub blocked_tasks: usize,
    /// Prognose für das Ende aller Aufgaben.
    pub finish: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Schedule {
    pub today: NaiveDate,
    pub tasks: Vec<TaskDates>,
    pub phases: Vec<PhaseDates>,
    pub stages: Vec<StageForecast>,
    pub facts: Facts,
}

impl Schedule {
    pub fn task(&self, id: &str) -> Option<&TaskDates> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn phase(&self, id: &str) -> Option<&PhaseDates> {
        self.phases.iter().find(|p| p.id == id)
    }

    pub fn stage(&self, id: u32) -> Option<&StageForecast> {
        self.stages.iter().find(|s| s.id == id)
    }
}

/// Höchstzahl eingeplanter Arbeitstage je Aufgabe, damit auch Extremwerte nie hängen.
const MAX_TASK_DAYS: usize = 366_000;

fn next_day(day: NaiveDate) -> Result<NaiveDate, RoadmapError> {
    day.checked_add_signed(Duration::days(1)).ok_or_else(|| {
        RoadmapError::Invalid("Der errechnete Termin liegt zu weit in der Zukunft".into())
    })
}

/// Rechnet die Termine der Roadmap aus.
pub fn schedule(roadmap: &Roadmap, today: NaiveDate) -> Result<Schedule, RoadmapError> {
    roadmap.validate()?;
    let cal = Calendar::new(roadmap);
    let hours_per_day =
        f64::from(roadmap.capacity.hours_per_week) / f64::from(roadmap.capacity.days_per_week);
    let factor = 1.0 + f64::from(roadmap.capacity.buffer);

    // Fortschritt arbeitet sich als „Uhr“ in Arbeitstagen und Stunden voran.
    let mut day = cal.next_workday(roadmap.start.max(today));
    let mut used = 0.0f64; // am aktuellen Tag schon verplante Stunden

    // Phasen, die erst nach dem Ende anderer Phasen beginnen dürfen.
    let mut phase_end: HashMap<String, NaiveDate> = HashMap::new();
    let mut tasks = Vec::new();

    for id in ordered_tasks(roadmap)? {
        let task = roadmap.task(&id).expect("aus der Roadmap");
        let hours = f64::from(task.estimate_hours) * factor;
        if task.status == TaskStatus::Done {
            let end = task.finished.or(task.started).unwrap_or(roadmap.start);
            let start = task.started.unwrap_or(end).min(end);
            tasks.push(TaskDates {
                id,
                start,
                end,
                hours: hours as f32,
            });
            continue;
        }
        // Aufgaben-Abhängigkeiten sind durch die Reihenfolge erfüllt; Phasen-
        // Abhängigkeiten verlangen den nächsten Arbeitstag nach deren Ende.
        let mut earliest = day;
        let phase = roadmap.phase(&task.phase).expect("geprüft");
        for dep in &phase.depends_on {
            if let Some(end) = phase_end.get(dep) {
                earliest = earliest.max(cal.next_workday(next_day(*end)?));
            }
        }
        if earliest > day {
            day = cal.next_workday(earliest);
            used = 0.0;
        }
        let start = if task.status == TaskStatus::InProgress {
            task.started.unwrap_or(day).min(day)
        } else {
            day
        };
        let mut left = hours;
        let mut steps = 0usize;
        loop {
            if steps >= MAX_TASK_DAYS {
                return Err(RoadmapError::Invalid(
                    "Der errechnete Termin liegt zu weit in der Zukunft".into(),
                ));
            }
            steps += 1;
            let free = hours_per_day - used;
            if left <= free + 1e-4 {
                used += left;
                break;
            }
            if free > 0.0 {
                left -= free;
            }
            let next = cal.next_workday(next_day(day)?);
            if next <= day {
                return Err(RoadmapError::Invalid(
                    "Der errechnete Termin liegt zu weit in der Zukunft".into(),
                ));
            }
            day = next;
            used = 0.0;
        }
        let end = day;
        if used >= hours_per_day - 1e-4
            && let Ok(next) = next_day(day)
        {
            day = cal.next_workday(next);
            used = 0.0;
        }
        let entry = phase_end.entry(task.phase.clone()).or_insert(end);
        *entry = (*entry).max(end);
        tasks.push(TaskDates {
            id,
            start,
            end,
            hours: hours as f32,
        });
    }

    let phases = phase_dates(roadmap, &tasks, today);
    let stages = stage_forecasts(roadmap, &phases, &cal);
    let facts = facts(roadmap, &tasks, &stages, &cal, today);
    Ok(Schedule {
        today,
        tasks,
        phases,
        stages,
        facts,
    })
}

/// Aufgaben in Bearbeitungsreihenfolge: Erledigtes zuerst (für die Daten),
/// begonnene Aufgaben vor neuen, sonst topologisch nach Phasen.
fn ordered_tasks(roadmap: &Roadmap) -> Result<Vec<String>, RoadmapError> {
    let phase_rank: HashMap<String, usize> = roadmap
        .phase_order()?
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let topo = roadmap.leaf_order()?;
    let topo_rank: HashMap<&str, usize> = topo
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut ids: Vec<String> = topo.clone();
    ids.sort_by_key(|id| {
        let t = roadmap.task(id).expect("vorhanden");
        let state = match t.status {
            TaskStatus::Done => 0,
            TaskStatus::InProgress => 1,
            TaskStatus::Open | TaskStatus::Blocked => 2,
        };
        (
            state,
            phase_rank.get(&t.phase).copied().unwrap_or(usize::MAX),
            topo_rank[id.as_str()],
        )
    });
    // Sortierung nach Phase darf keine Aufgaben-Abhängigkeit verletzen:
    // sonst bleibt die rein topologische Reihenfolge.
    let pos: HashMap<&str, usize> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let consistent = roadmap.leaves().all(|t| {
        roadmap
            .effective_deps(&t.id)
            .iter()
            .all(|d| pos[d.as_str()] < pos[t.id.as_str()])
    });
    Ok(if consistent { ids } else { topo })
}

fn phase_dates(roadmap: &Roadmap, tasks: &[TaskDates], today: NaiveDate) -> Vec<PhaseDates> {
    roadmap
        .phases
        .iter()
        .filter_map(|phase| {
            let own: Vec<(&TaskDates, &super::model::Task)> = tasks
                .iter()
                .filter_map(|d| {
                    let t = roadmap.task(&d.id)?;
                    (t.phase == phase.id).then_some((d, t))
                })
                .collect();
            let total: f32 = own.iter().map(|(_, t)| t.estimate_hours).sum();
            let done: f32 = own
                .iter()
                .filter(|(_, t)| t.status == TaskStatus::Done)
                .map(|(_, t)| t.estimate_hours)
                .sum();
            let all_done = !own.is_empty() && done >= total;
            let (from, to) = if phase.fixed || own.is_empty() {
                (phase.from?, phase.to?)
            } else {
                (
                    own.iter().map(|(d, _)| d.start).min()?,
                    own.iter().map(|(d, _)| d.end).max()?,
                )
            };
            let progress = if total > 0.0 {
                done / total
            } else if to < today {
                1.0
            } else {
                0.0
            };
            Some(PhaseDates {
                id: phase.id.clone(),
                from,
                to,
                progress,
                done: all_done || (own.is_empty() && to < today),
            })
        })
        .collect()
}

fn stage_forecasts(roadmap: &Roadmap, phases: &[PhaseDates], cal: &Calendar) -> Vec<StageForecast> {
    roadmap
        .stages
        .iter()
        .map(|stage| {
            // Begleitphasen laufen nach dem Go-Live und zählen nicht zur Prognose.
            let forecast = roadmap
                .phases
                .iter()
                .filter(|p| p.stage == Some(stage.id) && p.kind != super::model::PhaseKind::Support)
                .filter_map(|p| phases.iter().find(|d| d.id == p.id))
                .map(|d| d.to)
                .max();
            let slack_days = match (stage.date, forecast) {
                (Some(target), Some(fc)) if fc < target => {
                    Some(cal.workdays(fc + Duration::days(1), target - Duration::days(1)))
                }
                (Some(target), Some(fc)) => Some(-cal.workdays(target, fc)),
                _ => None,
            };
            let health = match slack_days {
                None => Health::Open,
                Some(s) if s < 0 => Health::Late,
                Some(s) if s < 3 => Health::Tight,
                Some(_) => Health::OnTrack,
            };
            StageForecast {
                id: stage.id,
                short: stage.short.clone(),
                target: stage.date,
                forecast,
                slack_days,
                health,
            }
        })
        .collect()
}

fn facts(
    roadmap: &Roadmap,
    tasks: &[TaskDates],
    stages: &[StageForecast],
    cal: &Calendar,
    today: NaiveDate,
) -> Facts {
    let done = |s: TaskStatus| s == TaskStatus::Done;
    let hours_done: f32 = roadmap
        .leaves()
        .filter(|t| done(t.status))
        .map(|t| t.estimate_hours)
        .sum();
    let hours_total: f32 = roadmap.leaves().map(|t| t.estimate_hours).sum();
    let next_stage = stages
        .iter()
        .filter_map(|s| s.forecast.or(s.target))
        .find(|d| *d >= today);
    let weeks_to_next_stage =
        next_stage.map(|d| cal.workdays(today, d) as f32 / roadmap.capacity.days_per_week as f32);
    let mut by_stage: Vec<(u32, usize)> = roadmap
        .stages
        .iter()
        .map(|s| {
            let n = roadmap
                .requirements
                .iter()
                .flat_map(|g| &g.items)
                .filter(|r| r.placement == Placement::Stage(s.id))
                .count();
            (s.id, n)
        })
        .collect();
    by_stage.sort();
    Facts {
        progress: if hours_total > 0.0 {
            hours_done / hours_total
        } else {
            0.0
        },
        hours_done,
        hours_left: hours_total - hours_done,
        tasks_done: roadmap.leaves().filter(|t| done(t.status)).count(),
        tasks_total: roadmap.leaves().count(),
        weeks_to_next_stage,
        open_questions: roadmap
            .decisions
            .iter()
            .filter(|d| d.answer.is_none())
            .count(),
        requirements_total: roadmap.requirements.iter().map(|g| g.items.len()).sum(),
        requirements_by_stage: by_stage,
        blocked_tasks: roadmap
            .leaves()
            .filter(|t| t.status == TaskStatus::Blocked)
            .count(),
        finish: tasks.iter().map(|t| t.end).max(),
    }
}

/// Überträgt die gerechneten Termine in die Roadmap: Phasen ohne feste
/// Termine bekommen `from`/`to`, Meilensteine mit Phase deren Enddatum.
/// Liefert die Änderungen als lesbare Zeilen (leer, wenn alles gleich blieb).
pub fn apply(roadmap: &mut Roadmap, plan: &Schedule) -> Vec<String> {
    let mut changes = Vec::new();
    for phase in roadmap.phases.iter_mut().filter(|p| !p.fixed) {
        let Some(dates) = plan.phase(&phase.id) else {
            continue;
        };
        if let Some(old) = phase.to
            && old != dates.to
        {
            let shift = (dates.to - old).num_days();
            changes.push(format!(
                "{}: Ende {} von {} auf {}",
                phase.name,
                if shift > 0 {
                    "verschoben"
                } else {
                    "vorgezogen"
                },
                old.format("%d.%m.%Y"),
                dates.to.format("%d.%m.%Y")
            ));
        }
        phase.from = Some(dates.from);
        phase.to = Some(dates.to);
    }
    for gate in roadmap.milestones.iter_mut() {
        if let Some(phase) = &gate.phase
            && let Some(dates) = plan.phase(phase)
        {
            gate.date = dates.to;
        }
    }
    roadmap.milestones.sort_by_key(|g| g.date);
    if !changes.is_empty() {
        let text = format!("Termine nachgezogen: {}", changes.join("; "));
        roadmap.log(plan.today, text);
    }
    changes
}
