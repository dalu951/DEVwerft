//! Nach der Freigabe: erst die Änderungen übertragen, dann antworten, zuletzt
//! als erledigt markieren. Nach jedem Schritt steht der Stand auf der Platte,
//! damit ein zweiter Anlauf nichts doppelt sendet.

use serde::Deserialize;
use thiserror::Error;

use super::{Round, TalkStore};
use crate::forge::{Forge, Talk};

/// Was der Mensch zu einem Gespräch freigibt.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Approval {
    /// [`Talk::id`]
    pub talk: String,
    /// Der Text, wie der Mensch ihn stehen ließ. Leer: keine Antwort.
    pub reply: String,
    pub resolve: bool,
}

#[derive(Debug, Error)]
pub enum SendError {
    #[error(
        "In den Änderungen stehen Zugangsdaten. DEVwerft überträgt sie nicht. Verwirf den \
         Durchgang und starte ihn neu."
    )]
    Secrets,
    #[error(
        "Die Änderungen sind nicht übertragen, es wurde auch nichts beantwortet. Kamen inzwischen \
         neue Commits dazu, verwirf den Durchgang und starte ihn neu. {0}"
    )]
    Push(String),
    #[error("Eine Antwort kam nicht an, die übrigen warten noch: {0}")]
    Reply(String),
    #[error("{0}")]
    Store(String),
}

/// Sendet Freigegebenes. Was der Mensch nicht nennt, bleibt ungesendet. Liefert
/// Hinweise auf Gespräche, die sich nicht auflösen ließen.
pub fn send(
    round: &mut Round,
    approvals: &[Approval],
    forge: &dyn Forge,
    repo: &str,
    store: &TalkStore,
    push: &mut dyn FnMut(&str, &str) -> Result<(), String>,
) -> Result<Vec<String>, SendError> {
    if round.leaks() {
        return Err(SendError::Secrets);
    }
    if let Some(commit) = round.commit.clone().filter(|_| !round.pushed) {
        push(&commit, &round.branch).map_err(SendError::Push)?;
        round.pushed = true;
        store.put(round).map_err(SendError::Store)?;
    }
    let mut notes = Vec::new();
    for at in 0..round.drafts.len() {
        let draft = &round.drafts[at];
        let Some(approval) = approvals.iter().find(|a| a.talk == draft.talk.id) else {
            continue;
        };
        if draft.sent {
            continue;
        }
        let talk = draft.talk.clone();
        notes.extend(answer_now(
            round.number,
            &talk,
            &approval.reply,
            approval.resolve,
            forge,
            repo,
            store,
        )?);
        round.drafts[at].sent = true;
        store.put(round).map_err(SendError::Store)?;
    }
    Ok(notes)
}

/// Beantwortet ein Gespräch und markiert es auf Wunsch als erledigt.
pub fn answer_now(
    number: u64,
    talk: &Talk,
    reply: &str,
    resolve: bool,
    forge: &dyn Forge,
    repo: &str,
    store: &TalkStore,
) -> Result<Option<String>, SendError> {
    let reply = reply.trim();
    if !reply.is_empty() {
        forge
            .reply_to_talk(repo, number, talk, reply)
            .map_err(|e| SendError::Reply(e.to_string()))?;
        store.answered(number, talk).map_err(SendError::Store)?;
    }
    if !resolve || !talk.can_resolve || talk.resolved {
        return Ok(None);
    }
    // Die Antwort steht schon dort. Daran soll der Rest nicht scheitern.
    match forge.resolve_talk(repo, number, talk) {
        Ok(()) => Ok(None),
        Err(err) => {
            let place = talk.spot.as_ref().map_or("", |s| s.path.as_str());
            Ok(Some(format!(
                "Beantwortet, aber nicht als erledigt markiert ({place}): {err}"
            )))
        }
    }
}
