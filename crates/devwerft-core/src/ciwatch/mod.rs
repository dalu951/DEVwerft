//! CI-Wächter (ADR-0025): erkennt rote CI beim verbundenen Git-Dienst, holt
//! die wichtigen Stellen aus dem Protokoll und lässt den Agenten reparieren,
//! mit Schutz vor Endlosschleifen und ohne je direkt auf den Hauptbranch zu
//! pushen.

mod excerpt;
mod guard;
mod repair;
mod wobble;

pub use excerpt::log_excerpt;
pub use guard::{FixContext, FixLedger, FixTarget, MAX_ATTEMPTS, Verdict, is_default};
pub use repair::{
    EXCERPT_CHARS, FailedCheck, Order, Repair, RepairEvent, RepairOutcome, RepairStep, brief,
    brief_again, commit_title, steady,
};
pub use wobble::{Next, SUGGEST_AFTER, Shaky, Wobbles, failed_tests, safe_to_restart};

use crate::foreign::{Hidden, Source, clean, clean_line};
use crate::forge::{CiCheck, CiState, Forge};

/// Höchstens so viele Protokolle werden je Durchgang geladen.
const MAX_LOGS: usize = 4;

/// Die roten Prüfungen mit Protokollauszug. Ein Protokoll, das sich nicht
/// laden lässt, fehlt einfach; der Agent prüft dann lokal nach.
pub fn failures_with_logs(forge: &dyn Forge, repo: &str, checks: &[CiCheck]) -> Vec<FailedCheck> {
    type Log = Option<(String, Vec<Hidden>)>;
    let mut loaded: Vec<(String, Log)> = Vec::new();
    checks
        .iter()
        .filter(|c| c.state == CiState::Failure)
        .map(|check| {
            let log = check.log.as_ref().and_then(|log| {
                // Mehrere Prüfungen können auf dasselbe Protokoll zeigen
                // (eine Pipeline, mehrere Statusmeldungen).
                if let Some((_, text)) = loaded.iter().find(|(l, _)| l == log) {
                    return text.clone();
                }
                if loaded.len() >= MAX_LOGS {
                    return None;
                }
                let text = forge
                    .ci_log(repo, log)
                    .ok()
                    .map(|raw| {
                        // Vor dem Kürzen bereinigen, solange Anfang und Ende
                        // eines Kommentars noch beisammen sind (ADR-0046).
                        let log = clean(Source::CiLog, &excerpt::plain(&raw));
                        (log_excerpt(&log.text, EXCERPT_CHARS), log.hidden)
                    })
                    .filter(|(text, _)| !text.is_empty());
                loaded.push((log.clone(), text.clone()));
                text
            });
            let (excerpt, hidden) = log.unzip();
            let mut hidden = hidden.unwrap_or_default();
            FailedCheck {
                name: clean_line(Source::CiLog, &check.name).collect(&mut hidden),
                url: check.url.clone(),
                excerpt,
                own: false,
                hidden,
            }
        })
        .collect()
}
