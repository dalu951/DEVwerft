//! Mitlaufen: Fortschritt aus Git und Pull Requests übernehmen und den Plan
//! selbst prüfen.
//!
//! Zuordnung nach ADR-0013:
//! - Commit-Zeile `Roadmap-Task: <id>` (mehrere IDs durch Komma getrennt),
//! - Branch `roadmap/<id>-…`,
//! - PR-Titel mit `[<id>]` oder Head-Branch `roadmap/<id>-…`.
//!
//! Eine Aufgabe gilt als erledigt, sobald ein Commit mit ihrer Zeile im
//! Hauptbranch liegt und kein offener PR mehr für sie existiert. Offene PRs,
//! Branches und Commits außerhalb des Hauptbranchs bedeuten „in Arbeit“.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use chrono::{DateTime, NaiveDate};
use git2::{BranchType, Repository, Sort};
use serde::{Deserialize, Serialize};

use super::RoadmapError;
use super::model::{Evidence, EvidenceKind, Roadmap, TaskStatus};
use super::schedule::{Health, Schedule};

pub const TRAILER: &str = "Roadmap-Task:";
/// Der Commit nimmt diese Aufgaben zurück (ADR-0069). Was davor für sie
/// geschah, zählt nicht mehr als erledigt.
pub const REOPENED: &str = "Roadmap-Reopened:";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskCommit {
    pub sha: String,
    pub date: NaiveDate,
    pub tasks: Vec<String>,
    /// Liegt im Hauptbranch.
    pub on_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenPr {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head: String,
}

/// Alles, was im Repository auf Arbeit an Aufgaben hinweist.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    pub commits: Vec<TaskCommit>,
    pub branches: Vec<String>,
    pub open_prs: Vec<OpenPr>,
}

/// Liest die Aufgaben-IDs aus einer Commit-Nachricht.
pub fn task_ids(message: &str) -> Vec<String> {
    trailer_ids(message, TRAILER)
}

fn trailer_ids(message: &str, trailer: &str) -> Vec<String> {
    let mut ids = BTreeSet::new();
    for line in message.lines() {
        let line = line.trim();
        let Some(rest) = line
            .get(..trailer.len())
            .filter(|head| head.eq_ignore_ascii_case(trailer))
            .map(|_| &line[trailer.len()..])
        else {
            continue;
        };
        for id in rest.split([',', ' ']) {
            let id = id.trim();
            if !id.is_empty() {
                ids.insert(id.to_string());
            }
        }
    }
    ids.into_iter().collect()
}

/// Ordnet einen Branch-Namen einer Aufgabe zu (`roadmap/<id>` oder `roadmap/<id>-…`).
pub fn task_for_branch<'a>(roadmap: &'a Roadmap, branch: &str) -> Option<&'a str> {
    let rest = branch.strip_prefix("roadmap/")?.to_lowercase();
    roadmap
        .tasks
        .iter()
        .map(|t| t.id.as_str())
        .filter(|id| {
            let id = id.to_lowercase();
            rest == id || rest.starts_with(&format!("{id}-"))
        })
        // Bei „t1“ und „t1-a“ gewinnt die längere ID.
        .max_by_key(|id| id.len())
}

fn tasks_for_pr<'a>(roadmap: &'a Roadmap, pr: &OpenPr) -> Vec<&'a str> {
    let mut ids: Vec<&str> = roadmap
        .tasks
        .iter()
        .map(|t| t.id.as_str())
        .filter(|id| pr.title.contains(&format!("[{id}]")))
        .collect();
    if let Some(id) = task_for_branch(roadmap, &pr.head)
        && !ids.contains(&id)
    {
        ids.push(id);
    }
    ids
}

