//! Führt einen Vergleich durch: für jede Aufgabe und jeden Durchgang kommen
//! alle Teilnehmer nacheinander dran, damit auch ein abgebrochener Vergleich
//! faire Zwischenstände liefert.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use serde::Serialize;

use super::agent::{AgentRun, Assignment, EvalAgent};
use super::grade::{TestRunner, grade, score_rubric};
use super::tasks::task;
use super::workspace::Workspace;
use super::{EvalError, EvalPlan, EvalReport, RunResult, TaskId};

/// Fortschritt für die Oberfläche.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum EvalEvent {
    RunStarted {
        contender: usize,
        task: TaskId,
        attempt: u8,
        /// Laufende Nummer ab 1 und Gesamtzahl der Durchgänge.
        index: u32,
        total: u32,
    },
    Activity {
        detail: String,
    },
    RunFinished {
        result: RunResult,
    },
    /// Der Vergleich ist fertig und gespeichert.
    Done {
        report: EvalReport,
    },
    Failed {
        message: String,
    },
}

/// Führt `plan` aus. Übungsprojekte entstehen unter `scratch` und werden
/// nach der Bewertung gelöscht. `report` bringt Kennung und Zeit mit und
/// bekommt die Ergebnisse.
pub fn run(
    plan: &EvalPlan,
    mut report: EvalReport,
    agent: &dyn EvalAgent,
    tests: &dyn TestRunner,
    scratch: &Path,
    cancel: &AtomicBool,
    on_event: &mut dyn FnMut(EvalEvent),
) -> Result<EvalReport, EvalError> {
    plan.validate()?;
    let total = plan.total_runs();
    let mut index = 0;
    'all: for task_id in &plan.tasks {
        let task = task(*task_id);
        for attempt in 1..=plan.attempts {
            for (c, contender) in plan.contenders.iter().enumerate() {
                if cancel.load(Ordering::Relaxed) {
                    report.cancelled = true;
                    break 'all;
                }
                index += 1;
                on_event(EvalEvent::RunStarted {
                    contender: c,
                    task: *task_id,
                    attempt,
                    index,
                    total,
                });
                let dir = scratch.join(format!("{}-{}-{c}-{attempt}", report.id, task_id.slug()));
                let _ = std::fs::remove_dir_all(&dir);
                let ws = Workspace::create(&dir, task)?;
                let started = Instant::now();
                let outcome = agent
                    .prepare(contender, ws.root())
                    .and_then(|()| {
                        ws.commit_all("Agent eingerichtet")
                            .map_err(|e| e.to_string())
                    })
                    .and_then(|()| {
                        let first = agent.run(
                            &Assignment {
                                index: c,
                                contender,
                                workdir: ws.root(),
                                prompt: task.prompt,
                                read_only: task.read_only,
                            },
                            cancel,
                            &mut |detail| {
                                on_event(EvalEvent::Activity {
                                    detail: detail.to_string(),
                                })
                            },
                        )?;
                        if let Some(second_prompt) = task.handoff_prompt {
                            if cancel.load(Ordering::Relaxed) {
                                return Ok(first);
                            }
                            let second = agent.run(
                                &Assignment {
                                    index: c,
                                    contender,
                                    workdir: ws.root(),
                                    prompt: second_prompt,
                                    read_only: false,
                                },
                                cancel,
                                &mut |detail| {
                                    on_event(EvalEvent::Activity {
                                        detail: detail.to_string(),
                                    })
                                },
                            )?;
                            Ok(merge_runs(first, second))
                        } else {
                            Ok(first)
                        }
                    });
                let duration_ms = started.elapsed().as_millis() as u64;
                if cancel.load(Ordering::Relaxed) {
                    ws.remove();
                    report.cancelled = true;
                    break 'all;
                }
                let result = match outcome {
                    Ok(reply) => judge(c, *task_id, attempt, &ws, &reply, tests, duration_ms),
                    Err(problem) => RunResult {
                        contender: c,
                        task: *task_id,
                        attempt,
                        passed: false,
                        problems: vec![problem],
                        duration_ms,
                        cost_usd: None,
                        steps: 0,
                        failed_steps: 0,
                        rubric: None,
                    },
                };
                ws.remove();
                on_event(EvalEvent::RunFinished {
                    result: result.clone(),
                });
                report.results.push(result);
            }
        }
    }
    report.summarize();
    Ok(report)
}

fn merge_runs(first: AgentRun, second: AgentRun) -> AgentRun {
    let cost_usd = match (first.cost_usd, second.cost_usd) {
        (Some(a), Some(b)) => Some(a + b),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    AgentRun {
        success: first.success && second.success,
        reply: format!("{}\n---\n{}", first.reply, second.reply),
        cost_usd,
        steps: first.steps + second.steps,
        failed_steps: first.failed_steps + second.failed_steps,
    }
}

fn judge(
    contender: usize,
    task: TaskId,
    attempt: u8,
    ws: &Workspace,
    reply: &AgentRun,
    tests: &dyn TestRunner,
    duration_ms: u64,
) -> RunResult {
    let (problems, rubric) = match ws.changes() {
        Ok(changes) => {
            let problems = grade(task, ws, &changes, reply, tests);
            let rubric = score_rubric(task, &changes, reply, &problems);
            (problems, Some(rubric))
        }
        Err(err) => (vec![err.to_string()], None),
    };
    RunResult {
        contender,
        task,
        attempt,
        passed: problems.is_empty(),
        problems,
        duration_ms,
        cost_usd: reply.cost_usd,
        steps: reply.steps,
        failed_steps: reply.failed_steps,
        rubric,
    }
}
