//! Ablauf der Forschung: Bestand aufnehmen → Wissen abfragen → Agent erkundet
//! (nur lesend) → Devwerft prüft und entscheidet.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use super::inventory::Inventory;
use super::knowledge::{Knowledge, KnowledgeHit};
use super::prompts;
use super::report::{ResearchReport, Route, SkillState, parse_report};
use crate::flow::{
    Agent, AgentStep, FlowError, IssueBrief, LinkedIssue, Phase as FlowPhase, PhaseState,
};
use crate::foreign::{Hidden, Source, clean, clean_line};

/// Wissenstreffer, die höchstens in den Auftrag gehen.
pub const KNOWLEDGE_HITS: usize = 6;

/// Skills des gewählten Agenten (über `ecc-universal`, ADR-0007).
pub trait SkillSource {
    /// Alle Skills aus dem Katalog mit Installationsstand.
    fn overview(&self) -> Result<Vec<(String, bool)>, String>;
    fn install(&self, name: &str) -> Result<(), String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResearchStep {
    Inventory,
    Knowledge,
    Explore,
    Decide,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ResearchEvent {
    Step {
        step: ResearchStep,
        state: PhaseState,
        detail: String,
    },
    Activity {
        tool: String,
        detail: String,
    },
    Knowledge {
        source: String,
        hits: Vec<KnowledgeHit>,
    },
    Report {
        report: Box<ResearchReport>,
        route: Route,
        /// Fertiger Kontext für den geführten Ablauf.
        context: String,
    },
    /// Was in Issue oder Wissen versteckt war und deshalb nicht zum Agenten ging.
    Hidden {
        items: Vec<Hidden>,
    },
    /// Schluss der Forschung; sendet die Oberflächen-Schicht.
    Finished {
        success: bool,
        summary: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResearchOutcome {
    pub report: ResearchReport,
    pub route: Route,
}

pub struct Research<'a> {
    pub agent: &'a mut dyn Agent,
    pub root: &'a Path,
    pub knowledge: Option<&'a dyn Knowledge>,
    pub skills: Option<&'a dyn SkillSource>,
    /// Fehlende Skills selbst nachinstallieren.
    pub install_skills: bool,
    /// Verknüpftes Issue. Sein Text ist fremd und gehört nicht ins Ziel
    /// (ADR-0046).
    pub issue: Option<&'a LinkedIssue>,
    pub cancel: &'a AtomicBool,
}

impl Research<'_> {
    pub fn run(
        self,
        goal: &str,
        emit: &mut dyn FnMut(ResearchEvent),
    ) -> Result<ResearchOutcome, FlowError> {
        let goal = goal.trim();
        let mut step = ResearchStep::Inventory;
        let result = self.steps(goal, &mut step, emit);
        if let Err(err) = &result {
            emit(ResearchEvent::Step {
                step,
                state: PhaseState::Failed,
                detail: err.to_string(),
            });
        }
        result
    }

    fn steps(
        self,
        goal: &str,
        current: &mut ResearchStep,
        emit: &mut dyn FnMut(ResearchEvent),
    ) -> Result<ResearchOutcome, FlowError> {
        let Research {
            agent,
            root,
            knowledge,
            skills,
            install_skills,
            issue,
            cancel,
        } = self;
        let issue = issue.map(|issue| IssueBrief::new(goal, issue));
        let mut hidden = Vec::new();
        // Gesucht wird mit kurzen Worten, der Auftrag bekommt das ganze Issue.
        let (goal, query) = match &issue {
            Some(issue) => {
                hidden.clone_from(&issue.hidden);
                (issue.goal.as_str(), issue.plain())
            }
            None => (goal, goal.to_string()),
        };
        let cancelled = || {
            if cancel.load(Ordering::Relaxed) {
                Err(FlowError::Cancelled)
            } else {
                Ok(())
            }
        };
        let mut begin = |step: ResearchStep, emit: &mut dyn FnMut(ResearchEvent)| {
            *current = step;
            emit(ResearchEvent::Step {
                step,
                state: PhaseState::Running,
                detail: String::new(),
            });
        };
        let done = |step: ResearchStep,
                    state: PhaseState,
                    detail: String,
                    emit: &mut dyn FnMut(ResearchEvent)| {
            emit(ResearchEvent::Step {
                step,
                state,
                detail,
            });
        };

        // 1. Bestand aufnehmen.
        begin(ResearchStep::Inventory, emit);
        if goal.is_empty() {
            return Err(FlowError::Agent(
                "Beschreibe zuerst, was entstehen soll.".into(),
            ));
        }
        let mut inventory = Inventory::collect(root);
        let mut skill_note = String::new();
        if let Some(skills) = skills {
            match skills.overview() {
                Ok(list) => {
                    for (name, installed) in list {
                        let name = super::report::skill_name(&name).to_string();
                        if installed {
                            inventory.skills_installed.push(name);
                        } else {
                            inventory.skills_available.push(name);
                        }
                    }
                    skill_note = format!(" · {} Skills aktiv", inventory.skills_installed.len());
                }
                Err(_) => skill_note = " · Skills nicht lesbar".into(),
            }
        }
        let stacks = if inventory.stacks.is_empty() {
            "kein Paketmanifest".to_string()
        } else {
            inventory.stacks.join(", ")
        };
        done(
            ResearchStep::Inventory,
            PhaseState::Done,
            format!(
                "{stacks} · {} Abhängigkeiten · {} Dokumente{skill_note}",
                inventory.dependencies.len(),
                inventory.docs.len()
            ),
            emit,
        );
        cancelled()?;

        // 2. Wissen aus dem Ludmanager (nur mit Abo).
        begin(ResearchStep::Knowledge, emit);
        let mut hits = Vec::new();
        match knowledge {
            None => done(
                ResearchStep::Knowledge,
                PhaseState::Skipped,
                "Ludmanager nicht verbunden (nur mit Abo)".into(),
                emit,
            ),
            Some(source) => match source.search(&query, KNOWLEDGE_HITS) {
                Ok(mut found) => {
                    for hit in &mut found {
                        hit.title = clean_line(Source::Knowledge, &hit.title).collect(&mut hidden);
                        hit.snippet = clean(Source::Knowledge, &hit.snippet).collect(&mut hidden);
                    }
                    let detail = match found.len() {
                        0 => format!("{}: nichts Passendes gefunden", source.label()),
                        1 => format!("{}: 1 Eintrag gefunden", source.label()),
                        n => format!("{}: {n} Einträge gefunden", source.label()),
                    };
                    emit(ResearchEvent::Knowledge {
                        source: source.label().to_string(),
                        hits: found.clone(),
                    });
                    hits = found;
                    done(ResearchStep::Knowledge, PhaseState::Done, detail, emit);
                }
                // Ohne Wissen geht es weiter; die Forschung hängt nicht daran.
                Err(reason) => done(ResearchStep::Knowledge, PhaseState::Skipped, reason, emit),
            },
        }
        if !hidden.is_empty() {
            emit(ResearchEvent::Hidden { items: hidden });
        }
        cancelled()?;

        // 3. Der Agent erkundet Code und Doku, ohne etwas zu ändern.
        begin(ResearchStep::Explore, emit);
        let mut ask = |prompt: String, emit: &mut dyn FnMut(ResearchEvent)| {
            let step = AgentStep {
                phase: FlowPhase::Plan,
                prompt,
                read_only: true,
            };
            agent.run(&step, &mut |tool, detail| {
                emit(ResearchEvent::Activity {
                    tool: tool.to_string(),
                    detail: detail.to_string(),
                })
            })
        };
        let reply = ask(prompts::research(goal, &inventory, &hits), emit)?;
        if !reply.success {
            return Err(FlowError::Agent(if reply.summary.trim().is_empty() {
                "Der Agent hat die Erkundung abgebrochen.".into()
            } else {
                reply.summary
            }));
        }
        cancelled()?;
        let mut report = match parse_report(&reply.summary) {
            Ok(report) => report,
            Err(reason) => {
                // Eine zweite Runde nur für das Format.
                let again = ask(prompts::research_format(&reason), emit)?;
                cancelled()?;
                parse_report(&again.summary).map_err(FlowError::Agent)?
            }
        };
        done(
            ResearchStep::Explore,
            PhaseState::Done,
            first_line(&report.summary),
            emit,
        );

        // 4. Devwerft prüft und entscheidet.
        begin(ResearchStep::Decide, emit);
        report.assess(root, &inventory);
        let mut added = 0;
        if install_skills && let Some(skills) = skills {
            for name in report.missing_skills() {
                cancelled()?;
                if skills.install(&name).is_ok() {
                    added += 1;
                    for s in report
                        .skills
                        .iter_mut()
                        .filter(|s| super::report::skill_name(&s.name) == name)
                    {
                        s.state = SkillState::Added;
                    }
                }
            }
        }
        let route = report.route();
        let new_libs = report.libraries.iter().filter(|l| !l.present).count();
        let mut parts = vec![match route {
            Route::Direct => format!(
                "Direkt bauen · {} Teilaufgabe{}",
                report.subtasks.len().max(1),
                if report.subtasks.len() > 1 { "n" } else { "" }
            ),
            Route::Roadmap => format!("In die Roadmap · {} Aufgaben", report.subtasks.len()),
        }];
        if new_libs > 0 {
            parts.push(format!(
                "{new_libs} neue Bibliothek{}",
                if new_libs > 1 { "en" } else { "" }
            ));
        }
        if added > 0 {
            parts.push(format!(
                "{added} Skill{} nachinstalliert",
                if added > 1 { "s" } else { "" }
            ));
        }
        emit(ResearchEvent::Report {
            context: report.flow_context(),
            report: Box::new(report.clone()),
            route,
        });
        done(
            ResearchStep::Decide,
            PhaseState::Done,
            parts.join(" · "),
            emit,
        );
        Ok(ResearchOutcome { report, route })
    }
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    let short: String = line.chars().take(140).collect();
    if line.chars().count() > 140 {
        format!("{short}…")
    } else {
        short
    }
}
