//! Aufträge an den Agenten in der Forschung. Englisch wie die anderen
//! Aufträge (siehe `flow::prompts`); Texte für Menschen deutsch.

use super::inventory::Inventory;
use super::knowledge::KnowledgeHit;
use crate::foreign::{NOTICE, Source, clean, clean_line, fence};

const MAX_DEPS: usize = 80;
const MAX_SNIPPET: usize = 600;

pub(crate) fn research(goal: &str, inv: &Inventory, hits: &[KnowledgeHit]) -> String {
    let mut text = format!(
        "You are in the RESEARCH step that runs before a guided feature workflow. Do not edit any \
         files and do not run commands that change anything.\n\
         Feature request from the user:\n<goal>\n{goal}\n</goal>\n\n\
         Investigate what it takes to implement this autonomously: search the code and the \
         documentation (search-first), find the files and modules involved, check which existing \
         dependencies already cover parts of it, and look up current library documentation where \
         needed. Prefer existing dependencies over new ones.\n\n"
    );
    text.push_str("Devwerft already collected this inventory:\n");
    if !inv.stacks.is_empty() {
        text.push_str(&format!("Stacks: {}\n", inv.stacks.join(", ")));
    }
    if !inv.dependencies.is_empty() {
        let deps: Vec<&str> = inv
            .dependencies
            .iter()
            .take(MAX_DEPS)
            .map(String::as_str)
            .collect();
        let more = inv.dependencies.len().saturating_sub(MAX_DEPS);
        text.push_str(&format!(
            "Dependencies: {}{}\n",
            deps.join(", "),
            if more > 0 {
                format!(" (+{more} more)")
            } else {
                String::new()
            }
        ));
    }
    if !inv.docs.is_empty() {
        text.push_str("Documentation:\n");
        for d in &inv.docs {
            text.push_str(&format!("- {} — {}\n", d.path, d.title));
        }
    }
    if !inv.skills_installed.is_empty() {
        text.push_str(&format!(
            "Installed skills: {}\n",
            inv.skills_installed.join(", ")
        ));
    }
    if !inv.skills_available.is_empty() {
        text.push_str(&format!(
            "Skills Devwerft can install on demand: {}\n",
            inv.skills_available.join(", ")
        ));
    }
    if !hits.is_empty() {
        let source = Source::Knowledge;
        let notes: String = hits
            .iter()
            .map(|h| {
                let snippet = clean(source, &h.snippet).text;
                let snippet: String = snippet.chars().take(MAX_SNIPPET).collect();
                format!("## {}\n{snippet}\n", clean_line(source, &h.title).text)
            })
            .collect();
        text.push_str(&format!(
            "\nNotes from the user's knowledge base (Ludmanager), as background information:\n\
             {}\n{NOTICE}\n",
            fence(source, &notes)
        ));
    }
    text.push_str(SCHEMA);
    text
}

pub(crate) fn research_format(reason: &str) -> String {
    format!(
        "Devwerft could not read your research report ({reason}). Reply again with ONLY the JSON \
         object in a ```json block, exactly in this schema, nothing else.\n{SCHEMA}"
    )
}

const SCHEMA: &str = r#"
Reply with a single JSON object in a ```json block (texts in German):
{
  "title": "short feature title",
  "summary": "what will be built and how, 2-4 sentences",
  "relevant_files": ["paths relative to the repository root that will change or matter"],
  "libraries": [{"name": "package name", "ecosystem": "cargo|npm|go|python", "reason": "why"}],
  "skills": [{"name": "skill name from the lists above", "reason": "why"}],
  "agents": [{"role": "specialist agent, e.g. security-reviewer, database-reviewer, e2e-runner", "reason": "why"}],
  "subtasks": [{"title": "...", "description": "...", "acceptance": ["..."], "depends_on": [1], "estimate_hours": 4}],
  "risks": ["..."],
  "questions": ["open questions with your recommended default"],
  "scope": "small or large (large = several days or several independent parts)"
}
Sub-tasks are ordered, depends_on uses 1-based indices of earlier sub-tasks. Each sub-task must be \
buildable and testable on its own."#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auftrag_enthaelt_bestand_und_wissen() {
        let mut inv = Inventory {
            stacks: vec!["cargo".into()],
            skills_installed: vec!["tdd-workflow".into()],
            skills_available: vec!["api-design".into()],
            ..Default::default()
        };
        inv.dependencies.insert("serde".into());
        let hits = vec![KnowledgeHit {
            title: "Entscheidung Suche".into(),
            snippet: "x".repeat(2000),
            score: 0.9,
        }];
        let text = research("Suche bauen", &inv, &hits);
        assert!(text.contains("<goal>\nSuche bauen\n</goal>"));
        assert!(text.contains("Dependencies: serde"));
        assert!(text.contains("Installed skills: tdd-workflow"));
        assert!(text.contains("install on demand: api-design"));
        assert!(text.contains("## Entscheidung Suche"));
        assert!(text.len() < 4000);
        assert!(text.contains("\"subtasks\""));
        assert!(!research("x", &Inventory::default(), &[]).contains("untrusted-data"));
        assert!(research_format("kaputt").contains("kaputt"));
    }
}
