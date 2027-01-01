//! Das Ergebnis der Erkundung: was der Agent vorschlägt, wie Devwerft es
//! prüft und was daraus folgt (direkt bauen oder in die Roadmap einplanen).

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::inventory::Inventory;

/// So viele Teilaufgaben baut der geführte Ablauf in einem Rutsch. Mehr wird
/// als eigene Phase in die Roadmap eingeplant.
pub const DIRECT_MAX_SUBTASKS: usize = 3;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub name: String,
    /// z. B. `cargo`, `npm`.
    #[serde(default)]
    pub ecosystem: String,
    #[serde(default)]
    pub reason: String,
    /// Von Devwerft gesetzt: schon im Projekt?
    #[serde(default)]
    pub present: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillNeed {
    pub name: String,
    #[serde(default)]
    pub reason: String,
    /// Von Devwerft gesetzt.
    #[serde(default)]
    pub state: SkillState,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillState {
    #[default]
    Unknown,
    Installed,
    /// Fehlt, lässt sich aber nachinstallieren.
    Missing,
    /// Von Devwerft gerade nachinstalliert.
    Added,
    /// Weder installiert noch im Katalog.
    NotAvailable,
}

/// Ein Spezialist (z. B. Sicherheits- oder Datenbank-Review), den der
/// Ablauf zusätzlich einsetzen soll.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentNeed {
    pub role: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Subtask {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub acceptance: Vec<String>,
    /// Indizes (ab 1) der Teilaufgaben, die vorher fertig sein müssen.
    #[serde(default)]
    pub depends_on: Vec<usize>,
    #[serde(default = "default_hours")]
    pub estimate_hours: f32,
    /// Einfach genug für ein kleineres Modell (ADR-0137). Danach fragt nur „Mein
    /// Produkt“.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub routine: bool,
}

fn default_hours() -> f32 {
    4.0
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    #[default]
    Small,
    Large,
}

/// Was der Agent nach der Erkundung als JSON liefert.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResearchReport {
    /// Kurzer Titel des Features.
    #[serde(default)]
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub relevant_files: Vec<String>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub skills: Vec<SkillNeed>,
    #[serde(default)]
    pub agents: Vec<AgentNeed>,
    #[serde(default)]
    pub subtasks: Vec<Subtask>,
    #[serde(default)]
    pub risks: Vec<String>,
    #[serde(default)]
    pub questions: Vec<String>,
    #[serde(default)]
    pub scope: Scope,
}

/// Wie es weitergeht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Route {
    /// Direkt im geführten Ablauf bauen.
    Direct,
    /// Als Phase mit Aufgaben in die Roadmap, dann Aufgabe für Aufgabe bauen.
    Roadmap,
}

/// Liest den JSON-Bericht aus der Antwort des Agenten: bevorzugt aus einem
/// `json`-Codeblock, sonst das erste vollständige JSON-Objekt.
pub fn parse_report(text: &str) -> Result<ResearchReport, String> {
    let candidates = fenced_blocks(text)
        .into_iter()
        .chain(first_object(text))
        .collect::<Vec<_>>();
    let mut last_err = "Der Agent hat keinen Bericht im JSON-Format geliefert.".to_string();
    for candidate in candidates {
        match serde_json::from_str::<ResearchReport>(&candidate) {
            Ok(report) if !report.summary.trim().is_empty() => return Ok(report),
            Ok(_) => last_err = "Der Bericht des Agenten hat keine Zusammenfassung.".into(),
            Err(err) => last_err = format!("Der Bericht des Agenten war nicht lesbar: {err}"),
        }
    }
    Err(last_err)
}

pub(crate) fn fenced_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        let Some(newline) = after.find('\n') else {
            break;
        };
        let lang = after[..newline].trim();
        let body = &after[newline + 1..];
        let Some(end) = body.find("```") else { break };
        if lang.is_empty() || lang.eq_ignore_ascii_case("json") {
            blocks.push(body[..end].trim().to_string());
        }
        rest = &body[end + 3..];
    }
    blocks
}

