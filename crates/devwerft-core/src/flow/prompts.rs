//! Aufträge an den Agenten je Schritt. Sie sind englisch wie die
//! Arbeitsanweisung im Hintergrund (`WORKFLOW_PROMPT`), weil Agenten und
//! ECC-Skills englisch arbeiten; die Antworten an den Menschen sollen deutsch sein.

use super::checks::CheckResult;
use crate::ciwatch::log_excerpt;

const MAX_FEEDBACK: usize = 6000;

pub(crate) fn plan(goal: &str) -> String {
    format!(
        "You are in the PLAN step of a guided feature workflow. Do not edit any files yet.\n\
         Feature request from the user:\n<goal>\n{goal}\n</goal>\n\n\
         Read the relevant code first (search-first), then reply with a concise implementation plan \
         in German: goal in one sentence, phases, files to touch, tests to write first, risks, \
         acceptance criteria. Keep it under 40 lines."
    )
}

pub(crate) fn tests(goal: &str, feedback: Option<&str>) -> String {
    let mut text = format!(
        "You are in the TESTS-FIRST step. Following the plan for this feature:\n<goal>\n{goal}\n</goal>\n\n\
         Write the automated tests for the acceptance criteria now, in the project's existing test \
         style and location. Do NOT implement the feature yet: the new tests must fail (RED) \
         because the behaviour is missing, not because of typos. Add only minimal stubs if the \
         code would otherwise not compile. Do not commit. Reply in German with the list of tests."
    );
    push_feedback(&mut text, feedback);
    text
}

pub(crate) fn implement(goal: &str) -> String {
    format!(
        "You are in the IMPLEMENT step. Make the failing tests for this feature pass with the \
         smallest clean change, then refactor:\n<goal>\n{goal}\n</goal>\n\n\
         Do not weaken, skip or delete the new tests. Do not commit or push. \
         Reply in German with a short summary of the change."
    )
}

pub(crate) fn fix(failures: &[CheckResult]) -> String {
    let mut text = String::from(
        "Devwerft ran the project's checks and some failed. Fix the code so all of them pass. \
         Do not weaken, skip or delete tests and do not disable lints. Do not commit.\n",
    );
    push_feedback(&mut text, Some(&failure_report(failures)));
    text
}

pub(crate) fn review() -> String {
    "You are in the REVIEW step. Review your complete diff like a strict senior reviewer \
     (code-review, security-review): correctness, edge cases, error handling, security, naming, \
     test coverage of at least 80 % for new code. Walk through the feature the way a user would, \
     over several days and restarts where time or stored data matter. If it then does not do what \
     was promised, that is CRITICAL even when all tests pass or an earlier step caused it. \
     Fix every CRITICAL and HIGH finding directly, with a test, instead of only reporting it. \
     Do not commit. Reply in German with the findings and what you fixed."
        .to_string()
}

pub(crate) fn remove_secrets(findings: &str) -> String {
    format!(
        "Devwerft found what looks like secrets in the changed files. Remove them from the code \
         (read them from configuration or the OS keychain instead) and do not commit.\n<findings>\n{findings}\n</findings>"
    )
}

/// Kurzer Bericht über fehlgeschlagene Prüfungen. Lange Ausgaben schrumpfen auf
/// die Fehlerstellen und das Ende.
pub(crate) fn failure_report(failures: &[CheckResult]) -> String {
    let per_check = MAX_FEEDBACK / failures.len().max(1);
    failures
        .iter()
        .map(|f| {
            let output = if f.output.chars().count() > per_check {
                log_excerpt(&f.output, per_check)
            } else {
                f.output.clone()
            };
            format!("## {}\n{output}", f.name)
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn push_feedback(text: &mut String, feedback: Option<&str>) {
    if let Some(feedback) = feedback.filter(|f| !f.trim().is_empty()) {
        text.push_str("\n<feedback>\n");
        text.push_str(&tail(feedback, MAX_FEEDBACK));
        text.push_str("\n</feedback>");
    }
}

pub(crate) fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        text.to_string()
    } else {
        let skipped: String = text.chars().skip(count - max).collect();
        format!("…{skipped}")
    }
}

fn slugify(text: &str, fallback: &str) -> String {
    let mut slug = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        let part = match c {
            'ä' => "ae",
            'ö' => "oe",
            'ü' => "ue",
            'ß' => "ss",
            c if c.is_ascii_alphanumeric() => {
                slug.push(c);
                continue;
            }
            _ => "-",
        };
        slug.push_str(part);
    }
    let words: Vec<&str> = slug.split('-').filter(|w| !w.is_empty()).collect();
    let mut short = String::new();
    for word in words {
        if !short.is_empty() && short.len() + word.len() + 1 > 40 {
            break;
        }
        if !short.is_empty() {
            short.push('-');
        }
        short.push_str(&word[..word.len().min(40)]);
    }
    if short.is_empty() {
        fallback.to_string()
    } else {
        short
    }
}

