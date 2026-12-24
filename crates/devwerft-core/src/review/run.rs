//! Der Ablauf einer Prüfung (ADR-0087): jede Portion einzeln, danach
//! zusammenführen. Prüfen zwei Agenten, sehen sie einander erst, wenn beide
//! fertig sind, und jeder nimmt genau einmal Stellung.

use std::collections::BTreeSet;

use serde::Serialize;

use super::report::{ParsedReply, merge_prompt, parse_reply, part_prompt};
use super::split::push_skip;
use super::{Finding, Plan, Review, ReviewError, Reviewer, Severity, SkipReason, Verdict, compare};
use crate::flow::{Agent, AgentStep, FlowError, Phase};
use crate::foreign::{Source, clean_line};
use crate::forge::PullRequest;
use crate::harness::HarnessKind;

/// Nach so vielen gescheiterten Portionen hintereinander hört ein Agent auf.
const MAX_FAILURES: usize = 2;

/// Ein Agent, der mitprüft.
pub struct Seat<'a> {
    pub harness: HarnessKind,
    pub agent: &'a mut dyn Agent,
}

/// Was gerade geschieht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "kebab-case")]
pub enum Progress {
    Part {
        harness: HarnessKind,
        part: usize,
        of: usize,
    },
    /// Führt die Portionen zusammen.
    Merge {
        harness: HarnessKind,
    },
    /// Nimmt zu den Befunden des anderen Stellung.
    Compare {
        harness: HarnessKind,
    },
    Tool {
        tool: String,
        detail: String,
    },
}

/// Was ein Agent bisher beigetragen hat.
struct Lane {
    harness: HarnessKind,
    verdict: Option<Verdict>,
    findings: Vec<Finding>,
    replies: Vec<ParsedReply>,
    missed: BTreeSet<usize>,
    error: Option<String>,
    /// Hat ganz aufgehört und wird nichts mehr gefragt.
    stopped: bool,
}

/// Ein Lauf ohne Gedächtnis: Jede Portion steht für sich, sonst wüchse die
/// Unterhaltung mit dem ganzen Diff.
fn ask(
    seat: &mut Seat<'_>,
    prompt: String,
    progress: &mut dyn FnMut(Progress),
) -> Result<Result<String, String>, FlowError> {
    seat.agent.forget();
    let step = AgentStep {
        phase: Phase::Review,
        prompt,
        read_only: true,
    };
    let reply = seat.agent.run(&step, &mut |tool, detail| {
        progress(Progress::Tool {
            tool: tool.into(),
            detail: detail.into(),
        });
    })?;
    Ok(if reply.success {
        Ok(reply.summary)
    } else if reply.summary.trim().is_empty() {
        Err("Der Agent hat das Review abgebrochen.".into())
    } else {
        Err(reply.summary)
    })
}

/// Für Schritte, auf die das Ergebnis verzichten kann.
fn ask_extra(
    seat: &mut Seat<'_>,
    prompt: String,
    progress: &mut dyn FnMut(Progress),
) -> Result<Option<String>, ReviewError> {
    match ask(seat, prompt, progress) {
        Ok(reply) => Ok(reply.ok()),
        Err(FlowError::Cancelled) => Err(ReviewError::Cancelled),
        Err(_) => Ok(None),
    }
}

