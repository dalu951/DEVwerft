//! Was im Vorschlag für eine neue Version steht (ADR-0160), deutsch wie alle
//! Texte an den Git-Dienst und auch ohne Vorwissen verständlich.

use super::version::Why;
use crate::care::changelog::{body, line};
use crate::care::{Bump, ChangeEntry, ReleasePlan};

/// Azure nimmt höchstens 4000 Zeichen. Der Rest steht im Changelog.
const MOST: usize = 2200;

pub(super) fn title(tag: &str) -> String {
    format!("chore(release): {tag}")
}

/// Commit-Texte sollen hier niemanden anschreiben, nichts schließen und kein
/// HTML einschleusen.
fn calm(text: &str) -> String {
    text.replace('<', "&lt;")
        .replace('@', "@\u{200b}")
        .replace('#', "#\u{200b}")
}

/// Überschriften bleiben, alles andere wird entschärft.
fn calm_lines(notes: &str) -> String {
    let mut out = String::new();
    for text in notes.lines() {
        let text = match text.strip_prefix("### ") {
            Some(title) => format!("### {}", calm(title)),
            None => calm(text),
        };
        if out.chars().count() + text.chars().count() > MOST {
            out.push_str("\n… und mehr. Alles steht in `CHANGELOG.md`.\n");
            break;
        }
        out.push_str(&text);
        out.push('\n');
    }
    out
}

pub(super) fn describe(plan: &ReleasePlan, why: Why) -> String {
    let previous = plan.previous.as_deref().unwrap_or_default();
    let reason = match why {
        Why::Security => {
            "Darin steckt eine Sicherheitskorrektur. Sie sollte nicht warten.".to_string()
        }
        Why::Many { count } => format!("Seit {previous} sind {count} Änderungen zusammengekommen."),
        Why::Waiting { days } => {
            format!("Eine fertige Verbesserung liegt seit {days} Tagen bereit.")
        }
    };
    let size = match plan.bump {
        Some(Bump::Major) => "Etwas funktioniert nicht mehr wie bisher. Das steht ganz oben.",
        Some(Bump::Minor) => "Es gibt Neues, und Bisheriges funktioniert weiter wie gewohnt.",
        _ => "Bisheriges funktioniert weiter wie gewohnt, nur besser.",
    };
    format!(
        "Vom DEVwerft-Autopiloten vorbereitet.\n\n\
         **Warum jetzt:** {reason}\n\
         **Warum {tag}:** {size}\n\n\
         ## Das ist neu\n\n{news}\n\
         ## Wie es weitergeht\n\n\
         - **Text ändern:** Schreib die Liste in `CHANGELOG.md` auf diesem Zweig um, wie du magst. Deine Sätze \
         bleiben stehen, auch wenn DEVwerft später etwas ergänzt.\n\
         - **Es kommt noch etwas dazu:** Dann wächst dieser Vorschlag mit, sobald die CI grün ist.\n\
         - **Zusammenführen:** Damit stehen Nummer und Liste im Projekt. Einen Tag setzt DEVwerft dabei nicht, und \
         es veröffentlicht nichts. Das machst du danach in der Repo-Pflege unter „Releases“.\n\
         - **Noch nicht:** Schließ den Vorschlag. DEVwerft fragt erst wieder, wenn genug Neues da ist.\n",
        tag = plan.tag,
        news = calm_lines(body(&plan.notes)),
    )
}

/// Kommentar, wenn die Beschreibung von einem Menschen ist.
pub(super) fn added(news: &[ChangeEntry]) -> String {
    let list: String = news.iter().map(line).collect();
    format!(
        "Vom DEVwerft-Autopiloten ergänzt, deine Beschreibung bleibt, wie sie ist:\n\n{}",
        calm_lines(&list)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::care::ChangeGroup;

    fn plan(notes: &str) -> ReleasePlan {
        ReleasePlan {
            previous: Some("v1.0.0".into()),
            version: "1.1.0".into(),
            tag: "v1.1.0".into(),
            bump: Some(Bump::Minor),
            entries: Vec::new(),
            notes: notes.into(),
            files: Vec::new(),
            head: String::new(),
            prepared: None,
        }
    }

    #[test]
    fn fremde_worte_schreiben_niemanden_an_und_schliessen_nichts() {
        let text = describe(
            &plan("## [1.1.0]\n\n### Neue Funktionen\n\n- von @jemand, closes #12 <img src=x>\n"),
            Why::Many { count: 12 },
        );
        assert!(text.contains("### Neue Funktionen\n"));
        assert!(!text.contains("@jemand") && !text.contains("#12") && !text.contains("<img"));
        assert!(text.contains("Seit v1.0.0 sind 12 Änderungen zusammengekommen."));
        let entry = ChangeEntry {
            group: ChangeGroup::Fixes,
            scope: None,
            text: "fixes #3".into(),
            commit: "a".into(),
        };
        assert!(!added(&[entry]).contains("#3"));
    }

    #[test]
    fn lange_listen_passen_zu_jedem_dienst() {
        let notes = format!(
            "## [1.1.0]\n\n{}",
            "- etwas Neues und Schönes\n".repeat(500)
        );
        let text = describe(&plan(&notes), Why::Security);
        assert!(text.chars().count() < 4000);
        assert!(text.contains("Alles steht in `CHANGELOG.md`"));
    }
}