/// Branch-Name aus dem Ziel: `devwerft/<kurzer-slug>`, nur ASCII.
pub fn branch_name(goal: &str) -> String {
    format!("devwerft/{}", slugify(goal, "feature"))
}

/// Branch-Name für ein verknüpftes Issue: `issue-<nummer>-<slug>`, nur ASCII.
pub fn issue_branch_name(issue: &super::LinkedIssue) -> String {
    let slug = slugify(&issue.title, "task");
    format!("issue-{}-{slug}", issue.number)
}

/// Ergänzt das Ziel um Issue-Kontext für Plan-, Test- und Umsetzungsaufträge.
pub(crate) fn issue_goal(goal: &str, issue: &super::LinkedIssue) -> String {
    let base = if goal.trim().is_empty() {
        issue.title.as_str()
    } else {
        goal.trim()
    };
    let mut text = format!("Issue #{}: {}\n{}", issue.number, issue.title, base);
    if !issue.labels.is_empty() {
        text.push_str(&format!("\nLabels: {}", issue.labels.join(", ")));
    }
    if !issue.url.trim().is_empty() {
        text.push_str(&format!("\nURL: {}", issue.url.trim()));
    }
    text
}

/// Eine Zeile für Commit- und PR-Titel.
pub(crate) fn title(goal: &str) -> String {
    let first = goal
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Feature");
    let single = first.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = single.chars().take(72).collect();
    if single.chars().count() > 72 {
        format!("{}…", short.trim_end())
    } else {
        short
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::CheckOutcome;

    #[test]
    fn branch_name_ist_kurz_und_ascii() {
        assert_eq!(
            branch_name("Füge eine Suche über alle Repos hinzu!"),
            "devwerft/fuege-eine-suche-ueber-alle-repos-hinzu"
        );
        assert_eq!(branch_name("  ?? "), "devwerft/feature");
        let long = branch_name(&"wort ".repeat(30));
        assert!(long.len() <= "devwerft/".len() + 40, "{long}");
        assert!(!long.ends_with('-'));
    }

    #[test]
    fn titel_nimmt_erste_zeile_und_kuerzt() {
        assert_eq!(title("\n  Suche   bauen\nDetails"), "Suche bauen");
        let t = title(&"x".repeat(100));
        assert_eq!(t.chars().count(), 73);
        assert!(t.ends_with('…'));
    }

    #[test]
    fn fehlerbericht_zeigt_das_ende_der_ausgabe() {
        let failures = vec![CheckResult {
            name: "Tests (Rust)".into(),
            outcome: CheckOutcome::Failed,
            output: format!("{}assertion failed", "a".repeat(10_000)),
        }];
        let report = failure_report(&failures);
        assert!(report.starts_with("## Tests (Rust)"));
        assert!(report.ends_with("assertion failed"));
        assert!(report.len() < 7000);
        assert!(fix(&failures).contains("<feedback>"));
    }

    #[test]
    fn auftraege_enthalten_das_ziel() {
        assert!(plan("Suche").contains("<goal>\nSuche\n</goal>"));
        assert!(tests("Suche", None).contains("RED"));
        assert!(tests("Suche", Some("keine Testdatei")).contains("keine Testdatei"));
        assert!(!tests("Suche", Some("  ")).contains("<feedback>"));
        assert!(implement("Suche").contains("Suche"));
        assert!(review().contains("CRITICAL"));
        assert!(remove_secrets("a.rs:1").contains("a.rs:1"));
    }
}