/// Sammelt Commits mit Aufgaben-Zeile und `roadmap/`-Branches aus dem lokalen
/// Repository. `limit` begrenzt die durchsuchten Commits je Branch.
pub fn collect(repo: &Path, default_branch: &str, limit: usize) -> Result<Activity, RoadmapError> {
    let git = |e: git2::Error| RoadmapError::Io(e.message().to_string());
    let repo = Repository::open(repo).map_err(git)?;
    let mut activity = Activity::default();
    let mut seen: HashSet<String> = HashSet::new();

    let mut heads: Vec<(String, git2::Oid, bool)> = Vec::new();
    for entry in repo.branches(Some(BranchType::Local)).map_err(git)? {
        let (branch, _) = entry.map_err(git)?;
        let Some(name) = branch.name().map_err(git)?.map(str::to_string) else {
            continue;
        };
        let Some(oid) = branch.get().target() else {
            continue;
        };
        if name.starts_with("roadmap/") {
            activity.branches.push(name.clone());
        }
        heads.push((name.clone(), oid, name == default_branch));
    }
    // Hauptbranch zuerst, damit `on_default` stimmt.
    heads.sort_by_key(|(_, _, main)| !main);

    for (_, oid, on_default) in heads {
        let mut walk = repo.revwalk().map_err(git)?;
        walk.push(oid).map_err(git)?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)
            .map_err(git)?;
        // Neueste zuerst: Was ein späterer Commit zurücknahm, ist hier bekannt.
        let mut reopened: HashSet<String> = HashSet::new();
        for id in walk.take(limit) {
            let id = id.map_err(git)?;
            let sha = id.to_string();
            if !seen.insert(sha.clone()) {
                continue;
            }
            let commit = repo.find_commit(id).map_err(git)?;
            let message = commit.message().unwrap_or_default();
            let mut tasks = task_ids(message);
            tasks.retain(|id| !reopened.contains(&id.to_lowercase()));
            reopened.extend(
                trailer_ids(message, REOPENED)
                    .iter()
                    .map(|id| id.to_lowercase()),
            );
            if tasks.is_empty() {
                continue;
            }
            let date = DateTime::from_timestamp(commit.time().seconds(), 0)
                .map(|t| t.date_naive())
                .unwrap_or_default();
            activity.commits.push(TaskCommit {
                sha,
                date,
                tasks,
                on_default,
            });
        }
    }
    activity.branches.sort();
    Ok(activity)
}

