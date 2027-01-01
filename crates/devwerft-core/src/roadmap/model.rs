//! Datenmodell einer Projekt-Roadmap.
//!
//! Eine Roadmap gehört zu genau einem Repository und liegt dort unter
//! `.devwerft/roadmap.json` (siehe [`super::store`]). Sie besteht aus Zielen mit
//! Zeitrahmen, Meilensteinen und Aufgaben mit Abhängigkeiten.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::RoadmapError;

/// Aktuelle Version des Dateiformats.
pub const SCHEMA_VERSION: u32 = 1;

/// Eine Roadmap im Aufbau einer bewährten Kunden-Roadmap: Ziele und Eckdaten, Stufen (Go-Lives),
/// Bahnen (Arbeitsstränge), Phasen mit Lieferumfang, Umsetzung und Abnahme,
/// Meilensteine, offene Fragen, Risiken, Anforderungen und Leitlinien.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Roadmap {
    pub schema: u32,
    pub meta: Meta,
    /// Beginn der Planung.
    pub start: NaiveDate,
    /// Spätester Endtermin (optional).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<NaiveDate>,
    /// Verfügbare Arbeitszeit, Grundlage für realistische Termine.
    #[serde(default)]
    pub capacity: Capacity,
    /// Zeiträume ohne Arbeit, z. B. Weihnachtspause oder Urlaub.
    #[serde(default)]
    pub pauses: Vec<Pause>,
    /// Ziele mit Terminen (oben in der Roadmap als Karten).
    #[serde(default)]
    pub goals: Vec<Goal>,
    /// Arbeitsstränge, die im Zeitplan als Zeilen erscheinen.
    #[serde(default)]
    pub lanes: Vec<Lane>,
    /// Stufen bzw. Releases, die Phasen bündeln.
    #[serde(default)]
    pub stages: Vec<Stage>,
    pub phases: Vec<Phase>,
    /// Einzelne, nachverfolgbare Arbeitsschritte. Jede Aufgabe gehört zu einer Phase.
    pub tasks: Vec<Task>,
    /// Prüfpunkte und Go-Lives mit Datum.
    #[serde(default)]
    pub milestones: Vec<Gate>,
    /// Offene Fragen und getroffene Entscheidungen.
    #[serde(default)]
    pub decisions: Vec<Decision>,
    #[serde(default)]
    pub risks: Vec<Risk>,
    /// Anforderungskatalog, gruppiert, je Punkt mit Zuordnung zu einer Stufe.
    #[serde(default)]
    pub requirements: Vec<RequirementGroup>,
    /// Leitlinien, nach denen gebaut wird.
    #[serde(default)]
    pub guardrails: Vec<Guardrail>,
    #[serde(default)]
    pub sources: Vec<String>,
    /// Eckdaten, die oben neben den Zielen stehen (z. B. „Arbeitswochen bis Stufe 1“).
    /// Leer heißt: Devwerft rechnet sie beim Export selbst aus.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<Fact>,
    /// Abschnitte und Beschriftungen einer importierten Roadmap-Vorlage, die
    /// Devwerft nicht selbst auswertet (z. B. ein Datenmodell). Sie werden beim
    /// Export unverändert zurückgeschrieben.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub presentation: serde_json::Map<String, serde_json::Value>,
    /// Nachvollziehbarer Verlauf aller Änderungen am Plan.
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Meta {
    pub title: String,
    /// Kleine Zeile über dem Titel, z. B. „Roadmap · Firma · Bereich“.
    #[serde(default)]
    pub eyebrow: String,
    /// Ein Absatz, worum es geht und wann was live geht.
    #[serde(default)]
    pub subtitle: String,
    /// z. B. „Entwurf 3“.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub owner: String,
    /// Annahmen, unter denen die Termine gelten.
    #[serde(default)]
    pub note: String,
    /// Wann die Roadmap zuletzt fachlich überarbeitet wurde.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub label: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pause {
    pub label: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Goal {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    /// Was zu diesem Termin erreicht ist und woran man es misst.
    #[serde(default)]
    pub detail: String,
    /// Hervorgehobenes Hauptziel.
    #[serde(default)]
    pub primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Capacity {
    /// Netto-Stunden pro Woche für dieses Projekt.
    pub hours_per_week: f32,
    /// Arbeitstage pro Woche (ab Montag).
    pub days_per_week: u8,
    /// Zeitpuffer für Unvorhergesehenes, z. B. `0.2` für 20 %.
    pub buffer: f32,
}

impl Default for Capacity {
    fn default() -> Self {
        Self {
            hours_per_week: 20.0,
            days_per_week: 5,
            buffer: 0.2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stage {
    pub id: u32,
    /// Kurzform, z. B. „Stufe 1“.
    pub short: String,
    /// Langform, z. B. „Stufe 1 · Go-Live Mo 18.01.2027“.
    #[serde(default)]
    pub label: String,
    /// Geplanter Go-Live dieser Stufe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PhaseKind {
    /// Bauen.
    #[default]
    Work,
    /// Test und Abnahme.
    Test,
    /// Begleitung nach einem Go-Live.
    Support,
    /// Recht und Verträge.
    Legal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Phase {
    pub id: String,
    pub name: String,
    /// Kurzname für den Zeitplan-Balken.
    #[serde(default)]
    pub short: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<u32>,
    #[serde(default)]
    pub kind: PhaseKind,
    /// Ein Satz: was nach dieser Phase nachweisbar funktioniert.
    pub goal: String,
    /// Lieferumfang.
    #[serde(default)]
    pub deliverables: Vec<String>,
    /// „Fertig, wenn“: Abnahmekriterien der Phase.
    #[serde(default)]
    pub done_when: Vec<String>,
    /// Phasen, die vorher fertig sein müssen.
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// Abhängigkeiten und Hinweise als Text (Zulieferungen, Annahmen).
    #[serde(default)]
    pub notes: Vec<String>,
    /// Geplanter Zeitraum. Wird bei der Terminrechnung gesetzt, außer `fixed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<NaiveDate>,
    /// Termine sind vorgegeben (z. B. ein Workshop) und werden nicht verschoben.
    #[serde(default)]
    pub fixed: bool,
}

impl Phase {
    pub fn new(id: &str, name: &str, goal: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            short: String::new(),
            lane: None,
            stage: None,
            kind: PhaseKind::Work,
            goal: goal.into(),
            deliverables: Vec::new(),
            done_when: Vec::new(),
            depends_on: Vec::new(),
            notes: Vec::new(),
            from: None,
            to: None,
            fixed: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GateKind {
    #[default]
    Gate,
    GoLive,
}

/// Ein Meilenstein im Sinne der Vorlage: Datum plus prüfbare Aussage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gate {
    pub date: NaiveDate,
    pub label: String,
    #[serde(default)]
    pub kind: GateKind,
    /// Phase, deren Ende diesen Meilenstein bestimmt (dann rechnet Devwerft das Datum).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub question: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<NaiveDate>,
    /// Was davon abhängt.
    #[serde(default)]
    pub impact: String,
    /// Antwort, sobald entschieden.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Risk {
    pub risk: String,
    pub probability: Level,
    pub impact: Level,
    #[serde(default)]
    pub mitigation: String,
    #[serde(default)]
    pub owner: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequirementGroup {
    pub title: String,
    pub items: Vec<Requirement>,
}

/// Wo eine Anforderung eingeplant ist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "stage")]
pub enum Placement {
    Stage(u32),
    Ongoing,
    Later,
    Clarify,
    OutOfScope,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Requirement {
    pub text: String,
    pub placement: Placement,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Guardrail {
    pub title: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Open,
    InProgress,
    Done,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    High,
    #[default]
    Normal,
    Low,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    /// Phase, zu der die Aufgabe gehört.
    pub phase: String,
    /// Übergeordnete Aufgabe. Aufgaben mit Unteraufgaben sind Sammelpunkte:
    /// Ihr Aufwand und Status ergeben sich aus den Unteraufgaben.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Prüfbare Abnahmekriterien.
    #[serde(default)]
    pub acceptance: Vec<String>,
    /// Geschätzter Aufwand in Stunden.
    pub estimate_hours: f32,
    #[serde(default)]
    pub depends_on: Vec<String>,
    /// Einfach genug für ein kleineres Modell, sagt der Plan (ADR-0137).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub routine: bool,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub status: TaskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<NaiveDate>,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
}

impl Task {
    pub fn new(id: &str, phase: &str, title: &str, estimate_hours: f32) -> Self {
        Self {
            id: id.into(),
            phase: phase.into(),
            parent: None,
            title: title.into(),
            description: String::new(),
            acceptance: Vec::new(),
            estimate_hours,
            depends_on: Vec::new(),
            routine: false,
            priority: Priority::Normal,
            status: TaskStatus::Open,
            branch: None,
            blocked_reason: None,
            started: None,
            finished: None,
            evidence: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Commit,
    PullRequest,
    Manual,
}

/// Beleg dafür, dass an einer Aufgabe gearbeitet wurde oder sie fertig ist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub kind: EvidenceKind,
    /// Commit-Hash, PR-URL oder freier Text.
    pub reference: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub date: NaiveDate,
    pub text: String,
}

impl Roadmap {
    pub fn new(title: &str, start: NaiveDate) -> Self {
        Self {
            schema: SCHEMA_VERSION,
            meta: Meta {
                title: title.into(),
                ..Meta::default()
            },
            start,
            deadline: None,
            capacity: Capacity::default(),
            pauses: Vec::new(),
            goals: Vec::new(),
            lanes: Vec::new(),
            stages: Vec::new(),
            phases: Vec::new(),
            tasks: Vec::new(),
            milestones: Vec::new(),
            decisions: Vec::new(),
            risks: Vec::new(),
            requirements: Vec::new(),
            guardrails: Vec::new(),
            sources: Vec::new(),
            facts: Vec::new(),
            presentation: serde_json::Map::new(),
            history: Vec::new(),
        }
    }

    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn task_mut(&mut self, id: &str) -> Result<&mut Task, RoadmapError> {
        self.tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| RoadmapError::UnknownTask(id.into()))
    }

    /// Hat die Aufgabe Unteraufgaben?
    pub fn is_container(&self, id: &str) -> bool {
        self.tasks.iter().any(|t| t.parent.as_deref() == Some(id))
    }

    /// Direkte Unteraufgaben.
    pub fn children(&self, id: &str) -> impl Iterator<Item = &Task> {
        self.tasks
            .iter()
            .filter(move |t| t.parent.as_deref() == Some(id))
    }

    /// Aufgaben ohne Unteraufgaben: nur sie werden geplant und bearbeitet.
    pub fn leaves(&self) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(|t| !self.is_container(&t.id))
    }

    /// Status eines Sammelpunkts aus seinen Unteraufgaben (rekursiv).
    pub fn rolled_status(&self, id: &str) -> TaskStatus {
        let leaves: Vec<TaskStatus> = self.leaves_under(id).map(|t| t.status).collect();
        if leaves.is_empty() {
            return self.task(id).map(|t| t.status).unwrap_or_default();
        }
        if leaves.iter().all(|s| *s == TaskStatus::Done) {
            TaskStatus::Done
        } else if leaves.contains(&TaskStatus::Blocked) {
            TaskStatus::Blocked
        } else if leaves
            .iter()
            .any(|s| matches!(s, TaskStatus::InProgress | TaskStatus::Done))
        {
            TaskStatus::InProgress
        } else {
            TaskStatus::Open
        }
    }

    /// Alle Blatt-Aufgaben unterhalb von `id` (ohne `id` selbst).
    pub fn leaves_under<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Task> + 'a {
        self.leaves()
            .filter(move |t| self.ancestors(&t.id).any(|a| a == id))
    }

    /// Abhängigkeiten einer Aufgabe auf Ebene der Blatt-Aufgaben: eigene und
    /// geerbte (von übergeordneten Aufgaben); Sammelpunkte werden in ihre
    /// Blätter aufgelöst.
    pub fn effective_deps(&self, id: &str) -> Vec<String> {
        let mut raw: Vec<&str> = Vec::new();
        if let Some(t) = self.task(id) {
            raw.extend(t.depends_on.iter().map(String::as_str));
        }
        for a in self.ancestors(id) {
            if let Some(t) = self.task(a) {
                raw.extend(t.depends_on.iter().map(String::as_str));
            }
        }
        let mut out: Vec<String> = Vec::new();
        for dep in raw {
            if self.is_container(dep) {
                out.extend(self.leaves_under(dep).map(|t| t.id.clone()));
            } else {
                out.push(dep.to_string());
            }
        }
        out.sort();
        out.dedup();
        out
    }

    /// Blatt-Aufgaben in einer Reihenfolge, die alle (auch geerbten)
    /// Abhängigkeiten einhält; bei Gleichstand nach Phase und Dateireihenfolge.
    pub fn leaf_order(&self) -> Result<Vec<String>, RoadmapError> {
        let len = self.tasks.len();
        let deps: Vec<(usize, Vec<String>)> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| !self.is_container(&t.id))
            .map(|(i, t)| (i, self.effective_deps(&t.id)))
            .collect();
        let nodes: Vec<(&str, &[String], usize)> = deps
            .iter()
            .map(|(i, d)| {
                let t = &self.tasks[*i];
                let rank = self.phase_index(&t.phase).saturating_mul(len + 1) + i;
                (t.id.as_str(), d.as_slice(), rank)
            })
            .collect();
        toposort(&nodes, "Aufgaben")
    }

    /// Kette der übergeordneten Aufgaben, vom direkten Elternteil aufwärts.
    pub fn ancestors<'a>(&'a self, id: &str) -> impl Iterator<Item = &'a str> + 'a {
        let mut current = self.task(id).and_then(|t| t.parent.as_deref());
        let mut steps = 0;
        std::iter::from_fn(move || {
            let here = current?;
            steps += 1;
            if steps > self.tasks.len() {
                return None;
            }
            current = self.task(here).and_then(|t| t.parent.as_deref());
            Some(here)
        })
    }

    pub fn phase(&self, id: &str) -> Option<&Phase> {
        self.phases.iter().find(|p| p.id == id)
    }

    pub fn stage(&self, id: u32) -> Option<&Stage> {
        self.stages.iter().find(|s| s.id == id)
    }

    /// Position der Phase in der geplanten Reihenfolge.
    pub fn phase_index(&self, id: &str) -> usize {
        self.phases
            .iter()
            .position(|p| p.id == id)
            .unwrap_or(usize::MAX)
    }

    pub fn log(&mut self, date: NaiveDate, text: impl Into<String>) {
        self.history.push(HistoryEntry {
            date,
            text: text.into(),
        });
    }

    /// Prüft, ob die Roadmap in sich stimmig ist: eindeutige IDs, bekannte
    /// Verweise, keine Kreise in Abhängigkeiten, sinnvolle Zeiten und Schätzungen.
    pub fn validate(&self) -> Result<(), RoadmapError> {
        if self.schema > SCHEMA_VERSION {
            return Err(RoadmapError::UnsupportedSchema(self.schema));
        }
        let capacity = &self.capacity;
        if !in_range(
            capacity.hours_per_week,
            MIN_HOURS_PER_WEEK,
            MAX_HOURS_PER_WEEK,
        ) || !(1..=7).contains(&capacity.days_per_week)
            || !(0.0..=1.0).contains(&capacity.buffer)
        {
            return Err(invalid("Die verfügbare Arbeitszeit ist ungültig"));
        }
        if self.deadline.is_some_and(|d| d < self.start) {
            return Err(invalid("Das Enddatum liegt vor dem Start"));
        }
        for p in &self.pauses {
            if p.to < p.from {
                return Err(invalid(format!(
                    "Pause {:?} endet vor ihrem Beginn",
                    p.label
                )));
            }
        }

        let lanes = unique(self.lanes.iter().map(|l| l.id.as_str()), "Bahn")?;
        let mut stages = HashSet::new();
        for s in &self.stages {
            if !stages.insert(s.id) {
                return Err(invalid(format!("Stufe {} ist doppelt", s.id)));
            }
        }
        let phases = unique(self.phases.iter().map(|p| p.id.as_str()), "Phasen")?;
        for p in &self.phases {
            if let Some(lane) = &p.lane
                && !lanes.contains(lane.as_str())
            {
                return Err(invalid(format!(
                    "Phase {} liegt auf unbekannter Bahn {lane}",
                    p.id
                )));
            }
            if let Some(stage) = p.stage
                && !stages.contains(&stage)
            {
                return Err(invalid(format!(
                    "Phase {} gehört zu unbekannter Stufe {stage}",
                    p.id
                )));
            }
            if let (Some(from), Some(to)) = (p.from, p.to)
                && to < from
            {
                return Err(invalid(format!("Phase {} endet vor ihrem Beginn", p.id)));
            }
            if p.fixed && (p.from.is_none() || p.to.is_none()) {
                return Err(invalid(format!(
                    "Phase {} hat feste Termine, aber keinen Zeitraum",
                    p.id
                )));
            }
            for dep in &p.depends_on {
                if dep == &p.id || !phases.contains(dep.as_str()) {
                    return Err(invalid(format!(
                        "Phase {} hängt von unbekannter Phase {dep} ab",
                        p.id
                    )));
                }
            }
        }
        for g in &self.milestones {
            if let Some(phase) = &g.phase
                && !phases.contains(phase.as_str())
            {
                return Err(invalid(format!(
                    "Meilenstein {:?} verweist auf unbekannte Phase {phase}",
                    g.label
                )));
            }
        }
        for group in &self.requirements {
            for item in &group.items {
                if let Placement::Stage(stage) = item.placement
                    && !stages.contains(&stage)
                {
                    return Err(invalid(format!(
                        "Anforderung {:?} gehört zu unbekannter Stufe {stage}",
                        item.text
                    )));
                }
            }
        }

        let tasks = unique(self.tasks.iter().map(|t| t.id.as_str()), "Aufgaben")?;
        for t in &self.tasks {
            if !phases.contains(t.phase.as_str()) {
                return Err(invalid(format!(
                    "Aufgabe {} verweist auf unbekannte Phase {}",
                    t.id, t.phase
                )));
            }
            if let Some(parent) = &t.parent {
                let Some(p) = self.task(parent) else {
                    return Err(invalid(format!(
                        "Aufgabe {} hat unbekannte übergeordnete Aufgabe {parent}",
                        t.id
                    )));
                };
                if p.phase != t.phase {
                    return Err(invalid(format!(
                        "Aufgabe {} liegt in einer anderen Phase als {parent}",
                        t.id
                    )));
                }
                if self.ancestors(&t.id).any(|a| a == t.id) || parent == &t.id {
                    return Err(invalid(format!(
                        "Aufgabe {} ist sich selbst untergeordnet",
                        t.id
                    )));
                }
            }
            if !in_range(t.estimate_hours, MIN_ESTIMATE_HOURS, MAX_ESTIMATE_HOURS)
                && !self.is_container(&t.id)
            {
                return Err(invalid(format!(
                    "Aufgabe {} braucht eine Schätzung zwischen 0,1 und 10.000 Stunden",
                    t.id
                )));
            }
            for dep in &t.depends_on {
                if dep == &t.id || !tasks.contains(dep.as_str()) {
                    return Err(invalid(format!(
                        "Aufgabe {} hängt von unbekannter Aufgabe {dep} ab",
                        t.id
                    )));
                }
            }
        }
        self.phase_order()?;
        self.topological_order()?;
        self.leaf_order().map(|_| ())
    }

    /// Phasen-IDs in einer Reihenfolge, die ihre Abhängigkeiten einhält.
    pub fn phase_order(&self) -> Result<Vec<String>, RoadmapError> {
        let nodes: Vec<(&str, &[String], usize)> = self
            .phases
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), p.depends_on.as_slice(), i))
            .collect();
        toposort(&nodes, "Phasen")
    }

    /// Aufgaben-IDs so sortiert, dass jede Aufgabe nach ihren Abhängigkeiten
    /// kommt. Bei Gleichstand gilt die Reihenfolge der Phasen, dann die
    /// Reihenfolge in der Datei.
    pub fn topological_order(&self) -> Result<Vec<String>, RoadmapError> {
        let len = self.tasks.len();
        let nodes: Vec<(&str, &[String], usize)> = self
            .tasks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let rank = self.phase_index(&t.phase).saturating_mul(len + 1) + i;
                (t.id.as_str(), t.depends_on.as_slice(), rank)
            })
            .collect();
        toposort(&nodes, "Aufgaben")
    }
}

const MIN_HOURS_PER_WEEK: f32 = 0.5;
const MAX_HOURS_PER_WEEK: f32 = 168.0;
const MIN_ESTIMATE_HOURS: f32 = 0.1;
const MAX_ESTIMATE_HOURS: f32 = 10_000.0;

fn in_range(value: f32, min: f32, max: f32) -> bool {
    value.is_finite() && (min..=max).contains(&value)
}

fn invalid(msg: impl Into<String>) -> RoadmapError {
    RoadmapError::Invalid(msg.into())
}

fn unique<'a>(
    ids: impl Iterator<Item = &'a str>,
    what: &str,
) -> Result<HashSet<&'a str>, RoadmapError> {
    let mut seen = HashSet::new();
    for id in ids {
        if id.trim().is_empty() || !seen.insert(id) {
            return Err(invalid(format!("{what}-ID doppelt oder leer: {id:?}")));
        }
    }
    Ok(seen)
}

