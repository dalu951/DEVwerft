//! Automationen, die aufeinander folgen (ADR-0139). Jede Kette hat ein Ende:
//! höchstens drei Glieder und nie ein Kreis.

use std::collections::HashSet;

use super::{Automation, AutomationError, Trigger};

/// So viele Automationen dürfen aufeinander folgen, die erste mitgezählt.
const LINKS: usize = 3;

fn predecessor(automation: &Automation) -> Option<&str> {
    match &automation.draft.trigger {
        Trigger::After { automation } => Some(automation),
        _ => None,
    }
}

/// Passt `id` mit ihrem jetzigen Auslöser zu allen anderen? Auch die zählen, die
/// auf sie warten: Sie rücken in der Kette mit nach hinten.
pub(super) fn check(all: &[Automation], id: &str) -> Result<(), AutomationError> {
    let find = |id: &str| all.iter().find(|a| a.id == id);
    let own = find(id).ok_or(AutomationError::Unknown)?;
    let Some(first) = predecessor(own) else {
        return Ok(());
    };
    if first.is_empty() {
        return Err(AutomationError::NoPredecessor);
    }
    let (mut seen, mut before, mut next) = (HashSet::from([id]), 0, Some(first));
    while let Some(at) = next {
        if !seen.insert(at) {
            return Err(AutomationError::Circle);
        }
        let Some(found) = find(at).filter(|a| a.draft.project == own.draft.project) else {
            // Weiter vorn fehlt nur dem direkten Nachfolger etwas.
            if before == 0 {
                return Err(AutomationError::LostPredecessor);
            }
            break;
        };
        before += 1;
        next = predecessor(found);
    }
    if before + 1 + followers(all, id, LINKS) > LINKS {
        return Err(AutomationError::ChainTooLong);
    }
    Ok(())
}

/// Wie viele Glieder hinter `id` noch kommen, höchstens `limit`.
fn followers(all: &[Automation], id: &str, limit: usize) -> usize {
    if limit == 0 {
        return 0;
    }
    all.iter()
        .filter(|a| predecessor(a) == Some(id))
        .map(|a| 1 + followers(all, &a.id, limit - 1))
        .max()
        .unwrap_or(0)
}
