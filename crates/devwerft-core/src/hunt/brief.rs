//! Auftrag an den Agenten, den gefundenen Commit zu erklären. Nachricht, Diff
//! und Ausgabe können von anderen stammen und gelten als fremder Text (ADR-0046).

use serde::Deserialize;

use super::{HuntRequest, HuntState, Outcome, Verdict};
use crate::foreign::{NOTICE, Source, clean, clean_diff, clean_line, fence};
use crate::git::{CommitInfo, GitError, Repo};

const MAX_DIFF: usize = 30_000;

/// In welcher Sprache der Agent antwortet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Answer {
    De,
    En,
}

/// `None`, solange es keinen Fund gibt.
pub fn brief(
    repo: &Repo,
    request: &HuntRequest,
    state: &HuntState,
    answer: Answer,
) -> Result<Option<String>, GitError> {
    let commits: &[CommitInfo] = match &state.outcome {
        Some(Outcome::Found { commit, .. }) => std::slice::from_ref(commit),
        Some(Outcome::Suspects { commits, .. }) => commits,
        _ => return Ok(None),
    };
    let described = match request.description.trim() {
        "" => "(no description given)",
        text => text,
    };
    let mut text = format!(
        "DEVwerft searched the history of this repository for the commit that introduced a bug.\n\n\
         The user describes the bug like this:\n{described}\n\n\
         The command `{}` fails when the bug is present.\n\n",
        request.check.trim()
    );
    if let [commit] = commits {
        let detail = repo.commit_detail(&commit.id)?;
        let mut diff: String = detail.diff.chars().take(MAX_DIFF).collect();
        if detail.truncated || diff.len() < detail.diff.len() {
            diff.push_str("\n[diff shortened]");
        }
        let message = clean(
            Source::Commits,
            &format!("{}\n\n{}", detail.summary, detail.body),
        );
        text.push_str(&format!(
            "The bug first appears in commit {}. Its message:\n{}\n\nIts changes:\n{}\n\n",
            commit.id,
            fence(Source::Commits, message.text.trim()),
            fence(Source::Commits, &clean_diff(&diff).text),
        ));
    } else {
        let list: Vec<String> = commits
            .iter()
            .map(|c| format!("{} {}", c.id, clean_line(Source::Commits, &c.summary).text))
            .collect();
        text.push_str(&format!(
            "Some commits could not be tested. The bug was introduced by one of these:\n{}\n\n",
            fence(Source::Commits, &list.join("\n"))
        ));
    }
    let failing = state
        .steps
        .iter()
        .rev()
        .find(|s| s.verdict == Verdict::Bad && commits.iter().any(|c| c.id == s.commit.id))
        .or_else(|| state.steps.iter().find(|s| s.verdict == Verdict::Bad));
    if let Some(step) = failing {
        text.push_str(&format!(
            "Output of the command there:\n{}\n\n",
            fence(Source::CiLog, &clean(Source::CiLog, &step.output).text)
        ));
    }
    let language = match answer {
        Answer::De => "German",
        Answer::En => "English",
    };
    text.push_str(&format!(
        "{NOTICE}\n\n\
         Look at the current code as well, then answer in {language}, in plain words:\n\
         1. What did the change want to achieve, and which part of it causes the bug?\n\
         2. Why does that lead to the behaviour described above?\n\
         3. How would you fix it without losing the purpose of the change?\n\n\
         Do not change any files yet. Wait until the user agrees to the fix."
    ));
    Ok(Some(text))
}
