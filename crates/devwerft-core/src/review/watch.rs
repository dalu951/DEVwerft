//! Welche offenen PRs im Hintergrund geprüft werden.

use serde::Serialize;

use super::{Review, ReviewSettings};
use crate::forge::PullRequest;

/// Ein PR mit dem Stand seines letzten Reviews.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub pr: PullRequest,
    /// Neuestes gespeichertes Review, falls es eines gibt.
    pub review: Option<Review>,
    /// Der PR käme bei automatischer Prüfung dran.
    pub watched: bool,
}

/// Ordnet offenen PRs ihr letztes Review zu und markiert die, die der
/// Hintergrund prüft: keine Entwürfe und, je nach Einstellung, keine eigenen.
pub fn candidates(
    prs: Vec<PullRequest>,
    reviews: &[Review],
    settings: &ReviewSettings,
    me: Option<&str>,
) -> Vec<Candidate> {
    prs.into_iter()
        .map(|pr| {
            let own = me.is_some_and(|me| me.eq_ignore_ascii_case(&pr.author));
            let watched = !pr.draft && (settings.include_own || !own);
            let review = reviews
                .iter()
                .filter(|r| r.number == pr.number)
                .max_by_key(|r| r.reviewed_at)
                .cloned();
            Candidate {
                pr,
                review,
                watched,
            }
        })
        .collect()
}