fn check_parts(
    seat: &mut Seat<'_>,
    pr: &PullRequest,
    plan: &Plan,
    progress: &mut dyn FnMut(Progress),
) -> Result<Lane, ReviewError> {
    let mut lane = Lane {
        harness: seat.harness,
        verdict: None,
        findings: Vec::new(),
        replies: Vec::new(),
        missed: BTreeSet::new(),
        error: None,
        stopped: false,
    };
    let of = plan.parts.len();
    let mut failures = 0;
    for i in 0..of {
        progress(Progress::Part {
            harness: seat.harness,
            part: i + 1,
            of,
        });
        match ask(seat, part_prompt(pr, plan, i), progress) {
            Ok(Ok(reply)) => {
                failures = 0;
                let mut parsed = parse_reply(&reply);
                lane.verdict = lane.verdict.max(Some(parsed.verdict));
                lane.findings.append(&mut parsed.findings);
                lane.replies.push(parsed);
            }
            Ok(Err(message)) => {
                failures += 1;
                lane.missed.insert(i);
                lane.error = Some(message);
                if failures == MAX_FAILURES {
                    lane.missed.extend(i..of);
                    lane.stopped = true;
                    break;
                }
            }
            Err(FlowError::Cancelled) => return Err(ReviewError::Cancelled),
            // Budget, Nutzungsgrenze und Ähnliches träfen auch den Rest.
            Err(err) => {
                lane.missed.extend(i..of);
                lane.error = Some(err.to_string());
                lane.stopped = true;
                break;
            }
        }
    }
    Ok(lane)
}

