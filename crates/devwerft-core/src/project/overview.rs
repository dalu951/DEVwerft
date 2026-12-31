//! Startseite eines Projekts (ADR-0016): was lokal ohne Netz feststellbar ist.
//! Git-Stand, Roadmap-Fortschritt und Pflege-Hinweise. Offene PRs und CI-Status
//! kommen getrennt vom Git-Dienst, damit die Seite sofort steht.

use std::path::Path;

use chrono::NaiveDate;
use serde::Serialize;

use crate::care::{RELEASE_AFTER_COMMITS, latest_release_tag, plan_release};
use crate::git::{CommitInfo, Repo};
use crate::roadmap::{
    Goal, NextTask, Severity, StageForecast, check, has_draft, next_tasks, schedule, store,
};

/// Ab so vielen Tagen ohne Commit gilt ein Branch als liegen geblieben.
pub const STALE_BRANCH_DAYS: u32 = 90;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Overview {
    pub git: Option<GitSummary>,
    pub roadmap: Option<RoadmapSummary>,
    pub hints: Vec<Hint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitSummary {
    pub branch: Option<String>,
    pub default_branch: Option<String>,
    /// Geänderte Dateien (bereitgestellt oder nicht).
    pub changes: usize,
    pub ahead: usize,
    pub behind: usize,
    pub has_remote: bool,
    pub last_commit: Option<CommitInfo>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RoadmapSummary {
    pub title: String,
    /// Fortschritt nach geschätzten Stunden, 0 bis 1.
    pub progress: f32,
    pub tasks_done: usize,
    pub tasks_total: usize,
    pub in_progress: usize,
    pub blocked: usize,
    pub open_questions: usize,
    pub finish: Option<NaiveDate>,
    /// Nächstes Ziel mit Termin ab heute, sonst das Hauptziel.
    pub next_goal: Option<Goal>,
    /// Nächste Stufe, die noch nicht erreicht ist, mit Prognose.
    pub next_stage: Option<StageForecast>,
    pub next_tasks: Vec<NextTask>,
    /// Ein Planungsentwurf wartet auf Übernahme.
    pub draft_pending: bool,
}

/// Wohin ein Hinweis führt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HintArea {
    Git,
    Roadmap,
    Branches,
    Releases,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hint {
    pub area: HintArea,
    pub severity: Severity,
    pub text: String,
}

/// Stellt die Startseite eines Projekts zusammen. Fehlt Git oder die Roadmap,
/// bleibt der jeweilige Teil leer; es gibt keinen Fehler.
pub fn overview(path: &Path, today: NaiveDate, now: i64) -> Overview {
    let repo = Repo::open(path).ok();
    let git = repo.as_ref().and_then(git_summary);
    let roadmap = roadmap_summary(path, today);
    let mut hints = Vec::new();
    if let (Some(repo), Some(git)) = (repo.as_ref(), git.as_ref()) {
        hints.extend(git_hints(repo, git, now));
    }
    if let Some(summary) = &roadmap {
        hints.extend(roadmap_hints(path, summary, today));
    }
    hints.sort_by_key(|h| std::cmp::Reverse(h.severity));
    Overview {
        git,
        roadmap,
        hints,
    }
}

fn git_summary(repo: &Repo) -> Option<GitSummary> {
    let info = repo.info().ok()?;
    let changes = repo.status().map(|c| c.len()).unwrap_or_default();
    let branches = repo.branches().unwrap_or_default();
    let head = branches.iter().find(|b| b.is_head);
    Some(GitSummary {
        branch: info.head_branch,
        default_branch: repo.default_branch(),
        changes,
        ahead: head.map_or(0, |b| b.ahead),
        behind: head.map_or(0, |b| b.behind),
        has_remote: repo.remote_url("origin").is_some(),
        last_commit: repo.log(1).ok().and_then(|mut l| l.pop()),
    })
}

fn git_hints(repo: &Repo, git: &GitSummary, now: i64) -> Vec<Hint> {
    let mut hints = Vec::new();
    if git.behind > 0 {
        hints.push(Hint {
            area: HintArea::Git,
            severity: Severity::Warning,
            text: format!(
                "{} ist {} Commit(s) hinter dem Dienst. Vor neuer Arbeit holen.",
                git.branch.as_deref().unwrap_or("Der Branch"),
                git.behind
            ),
        });
    }
    if git.ahead > 0 {
        hints.push(Hint {
            area: HintArea::Git,
            severity: Severity::Info,
            text: format!("{} Commit(s) sind noch nicht übertragen.", git.ahead),
        });
    }
    if !git.has_remote && git.last_commit.is_some() {
        hints.push(Hint {
            area: HintArea::Git,
            severity: Severity::Info,
            text: "Das Projekt liegt nur lokal. Ein Git-Dienst sichert es zusätzlich.".into(),
        });
    }
    if let Some(base) = &git.default_branch
        && let Ok(stale) = repo.cleanup_candidates(base, STALE_BRANCH_DAYS, now)
        && !stale.is_empty()
    {
        hints.push(Hint {
            area: HintArea::Branches,
            severity: Severity::Info,
            text: format!(
                "{} Branch(es) sind zusammengeführt oder liegen seit {STALE_BRANCH_DAYS} Tagen still.",
                stale.len()
            ),
        });
    }
    if let Some(text) = release_hint(repo) {
        hints.push(Hint {
            area: HintArea::Releases,
            severity: Severity::Info,
            text,
        });
    }
    hints
}

/// Wartet eine vorbereitete Version, oder lohnt sich eine neue? Ohne Tag kein
/// Hinweis: nicht jedes Projekt veröffentlicht Versionen.
fn release_hint(repo: &Repo) -> Option<String> {
    let tag = latest_release_tag(repo).ok()??;
    let commit = repo
        .tags()
        .ok()?
        .into_iter()
        .find(|t| t.name == tag)?
        .commit;
    let count = repo.messages_since(Some(&commit)).ok()?.len();
    if count == 0 {
        return None;
    }
    // Das Datum spielt hier keine Rolle.
    if let Some(plan) = plan_release(repo, "").ok().filter(|p| p.prepared.is_some()) {
        return Some(format!(
            "{} ist vorbereitet, aber noch nicht veröffentlicht.",
            plan.tag
        ));
    }
    (count >= RELEASE_AFTER_COMMITS)
        .then(|| format!("{count} Commits seit dem letzten Release. Zeit für eine neue Version?"))
}

fn roadmap_summary(path: &Path, today: NaiveDate) -> Option<RoadmapSummary> {
    let roadmap = store::load(path).ok()??;
    let plan = schedule(&roadmap, today).ok();
    let leaves: Vec<_> = roadmap.leaves().collect();
    let count = |status| leaves.iter().filter(|t| t.status == status).count();
    use crate::roadmap::TaskStatus;
    let next_goal = roadmap
        .goals
        .iter()
        .filter(|g| g.date.is_some_and(|d| d >= today))
        .min_by_key(|g| g.date)
        .or_else(|| roadmap.goals.iter().find(|g| g.primary))
        .cloned();
    let next_stage = plan.as_ref().and_then(|p| {
        p.stages
            .iter()
            .find(|s| s.forecast.is_none_or(|f| f >= today))
            .cloned()
    });
    let (progress, open_questions, finish) = match &plan {
        Some(p) => (p.facts.progress, p.facts.open_questions, p.facts.finish),
        None => (
            0.0,
            roadmap
                .decisions
                .iter()
                .filter(|d| d.answer.is_none())
                .count(),
            None,
        ),
    };
    Some(RoadmapSummary {
        title: roadmap.meta.title.clone(),
        progress,
        tasks_done: count(TaskStatus::Done),
        tasks_total: leaves.len(),
        in_progress: count(TaskStatus::InProgress),
        blocked: count(TaskStatus::Blocked),
        open_questions,
        finish,
        next_goal,
        next_stage,
        next_tasks: next_tasks(&roadmap, 3),
        draft_pending: has_draft(path),
    })
}

fn roadmap_hints(path: &Path, summary: &RoadmapSummary, today: NaiveDate) -> Vec<Hint> {
    let mut hints = Vec::new();
    if summary.draft_pending {
        hints.push(Hint {
            area: HintArea::Roadmap,
            severity: Severity::Warning,
            text: "Ein Planungsentwurf wartet darauf, übernommen zu werden.".into(),
        });
    }
    // Die Selbstkontrolle der Roadmap: nur Warnungen und Kritisches, damit die
    // Startseite ruhig bleibt.
    if let Ok(Some(roadmap)) = store::load(path)
        && let Ok(plan) = schedule(&roadmap, today)
    {
        hints.extend(
            check(&roadmap, &plan, today)
                .into_iter()
                .filter(|f| f.severity != Severity::Info)
                .take(5)
                .map(|f| Hint {
                    area: HintArea::Roadmap,
                    severity: f.severity,
                    text: f.text,
                }),
        );
    }
    hints
}
