//! Titel und Text für den Pull Request, auf Deutsch wie alle von der App.

use super::{Hit, Upgrade};
use crate::flow::CheckOutcome;

/// Titel und Text für den Pull Request.
pub fn pull_request(upgrade: &Upgrade) -> (String, String) {
    let (jump, state) = (&upgrade.jump, &upgrade.state);
    let title = format!("chore(deps): {} auf {} umstellen", jump.name, jump.target);
    let mut body = format!(
        "Stellt `{}` von {} auf {} um.\n",
        jump.name, jump.current, jump.target
    );
    let mut list = |head: &str, lines: Vec<String>| {
        if !lines.is_empty() {
            body.push_str(&format!("\n## {head}\n\n"));
            for line in lines {
                body.push_str(&format!("- {}\n", line.replace('\n', " ")));
            }
        }
    };
    let place = |hit: &Hit| format!("`{}:{}`", hit.path, hit.line);
    list(
        "Mit angehoben",
        state
            .companions
            .iter()
            .map(|c| format!("`{}` auf {}", c.name, c.version))
            .collect(),
    );
    list(
        "Schritte",
        state.steps.iter().map(|s| s.title.clone()).collect(),
    );
    list(
        "Geprüft",
        state
            .after
            .iter()
            .map(|c| {
                let outcome = match c.outcome {
                    CheckOutcome::Passed => "grün",
                    CheckOutcome::Failed => "rot, wie vor der Umstellung",
                    CheckOutcome::Unavailable => "nicht möglich",
                    CheckOutcome::TimedOut => "nicht fertig geworden",
                };
                format!("{}: {outcome}", c.name)
            })
            .collect(),
    );
    let mut look: Vec<String> = Vec::new();
    if state.untested {
        look.push("Das Projekt hat keine Tests, die das Verhalten prüfen.".into());
    }
    if state.origins.is_empty() {
        look.push("Eine Umstiegsanleitung wurde nicht gefunden.".into());
    }
    look.extend(
        crate::proof::describe_de(&state.alarms)
            .lines()
            .map(|l| l.trim_start_matches(['-', ' ']).to_string()),
    );
    look.extend(
        state
            .muted
            .iter()
            .map(|hit| format!("{} schaltet eine Prüfung ab oder ändert sie", place(hit))),
    );
    look.extend(
        state
            .kept
            .iter()
            .map(|k| format!("{} bleibt: {}", place(&k.hit), k.why)),
    );
    list("Bitte ansehen", look);
    list(
        "Anleitung",
        state
            .origins
            .iter()
            .map(|o| format!("[{}]({})", o.title, o.url))
            .collect(),
    );
    (title, body)
}