/// Prüft die Portionen mit einem oder zwei Agenten. Bricht einer mittendrin ab,
/// bleibt erhalten, was schon geprüft ist, und der Rest steht als Lücke dabei.
pub fn review(
    seats: &mut [Seat<'_>],
    pr: &PullRequest,
    plan: &Plan,
    now: i64,
    progress: &mut dyn FnMut(Progress),
) -> Result<Review, ReviewError> {
    let harness = seats
        .first()
        .map(|s| s.harness)
        .ok_or_else(|| ReviewError::Agent("Es ist kein Agent zum Prüfen ausgewählt.".into()))?;
    let mut review = Review {
        number: pr.number,
        title: pr.title.clone(),
        head_sha: plan.head_sha.clone(),
        harness,
        verdict: Verdict::Approve,
        summary: String::new(),
        findings: Vec::new(),
        reviewed_at: now,
        posted: false,
        truncated: false,
        hidden: plan.hidden.clone(),
        files: plan.files.clone(),
        skipped: plan.skipped.clone(),
        parts: plan.parts.len(),
        reviewers: Vec::new(),
    };
    for text in [&pr.title, &pr.head, &pr.base, &pr.author] {
        clean_line(Source::PullRequest, text).collect(&mut review.hidden);
    }
    if plan.parts.is_empty() {
        review.summary = if plan.skipped.is_empty() {
            "Der Pull Request enthält keine Änderungen gegenüber dem Ziel-Branch.".into()
        } else {
            review.verdict = Verdict::Comment;
            "Der Pull Request ändert nur Dateien, die kein Agent prüft.".into()
        };
        return Ok(review);
    }

    let mut lanes = Vec::new();
    for seat in seats.iter_mut() {
        lanes.push(check_parts(seat, pr, plan, progress)?);
    }
    if lanes.iter().all(|l| l.replies.is_empty()) {
        let message = lanes.into_iter().find_map(|l| l.error);
        return Err(ReviewError::Agent(message.unwrap_or_default()));
    }
    let two = lanes.len() > 1;
    if two {
        for lane in &mut lanes {
            for finding in &mut lane.findings {
                finding.found_by = Some(lane.harness);
            }
        }
    }

    review.summary = summaries(&lanes);
    let fit = |lane: &Lane| !lane.stopped;
    if plan.parts.len() > 1
        && let Some(i) = lanes.iter().position(fit)
    {
        progress(Progress::Merge {
            harness: lanes[i].harness,
        });
        let reports: Vec<_> = lanes
            .iter()
            .map(|l| (l.harness, l.replies.as_slice(), l.findings.as_slice()))
            .collect();
        let prompt = merge_prompt(pr, &reports, plan.limit);
        if let Some(reply) = ask_extra(&mut seats[i], prompt, progress)? {
            let merged = parse_reply(&reply);
            if !merged.summary.is_empty() {
                review.summary = merged.summary;
            }
            let lane = &mut lanes[i];
            let by = two.then_some(lane.harness);
            lane.findings.extend(
                merged
                    .findings
                    .into_iter()
                    .map(|f| Finding { found_by: by, ..f }),
            );
        }
    }

    // Erst der zweite zum ersten, dann umgekehrt. Mehr Runden gibt es nicht.
    if two {
        for (judge, author) in [(1, 0), (0, 1)] {
            if !fit(&lanes[judge]) {
                continue;
            }
            let theirs = std::mem::take(&mut lanes[author].findings);
            let own = std::mem::take(&mut lanes[judge].findings);
            let mut round = compare::Round::new(lanes[judge].harness, theirs, own);
            if let Some(prompt) = round.prompt(plan) {
                progress(Progress::Compare {
                    harness: lanes[judge].harness,
                });
                if let Some(reply) = ask_extra(&mut seats[judge], prompt, progress)? {
                    round.apply(&reply);
                }
            }
            (lanes[author].findings, lanes[judge].findings) = round.done();
        }
    }

    finish(&mut review, plan, lanes);
    Ok(review)
}

/// Die Zusammenfassungen im Wortlaut, bei zwei Agenten mit Namen.
fn summaries(lanes: &[Lane]) -> String {
    lanes
        .iter()
        .filter_map(|lane| {
            let said: Vec<&str> = lane
                .replies
                .iter()
                .map(|r| r.summary.trim())
                .filter(|s| !s.is_empty())
                .collect();
            let said = said.join("\n\n");
            match (said.is_empty(), lanes.len()) {
                (true, _) => None,
                (false, 1) => Some(said),
                _ => Some(format!("{}: {said}", lane.harness.label())),
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn files_of(plan: &Plan, parts: &BTreeSet<usize>) -> Vec<String> {
    let mut files = Vec::new();
    for piece in parts.iter().flat_map(|i| &plan.parts[*i].pieces) {
        if !files.contains(&piece.file) {
            files.push(piece.file.clone());
        }
    }
    files
}

fn finish(review: &mut Review, plan: &Plan, lanes: Vec<Lane>) {
    let nobody = lanes
        .iter()
        .map(|l| l.missed.clone())
        .reduce(|a, b| &a & &b)
        .unwrap_or_default();
    for file in files_of(plan, &nobody) {
        review.files.retain(|f| *f != file);
        push_skip(&mut review.skipped, &file, SkipReason::Interrupted);
    }
    let mut verdict = lanes
        .iter()
        .filter_map(|l| l.verdict)
        .max()
        .unwrap_or(Verdict::Comment);
    if lanes.len() > 1 {
        review.reviewers = lanes
            .iter()
            .map(|l| Reviewer {
                harness: l.harness,
                verdict: l.verdict,
                missed: files_of(plan, &(&l.missed - &nobody)),
                error: l.error.clone(),
            })
            .collect();
    }
    review.findings = lanes.into_iter().flat_map(|l| l.findings).collect();
    sort(&mut review.findings);
    // Stücke einer Datei überlappen, derselbe Befund kann zweimal kommen.
    review
        .findings
        .dedup_by(|a, b| (&a.file, a.line, &a.message) == (&b.file, b.line, &b.message));

    // Auch ein bestrittener schwerer Befund zählt, bis ein Mensch entscheidet.
    if review.findings.iter().any(|f| f.severity <= Severity::High) {
        verdict = Verdict::RequestChanges;
    }
    // Was kein Agent sehen konnte, darf keiner freigeben.
    let gap = !review.hidden.is_empty() || review.skipped.iter().any(|s| s.reason.is_gap());
    if gap {
        verdict = verdict.max(Verdict::Comment);
    }
    review.verdict = verdict;
}

pub(super) fn sort(findings: &mut [Finding]) {
    findings.sort_by(|a, b| {
        (a.severity, &a.file, a.line, &a.message).cmp(&(b.severity, &b.file, b.line, &b.message))
    });
}