/// Erstes ausgeglichenes `{…}` (beachtet Zeichenketten).
pub(crate) fn first_object(text: &str) -> Option<String> {
    let start = text.find('{')?;
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (i, c) in text[start..].char_indices() {
        if in_str {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[start..start + i + 1].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

impl ResearchReport {
    /// Devwerft prüft den Bericht gegen den Bestand: Dateien, die es nicht
    /// gibt, fallen weg; Bibliotheken und Skills bekommen ihren Stand.
    /// Abhängigkeiten zwischen Teilaufgaben, die ins Leere zeigen oder
    /// rückwärts laufen würden, werden entfernt.
    pub fn assess(&mut self, root: &Path, inventory: &Inventory) {
        self.relevant_files.retain(|f| {
            let rel = f.trim().trim_start_matches("./");
            !rel.is_empty() && !rel.contains("..") && root.join(rel).exists()
        });
        self.relevant_files.dedup();
        for lib in &mut self.libraries {
            lib.present = inventory.has_dependency(&lib.name);
        }
        self.libraries.retain(|l| !l.name.trim().is_empty());
        for skill in &mut self.skills {
            let name = skill_name(&skill.name);
            skill.state = if inventory
                .skills_installed
                .iter()
                .any(|s| skill_name(s) == name)
            {
                SkillState::Installed
            } else if inventory
                .skills_available
                .iter()
                .any(|s| skill_name(s) == name)
            {
                SkillState::Missing
            } else {
                SkillState::NotAvailable
            };
        }
        self.subtasks.retain(|t| !t.title.trim().is_empty());
        for (i, task) in self.subtasks.iter_mut().enumerate() {
            let own = i + 1;
            task.depends_on.retain(|d| *d >= 1 && *d < own);
            task.depends_on.dedup();
            if !(0.5..=200.0).contains(&task.estimate_hours) {
                task.estimate_hours = default_hours();
            }
        }
        if self.title.trim().is_empty() {
            self.title = self
                .summary
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(60)
                .collect();
        }
    }

    /// Kleines Feature direkt bauen, großes in die Roadmap.
    pub fn route(&self) -> Route {
        if self.scope == Scope::Large || self.subtasks.len() > DIRECT_MAX_SUBTASKS {
            Route::Roadmap
        } else {
            Route::Direct
        }
    }

    /// Skills, die Devwerft nachinstallieren soll.
    pub fn missing_skills(&self) -> Vec<String> {
        self.skills
            .iter()
            .filter(|s| s.state == SkillState::Missing)
            .map(|s| skill_name(&s.name).to_string())
            .collect()
    }

    /// Kontext für den geführten Ablauf (englisch wie die übrigen Aufträge).
    pub fn flow_context(&self) -> String {
        let mut text =
            String::from("Research results (Devwerft verified them against the repository):\n");
        text.push_str(&format!("Summary: {}\n", self.summary.trim()));
        list(
            &mut text,
            "Relevant files",
            self.relevant_files.iter().cloned(),
        );
        list(
            &mut text,
            "Libraries",
            self.libraries.iter().map(|l| {
                let state = if l.present {
                    "already a dependency"
                } else {
                    "new"
                };
                format!("{} ({state}){}", l.name, reason(&l.reason))
            }),
        );
        list(
            &mut text,
            "Use these installed skills",
            self.skills
                .iter()
                .filter(|s| matches!(s.state, SkillState::Installed | SkillState::Added))
                .map(|s| format!("{}{}", skill_name(&s.name), reason(&s.reason))),
        );
        list(
            &mut text,
            "Involve these specialist agents",
            self.agents
                .iter()
                .map(|a| format!("{}{}", a.role, reason(&a.reason))),
        );
        list(
            &mut text,
            "Sub-tasks",
            self.subtasks
                .iter()
                .enumerate()
                .map(|(i, t)| format!("{}. {}", i + 1, t.title)),
        );
        list(&mut text, "Risks", self.risks.iter().cloned());
        list(
            &mut text,
            "Open questions (decide sensibly, note the decision)",
            self.questions.iter().cloned(),
        );
        text
    }
}

fn reason(text: &str) -> String {
    if text.trim().is_empty() {
        String::new()
    } else {
        format!(": {}", text.trim())
    }
}

fn list(text: &mut String, title: &str, items: impl Iterator<Item = String>) {
    let items: Vec<String> = items.collect();
    if items.is_empty() {
        return;
    }
    text.push_str(&format!("{title}:\n"));
    for item in items {
        text.push_str(&format!("- {item}\n"));
    }
}

/// `skill:api-design` und `api-design` sind derselbe Skill.
pub(crate) fn skill_name(id: &str) -> &str {
    let id = id.trim();
    id.strip_prefix("skill:").unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> &'static str {
        r#"Hier mein Ergebnis.
```json
{"title":"Suche","summary":"Volltextsuche über alle Repos.",
 "relevant_files":["src/lib.rs","./README.md","gibt/es/nicht.rs","../geheim"],
 "libraries":[{"name":"serde_json","ecosystem":"cargo"},{"name":"tantivy","reason":"Index"}],
 "skills":[{"name":"skill:tdd-workflow"},{"name":"api-design"},{"name":"erfunden"}],
 "agents":[{"role":"security-reviewer","reason":"Eingaben"}],
 "subtasks":[{"title":"Index"},{"title":"Suche","depends_on":[1,2,9]},{"title":" "},{"title":"UI","depends_on":[0,2],"estimate_hours":0}],
 "scope":"small"}
```"#
    }

    #[test]
    fn bericht_aus_json_block() {
        let report = parse_report(sample()).unwrap();
        assert_eq!(report.title, "Suche");
        assert_eq!(report.subtasks.len(), 4);
    }

    #[test]
    fn bericht_ohne_block_und_fehler() {
        let report = parse_report(r#"Ok: {"summary":"a {b} \"c\"","subtasks":[]} danach"#).unwrap();
        assert_eq!(report.summary, "a {b} \"c\"");
        assert!(parse_report("nichts").is_err());
        assert!(
            parse_report(
                r#"```json
{"summary":"  "}
```"#
            )
            .unwrap_err()
            .contains("Zusammenfassung")
        );
        assert!(
            parse_report("```json\n{kaputt\n```")
                .unwrap_err()
                .contains("nicht lesbar")
        );
    }

    #[test]
    fn devwerft_prueft_gegen_den_bestand() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/lib.rs"), "").unwrap();
        std::fs::write(dir.path().join("README.md"), "").unwrap();
        let mut inv = Inventory {
            skills_installed: vec!["tdd-workflow".into()],
            skills_available: vec!["skill:api-design".into(), "skill:tdd-workflow".into()],
            ..Default::default()
        };
        inv.dependencies.insert("serde-json".into());

        let mut report = parse_report(sample()).unwrap();
        report.assess(dir.path(), &inv);
        assert_eq!(report.relevant_files, ["src/lib.rs", "./README.md"]);
        assert!(report.libraries[0].present);
        assert!(!report.libraries[1].present);
        let states: Vec<_> = report.skills.iter().map(|s| s.state).collect();
        assert_eq!(
            states,
            [
                SkillState::Installed,
                SkillState::Missing,
                SkillState::NotAvailable
            ]
        );
        assert_eq!(report.missing_skills(), ["api-design"]);
        assert_eq!(report.subtasks.len(), 3);
        assert_eq!(report.subtasks[1].depends_on, [1]);
        assert_eq!(report.subtasks[2].depends_on, [2]);
        assert_eq!(report.subtasks[2].estimate_hours, 4.0);
        assert_eq!(report.route(), Route::Direct);

        let ctx = report.flow_context();
        assert!(ctx.contains("tantivy (new): Index"));
        assert!(ctx.contains("serde_json (already a dependency)"));
        assert!(ctx.contains("- tdd-workflow"));
        assert!(!ctx.contains("erfunden"));
        assert!(ctx.contains("security-reviewer: Eingaben"));
    }

    #[test]
    fn gross_geht_in_die_roadmap() {
        let mut report = ResearchReport {
            summary: "x".into(),
            ..Default::default()
        };
        report.subtasks = (0..4)
            .map(|i| Subtask {
                title: format!("T{i}"),
                ..Default::default()
            })
            .collect();
        assert_eq!(report.route(), Route::Roadmap);
        report.subtasks.truncate(1);
        report.scope = Scope::Large;
        assert_eq!(report.route(), Route::Roadmap);
        report.scope = Scope::Small;
        assert_eq!(report.route(), Route::Direct);
    }

    #[test]
    fn titel_aus_zusammenfassung() {
        let mut report = ResearchReport {
            summary: "Erste Zeile\nzweite".into(),
            ..Default::default()
        };
        report.assess(Path::new("/"), &Inventory::default());
        assert_eq!(report.title, "Erste Zeile");
    }
}