/// Übernimmt den Fortschritt aus der Aktivität in die Roadmap.
/// Liefert die Änderungen als lesbare Zeilen.
pub fn sync(roadmap: &mut Roadmap, activity: &Activity, today: NaiveDate) -> Vec<String> {
    let mut changes = Vec::new();
    let open_prs: Vec<(&OpenPr, Vec<String>)> = activity
        .open_prs
        .iter()
        .map(|pr| {
            let ids = tasks_for_pr(roadmap, pr)
                .into_iter()
                .map(str::to_string)
                .collect();
            (pr, ids)
        })
        .collect();
    let branch_tasks: Vec<(String, String)> = activity
        .branches
        .iter()
        .filter_map(|b| task_for_branch(roadmap, b).map(|id| (id.to_string(), b.clone())))
        .collect();

    let containers: HashSet<String> = roadmap
        .tasks
        .iter()
        .filter(|t| roadmap.is_container(&t.id))
        .map(|t| t.id.clone())
        .collect();
    for task in roadmap.tasks.iter_mut() {
        if task.status == TaskStatus::Done || containers.contains(&task.id) {
            continue;
        }
        let commits: Vec<&TaskCommit> = activity
            .commits
            .iter()
            .filter(|c| c.tasks.iter().any(|id| id.eq_ignore_ascii_case(&task.id)))
            .collect();
        let prs: Vec<&OpenPr> = open_prs
            .iter()
            .filter(|(_, ids)| ids.contains(&task.id))
            .map(|(pr, _)| *pr)
            .collect();
        let branch = branch_tasks
            .iter()
            .find(|(id, _)| id == &task.id)
            .map(|(_, b)| b.clone());

        for c in &commits {
            let ev = Evidence {
                kind: EvidenceKind::Commit,
                reference: c.sha.clone(),
                note: String::new(),
            };
            if !task.evidence.contains(&ev) {
                task.evidence.push(ev);
            }
        }
        for pr in &prs {
            let ev = Evidence {
                kind: EvidenceKind::PullRequest,
                reference: pr.url.clone(),
                note: format!("#{} {}", pr.number, pr.title),
            };
            if !task.evidence.contains(&ev) {
                task.evidence.push(ev);
            }
            if task.branch.is_none() {
                task.branch = Some(pr.head.clone());
            }
        }
        if task.branch.is_none() {
            task.branch = branch.clone();
        }

        let first = commits.iter().map(|c| c.date).min();
        let merged = commits
            .iter()
            .filter(|c| c.on_default)
            .map(|c| c.date)
            .max();
        if let Some(done_on) = merged
            && prs.is_empty()
        {
            task.status = TaskStatus::Done;
            task.blocked_reason = None;
            task.started = task.started.or(first).or(Some(done_on));
            task.finished = Some(done_on);
            changes.push(format!("{} erledigt ({})", task.id, task.title));
        } else if task.status == TaskStatus::Open
            && (!commits.is_empty() || !prs.is_empty() || branch.is_some())
        {
            task.status = TaskStatus::InProgress;
            task.started = task.started.or(first).or(Some(today));
            changes.push(format!("{} in Arbeit ({})", task.id, task.title));
        }
    }
    if !changes.is_empty() {
        let text = format!("Abgleich mit Git: {}", changes.join("; "));
        roadmap.log(today, text);
    }
    changes
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

/// Ein Befund der Selbstkontrolle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    pub severity: Severity,
    pub text: String,
    /// Betroffene Aufgabe, Phase oder Stufe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

/// Prüft den Plan gegen die Wirklichkeit: Verzug, stockende und blockierte
/// Aufgaben, überfällige Fragen, Erledigtes ohne Beleg, Phasen ohne Aufgaben.
pub fn check(roadmap: &Roadmap, plan: &Schedule, today: NaiveDate) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut push = |severity, text: String, subject: Option<String>| {
        out.push(Finding {
            severity,
            text,
            subject,
        })
    };
    for s in &plan.stages {
        match (s.health, s.slack_days, s.target) {
            (Health::Late, Some(days), Some(target)) => push(
                Severity::Critical,
                format!(
                    "{} wird nach heutigem Stand {} Arbeitstage nach dem Ziel {} fertig",
                    s.short,
                    -days,
                    target.format("%d.%m.%Y")
                ),
                Some(s.short.clone()),
            ),
            (Health::Tight, Some(days), _) => push(
                Severity::Warning,
                format!(
                    "{} hat nur noch {days} {} Reserve",
                    s.short,
                    if days == 1 {
                        "Arbeitstag"
                    } else {
                        "Arbeitstage"
                    }
                ),
                Some(s.short.clone()),
            ),
            _ => {}
        }
    }
    if let Some(deadline) = roadmap.deadline
        && let Some(finish) = plan.facts.finish
        && finish > deadline
    {
        push(
            Severity::Critical,
            format!(
                "Alle Aufgaben sind erst am {} erledigt, das Enddatum ist der {}",
                finish.format("%d.%m.%Y"),
                deadline.format("%d.%m.%Y")
            ),
            None,
        );
    }
    for t in roadmap.leaves() {
        match t.status {
            TaskStatus::Blocked => push(
                Severity::Warning,
                format!(
                    "{} ist blockiert: {}",
                    t.title,
                    t.blocked_reason.as_deref().unwrap_or("ohne Grund")
                ),
                Some(t.id.clone()),
            ),
            TaskStatus::InProgress => {
                // Doppelte geplante Dauer plus zwei Tage gilt als „stockt“.
                let days_per_hour =
                    roadmap.capacity.days_per_week as f32 / roadmap.capacity.hours_per_week;
                let planned = (t.estimate_hours * (1.0 + roadmap.capacity.buffer) * days_per_hour)
                    .ceil() as i64;
                if let Some(started) = t.started
                    && (today - started).num_days() > planned * 2 + 2
                {
                    push(
                        Severity::Warning,
                        format!(
                            "{} läuft seit {} Tagen, geplant waren etwa {planned}",
                            t.title,
                            (today - started).num_days()
                        ),
                        Some(t.id.clone()),
                    );
                }
            }
            TaskStatus::Done if t.evidence.is_empty() => push(
                Severity::Info,
                format!("{} ist erledigt, aber ohne Beleg", t.title),
                Some(t.id.clone()),
            ),
            _ => {}
        }
    }
    for d in &roadmap.decisions {
        if d.answer.is_none()
            && let Some(due) = d.due
            && due < today
        {
            push(
                Severity::Warning,
                format!(
                    "Offene Frage seit {} überfällig: {}",
                    due.format("%d.%m.%Y"),
                    d.question
                ),
                None,
            );
        }
    }
    for p in &roadmap.phases {
        if !p.fixed && !roadmap.tasks.iter().any(|t| t.phase == p.id) && p.to.is_none() {
            push(
                Severity::Info,
                format!("Phase „{}“ hat noch keine Aufgaben", p.name),
                Some(p.id.clone()),
            );
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.severity as u8));
    out
}
