//! Der Auftrag an den Ideen-Agenten.

use std::path::Path;

use super::book::{IdeaBook, IdeaStatus, MAX_PER_RUN};
use super::trigger::Trigger;
use crate::foreign::{NOTICE_DE, Source, clean_line, fence};
use crate::roadmap::{Roadmap, TaskStatus, next_tasks, store};

/// Was der Agent über das Projekt mitbekommt. Den Rest liest er selbst.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BriefContext {
    pub title: String,
    pub trigger: Option<Trigger>,
    /// Die letzten Commits, neueste zuerst.
    pub commits: Vec<String>,
    pub goals: Vec<String>,
    /// Phasen mit offenen Aufgaben: (ID, Name, Ziel).
    pub phases: Vec<(String, String, String)>,
    /// Die nächsten Roadmap-Aufgaben.
    pub next: Vec<String>,
    /// Vorhandene Ideen mit Status, damit nichts doppelt kommt.
    pub known: Vec<(String, IdeaStatus)>,
}

/// Sammelt den Kontext aus Repository, Roadmap und Ideenliste.
pub fn context(repo: &Path, book: &IdeaBook, trigger: Trigger) -> BriefContext {
    let roadmap: Option<Roadmap> = store::load(repo).ok().flatten();
    let title = roadmap
        .as_ref()
        .map(|r| r.meta.title.clone())
        .filter(|t| !t.trim().is_empty())
        .or_else(|| repo.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Projekt".into());
    let commits = crate::git::Repo::open(repo)
        .and_then(|r| r.log(15))
        .map(|log| log.into_iter().map(|c| c.summary).collect())
        .unwrap_or_default();
    let (goals, phases, next) = match &roadmap {
        Some(r) => (
            r.goals.iter().map(|g| g.label.clone()).collect(),
            r.phases
                .iter()
                .filter(|p| {
                    let tasks: Vec<_> = r.tasks.iter().filter(|t| t.phase == p.id).collect();
                    tasks.is_empty() || tasks.iter().any(|t| t.status != TaskStatus::Done)
                })
                .map(|p| (p.id.clone(), p.name.clone(), p.goal.clone()))
                .collect(),
            next_tasks(r, 5)
                .into_iter()
                .map(|t| format!("{} {}", t.id, t.title))
                .collect(),
        ),
        None => (Vec::new(), Vec::new(), Vec::new()),
    };
    let known = book
        .ideas
        .iter()
        .map(|i| (i.title.clone(), i.status))
        .collect();
    BriefContext {
        title,
        trigger: Some(trigger),
        commits,
        goals,
        phases,
        next,
        known,
    }
}

const FORMAT: &str = r#"```json
{"ideas": [
  {"kind": "next_step|improvement|quality",
   "title": "Kurz und konkret, höchstens zehn Wörter",
   "detail": "Was genau zu tun ist, zwei bis vier Sätze",
   "why": "Warum es sich jetzt lohnt, mit Bezug auf Dateien, Commits oder Ziele",
   "effort": "small|medium|large",
   "phase": "passende Phasen-ID aus der Roadmap oder null",
   "acceptance": ["prüfbar: woran man sieht, dass es erledigt ist"]}
]}
```"#;

/// Der Auftrag. Der Agent arbeitet nur lesend und antwortet mit JSON.
pub fn brief(ctx: &BriefContext) -> String {
    let mut out = format!(
        "Schau dir das Projekt „{}“ in diesem Repository an und schlage vor, was als Nächstes sinnvoll ist und wie sich die Software verbessern lässt.\n",
        ctx.title
    );
    if let Some(trigger) = ctx.trigger {
        out.push_str(&format!("Anlass: {}.\n", trigger.label()));
    }
    if !ctx.commits.is_empty() {
        let source = Source::Commits;
        let list: Vec<String> = ctx
            .commits
            .iter()
            .map(|c| format!("- {}", clean_line(source, c).text))
            .collect();
        out.push_str(&format!(
            "\nLetzte Änderungen (neueste zuerst). {NOTICE_DE}\n{}\n",
            fence(source, &list.join("\n"))
        ));
    }
    if !ctx.goals.is_empty() {
        out.push_str("\nZiele des Projekts:\n");
        for g in &ctx.goals {
            out.push_str(&format!("- {g}\n"));
        }
    }
    if !ctx.phases.is_empty() {
        out.push_str("\nOffene Phasen der Roadmap (ID: Name, Ziel):\n");
        for (id, name, goal) in &ctx.phases {
            out.push_str(&format!("- {id}: {name}, {goal}\n"));
        }
    }
    if !ctx.next.is_empty() {
        out.push_str("\nSchon geplant als nächste Aufgaben (nicht noch einmal vorschlagen):\n");
        for t in &ctx.next {
            out.push_str(&format!("- {t}\n"));
        }
    }
    if !ctx.known.is_empty() {
        out.push_str(
            "\nSchon bekannte Ideen (nicht wiederholen; verworfene nicht neu verpacken):\n",
        );
        for (title, status) in &ctx.known {
            let tag = match status {
                IdeaStatus::New => "offen",
                IdeaStatus::Later => "zurückgestellt",
                IdeaStatus::Adopted => "übernommen",
                IdeaStatus::Dismissed => "verworfen",
            };
            out.push_str(&format!("- {title} ({tag})\n"));
        }
    }
    out.push_str(&format!(
        "\nRegeln:
- Nur lesen und nichts ändern: keine Dateien schreiben, keine Befehle mit Seiteneffekten, nichts committen.
- Erst umsehen (README, AGENTS.md, docs/, Code, Tests, offene TODOs, letzte Commits), dann vorschlagen.
- Höchstens {MAX_PER_RUN} Vorschläge, lieber weniger und dafür treffend. Mische nächste Schritte (was das Projekt jetzt voranbringt), Verbesserungen für Nutzer und Qualität (Tests, Fehlerbehandlung, Sicherheit, Aufräumen, Doku).
- Jeder Vorschlag ist einzeln umsetzbar und konkret genug, um daraus eine Aufgabe zu machen. Keine allgemeinen Ratschläge.
- Begründe jeden Vorschlag mit dem, was du im Projekt gesehen hast.
- Wenn eine Roadmap-Phase passt, nenne ihre ID.
- Sprache: Deutsch, klar und ohne Fachjargon der Werkzeuge.

Antworte am Ende ausschließlich mit diesem JSON-Block:
{FORMAT}
"
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roadmap::{Goal, Phase, PhaseKind, Task};

    #[test]
    fn auftrag_enthaelt_kontext_und_regeln() {
        let ctx = BriefContext {
            title: "Werft".into(),
            trigger: Some(Trigger::Merge),
            commits: vec!["feat: Export".into()],
            goals: vec!["Release 1".into()],
            phases: vec![("basis".into(), "Grundlage".into(), "Läuft".into())],
            next: vec!["T-003 Login".into()],
            known: vec![
                ("Dark Mode".into(), IdeaStatus::Dismissed),
                ("PDF".into(), IdeaStatus::New),
            ],
        };
        let text = brief(&ctx);
        for part in [
            "„Werft“",
            "Hauptbranch",
            "- feat: Export",
            "- Release 1",
            "- basis: Grundlage, Läuft",
            "- T-003 Login",
            "- Dark Mode (verworfen)",
            "- PDF (offen)",
            "Nur lesen",
            "\"ideas\"",
        ] {
            assert!(text.contains(part), "fehlt: {part}");
        }
    }

    #[test]
    fn kontext_aus_repo_und_roadmap() {
        let dir = tempfile::tempdir().unwrap();
        let repo = crate::git::Repo::init(dir.path()).unwrap();
        repo.set_identity("T", "t@example.org").unwrap();
        std::fs::write(dir.path().join("a.txt"), "a").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        repo.commit("feat: erster Schritt").unwrap();

        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let mut roadmap = Roadmap::new("Meine App", today);
        roadmap.goals.push(Goal {
            label: "Beta".into(),
            date: None,
            detail: String::new(),
            primary: true,
        });
        let mut phase = Phase::new("basis", "Grundlage", "Läuft");
        phase.kind = PhaseKind::Work;
        roadmap.phases.push(phase);
        roadmap
            .tasks
            .push(Task::new("T-001", "basis", "Login bauen", 4.0));
        store::save(dir.path(), &roadmap).unwrap();

        let mut book = IdeaBook::default();
        book.add(
            vec![crate::ideas::Proposal {
                kind: crate::ideas::IdeaKind::Quality,
                title: "Tests ergänzen".into(),
                detail: String::new(),
                why: String::new(),
                effort: crate::ideas::Effort::Small,
                phase: None,
                acceptance: vec![],
            }],
            Trigger::Manual,
            1,
        );
        let ctx = context(dir.path(), &book, Trigger::AfterStep);
        assert_eq!(ctx.title, "Meine App");
        assert_eq!(ctx.commits, vec!["feat: erster Schritt"]);
        assert_eq!(ctx.goals, vec!["Beta"]);
        assert_eq!(ctx.phases[0].0, "basis");
        assert_eq!(ctx.next, vec!["T-001 Login bauen"]);
        assert_eq!(ctx.known[0].0, "Tests ergänzen");
    }

    #[test]
    fn kontext_ohne_git_und_roadmap() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = context(dir.path(), &IdeaBook::default(), Trigger::Interval);
        assert!(!ctx.title.is_empty());
        assert!(ctx.commits.is_empty() && ctx.phases.is_empty());
    }
}