/// Sortiert Knoten `(id, abhängig_von, rang)` topologisch; bei Gleichstand
/// gewinnt der kleinere Rang.
fn toposort(nodes: &[(&str, &[String], usize)], what: &str) -> Result<Vec<String>, RoadmapError> {
    let index: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, n)| (n.0, i)).collect();
    let mut indegree = vec![0usize; nodes.len()];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, (_, deps, _)) in nodes.iter().enumerate() {
        for dep in deps.iter() {
            if let Some(&d) = index.get(dep.as_str()) {
                indegree[i] += 1;
                dependents[d].push(i);
            }
        }
    }
    let mut ready: Vec<usize> = (0..nodes.len()).filter(|&i| indegree[i] == 0).collect();
    let mut order = Vec::with_capacity(nodes.len());
    while !ready.is_empty() {
        ready.sort_by_key(|&i| std::cmp::Reverse((nodes[i].2, i)));
        let i = ready.pop().expect("nicht leer");
        order.push(nodes[i].0.to_string());
        for &n in &dependents[i] {
            indegree[n] -= 1;
            if indegree[n] == 0 {
                ready.push(n);
            }
        }
    }
    if order.len() != nodes.len() {
        let stuck: Vec<&str> = nodes
            .iter()
            .map(|n| n.0)
            .filter(|id| !order.iter().any(|o| o == id))
            .collect();
        return Err(invalid(format!(
            "Kreisförmige Abhängigkeit zwischen {what} {}",
            stuck.join(", ")
        )));
    }
    Ok(order)
}
