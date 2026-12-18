//! Planung: aus Zielen und Zeiten entwirft das Harness im Hintergrund eine
//! detaillierte Roadmap. Devwerft gibt Aufbau und Regeln vor, prüft den
//! Entwurf, übernimmt die Zeitvorgaben des Nutzers unverändert und rechnet die
//! Termine selbst.
//!
//! Ablauf: [`planning_brief`] bzw. [`maintenance_brief`] erzeugen den Auftrag,
//! das Harness schreibt `.devwerft/roadmap-entwurf.json`, [`load_draft`] prüft
//! und rechnet ihn, [`accept_draft`] übernimmt ihn als Roadmap.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::RoadmapError;
use super::model::{Capacity, Goal, Pause, Roadmap, SCHEMA_VERSION, TaskStatus};
use super::schedule::{Schedule, apply, schedule};
use super::store;
use super::track::Finding;

pub const DRAFT_FILE: &str = "roadmap-entwurf.json";

/// Die Vorgaben zum offenen Entwurf, damit er einen Neustart übersteht.
pub const REQUEST_FILE: &str = "roadmap-entwurf-vorgaben.json";

pub fn draft_path(repo: &Path) -> PathBuf {
    repo.join(store::DIR).join(DRAFT_FILE)
}

fn request_path(repo: &Path) -> PathBuf {
    repo.join(store::DIR).join(REQUEST_FILE)
}

/// Liegt ein ungeprüfter Entwurf im Repository?
pub fn has_draft(repo: &Path) -> bool {
    draft_path(repo).is_file()
}

/// Was der Nutzer vorgibt: Ziele, Zeiten und Rahmen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanRequest {
    pub title: String,
    pub goals: Vec<Goal>,
    pub start: NaiveDate,
    #[serde(default)]
    pub deadline: Option<NaiveDate>,
    #[serde(default)]
    pub capacity: Capacity,
    #[serde(default)]
    pub pauses: Vec<Pause>,
    /// Freier Text: Umfang, Annahmen, Beteiligte, was schon existiert.
    #[serde(default)]
    pub context: String,
}

impl PlanRequest {
    pub fn validate(&self) -> Result<(), RoadmapError> {
        if self.title.trim().is_empty() {
            return Err(RoadmapError::Invalid("Der Projektname fehlt".into()));
        }
        if self.goals.iter().all(|g| g.label.trim().is_empty()) {
            return Err(RoadmapError::Invalid(
                "Mindestens ein Ziel ist nötig".into(),
            ));
        }
        // Gleiche Regeln wie in der fertigen Roadmap.
        let mut probe = Roadmap::new(&self.title, self.start);
        probe.deadline = self.deadline;
        probe.capacity = self.capacity;
        probe.pauses = self.pauses.clone();
        probe.validate()
    }
}

const FORMAT: &str = r#"{
  "schema": 1,
  "meta": {"title": "…", "eyebrow": "Roadmap · …", "subtitle": "Ein Absatz: was wann live geht",
           "status": "Entwurf 1", "owner": "…", "note": "Annahmen, unter denen die Termine gelten"},
  "start": "JJJJ-MM-TT",
  "goals": [{"label": "Go-Live Stufe 1", "date": "JJJJ-MM-TT", "detail": "…", "primary": true}],
  "lanes": [{"id": "basis", "label": "Grundlage"}],
  "stages": [{"id": 1, "short": "Stufe 1", "label": "Stufe 1 · Go-Live …", "date": "JJJJ-MM-TT", "detail": "…"}],
  "phases": [{"id": "basis", "name": "…", "short": "…", "lane": "basis", "stage": 1,
              "kind": "work|test|support|legal", "goal": "Ein Satz, was danach nachweisbar funktioniert",
              "deliverables": ["…"], "done_when": ["prüfbar …"], "depends_on": ["andere-phase"],
              "notes": ["Zulieferungen, Annahmen"]}],
  "tasks": [{"id": "T-001", "phase": "basis", "title": "…", "description": "…",
             "acceptance": ["prüfbar …"], "estimate_hours": 4, "depends_on": ["T-000"],
             "priority": "high|normal|low"}],
  "milestones": [{"date": "JJJJ-MM-TT", "label": "…", "kind": "gate|go_live", "phase": "basis"}],
  "decisions": [{"question": "…", "owner": "…", "due": "JJJJ-MM-TT", "impact": "…"}],
  "risks": [{"risk": "…", "probability": "low|medium|high", "impact": "low|medium|high",
             "mitigation": "…", "owner": "…"}],
  "requirements": [{"title": "Gruppe", "items": [{"text": "…", "placement": {"kind": "stage", "stage": 1}}]}],
  "guardrails": [{"title": "Grundsatz", "items": ["…"]}],
  "sources": ["…"]
}"#;

const RULES: &str = "\
Regeln für den Entwurf:
- Erst das Repository lesen (README, AGENTS.md, CLAUDE.md, docs/, Code, offene Branches), dann planen. Was schon fertig ist, wird nicht neu geplant, sondern als erledigte Phase mit kind \"work\" und vergangenen Daten erwähnt.
- Stufen sind Go-Lives bzw. Releases mit Datum. Jede Phase gehört zu einer Bahn (Arbeitsstrang) und einer Stufe.
- Jede Phase hat ein Ziel in einem Satz, Lieferumfang, „Fertig, wenn“ mit prüfbaren Punkten, Abhängigkeiten und Hinweise.
- Aufgaben sind konkret und einzeln umsetzbar: 1 bis 8 Stunden, ein Ergebnis, prüfbare Abnahmekriterien, Abhängigkeiten nur wenn nötig. Vor jedem Go-Live eine Test- und Abnahmephase einplanen.
- Schätzungen ehrlich und ohne Puffer; den Puffer rechnet Devwerft selbst dazu.
- Was unklar ist, wird eine offene Frage mit Verantwortlichem und Termin, nicht geraten. Risiken mit Wahrscheinlichkeit, Auswirkung und Gegenmaßnahme.
- Alle Anforderungen aus den Zielen und dem Kontext in den Anforderungskatalog, je mit Zuordnung zu einer Stufe oder later, ongoing, clarify, out_of_scope.
- Leitlinien aus AGENTS.md und dem Kontext übernehmen.
- IDs: Phasen kurz und sprechend (z. B. \"basis\"), Aufgaben T-001, T-002 … fortlaufend.
- Termine der Phasen und Meilensteine nicht ausrechnen; Devwerft rechnet sie aus Schätzung und Kapazität. Meilensteine mit \"phase\" verknüpfen.
- Sprache: Deutsch, klar und ohne Fachjargon der Werkzeuge.";

/// Auftrag an das Harness für eine neue Roadmap.
pub fn planning_brief(req: &PlanRequest) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Plane eine realistische, detaillierte Roadmap für das Projekt „{}“ in diesem Repository.\n\n",
        req.title
    ));
    out.push_str("Ziele und Termine des Nutzers (verbindlich):\n");
    for g in req.goals.iter().filter(|g| !g.label.trim().is_empty()) {
        let date = g
            .date
            .map(|d| format!(" bis {}", d.format("%d.%m.%Y")))
            .unwrap_or_default();
        out.push_str(&format!("- {}{date}", g.label.trim()));
        if !g.detail.trim().is_empty() {
            out.push_str(&format!(": {}", g.detail.trim()));
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "\nZeitrahmen: Start {}{}. Verfügbar sind {} Stunden pro Woche an {} Tagen.\n",
        req.start.format("%d.%m.%Y"),
        req.deadline
            .map(|d| format!(", spätestens fertig {}", d.format("%d.%m.%Y")))
            .unwrap_or_default(),
        req.capacity.hours_per_week,
        req.capacity.days_per_week
    ));
    for p in &req.pauses {
        out.push_str(&format!(
            "Pause: {} vom {} bis {}.\n",
            p.label,
            p.from.format("%d.%m.%Y"),
            p.to.format("%d.%m.%Y")
        ));
    }
    if !req.context.trim().is_empty() {
        out.push_str(&format!("\nKontext vom Nutzer:\n{}\n", req.context.trim()));
    }
    out.push_str(&format!("\n{RULES}\n"));
    out.push_str(&format!(
        "\nSchreibe das Ergebnis als JSON genau in diesem Aufbau nach `{}/{}` und ändere sonst keine Dateien:\n{FORMAT}\n",
        store::DIR,
        DRAFT_FILE
    ));
    out.push_str("Fasse am Ende in drei Sätzen zusammen, was du geplant hast und welche Fragen offen sind.\n");
    out
}

/// Auftrag an das Harness, eine bestehende Roadmap zu pflegen: anstehende
/// Phasen in Aufgaben zerlegen, stockende Aufgaben teilen, Befunde abarbeiten.
/// Wie jede Nachplanung integrierend als Änderungsliste.
pub fn maintenance_brief(roadmap: &Roadmap, findings: &[Finding]) -> String {
    let mut lines = vec![
        "Regelmäßige Pflege: anstehende Phasen ohne Aufgaben zerlegen, zu große oder stockende Aufgaben teilen, neue Erkenntnisse aus dem Repository einarbeiten".to_string(),
    ];
    lines.extend(findings.iter().map(|f| format!("Befund: {}", f.text)));
    super::edit::ripple_brief(roadmap, &lines, &[])
}

/// Ein geprüfter, gerechneter Entwurf mit den Unterschieden zur bisherigen Roadmap.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Draft {
    pub roadmap: Roadmap,
    pub schedule: Schedule,
    pub added_tasks: Vec<String>,
    pub removed_tasks: Vec<String>,
}

/// Liest den Entwurf des Harness, übernimmt die Vorgaben des Nutzers und den
/// Fortschritt der bisherigen Roadmap und rechnet die Termine.
pub fn load_draft(
    repo: &Path,
    req: Option<&PlanRequest>,
    today: NaiveDate,
) -> Result<Draft, RoadmapError> {
    let text = fs::read_to_string(draft_path(repo)).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            RoadmapError::Io("Der Planungsentwurf wurde nicht geschrieben".into())
        }
        _ => RoadmapError::Io(e.to_string()),
    })?;
    let mut draft: Roadmap =
        serde_json::from_str(&text).map_err(|e| RoadmapError::Format(e.to_string()))?;
    // Vorgaben merken bzw. die gemerkten nehmen, damit der Entwurf nach einem
    // Neustart genauso aussieht.
    let stored;
    let req = match req {
        Some(r) => {
            let json =
                serde_json::to_string_pretty(r).map_err(|e| RoadmapError::Format(e.to_string()))?;
            fs::write(request_path(repo), json).map_err(|e| RoadmapError::Io(e.to_string()))?;
            Some(r)
        }
        None => {
            stored = fs::read_to_string(request_path(repo))
                .ok()
                .and_then(|t| serde_json::from_str::<PlanRequest>(&t).ok());
            stored.as_ref()
        }
    };
    let previous = store::load(repo)?;
    merge(&mut draft, req, previous.as_ref());
    draft.validate()?;
    let plan = schedule(&draft, today)?;
    apply(&mut draft, &plan);
    let plan = schedule(&draft, today)?;
    let (added_tasks, removed_tasks) = match &previous {
        Some(prev) => (
            draft
                .tasks
                .iter()
                .filter(|t| prev.task(&t.id).is_none())
                .map(|t| t.id.clone())
                .collect(),
            prev.tasks
                .iter()
                .filter(|t| draft.task(&t.id).is_none())
                .map(|t| t.id.clone())
                .collect(),
        ),
        None => (
            draft.tasks.iter().map(|t| t.id.clone()).collect(),
            Vec::new(),
        ),
    };
    Ok(Draft {
        roadmap: draft,
        schedule: plan,
        added_tasks,
        removed_tasks,
    })
}

/// Übernimmt Vorgaben und Fortschritt in den Entwurf.
fn merge(draft: &mut Roadmap, req: Option<&PlanRequest>, previous: Option<&Roadmap>) {
    draft.schema = SCHEMA_VERSION;
    if let Some(prev) = previous {
        draft.start = prev.start;
        draft.deadline = prev.deadline;
        draft.capacity = prev.capacity;
        draft.pauses = prev.pauses.clone();
        draft.goals = prev.goals.clone();
        // Fortschritt gehört der Wirklichkeit, nicht dem Entwurf.
        for task in draft.tasks.iter_mut() {
            if let Some(old) = prev.task(&task.id) {
                task.status = old.status;
                task.branch = old.branch.clone();
                task.blocked_reason = old.blocked_reason.clone();
                task.started = old.started;
                task.finished = old.finished;
                task.evidence = old.evidence.clone();
            } else {
                task.status = TaskStatus::Open;
            }
        }
        // Erledigte Aufgaben dürfen nicht verschwinden.
        for old in prev.tasks.iter().filter(|t| t.status == TaskStatus::Done) {
            if draft.task(&old.id).is_none() && draft.phase(&old.phase).is_some() {
                draft.tasks.push(old.clone());
            }
        }
        let mut history = prev.history.clone();
        history.append(&mut draft.history);
        draft.history = history;
        for stage in draft.stages.iter_mut() {
            if let Some(old) = prev.stage(stage.id) {
                stage.date = old.date;
            }
        }
    }
    if let Some(req) = req {
        draft.meta.title = req.title.clone();
        draft.start = req.start;
        draft.deadline = req.deadline;
        draft.capacity = req.capacity;
        draft.pauses = req.pauses.clone();
        draft.goals = req.goals.clone();
    }
    // Fortschritt kommt nie aus dem Entwurf eines neuen Plans.
    if previous.is_none() {
        for task in draft.tasks.iter_mut() {
            if task.status != TaskStatus::Done {
                task.status = TaskStatus::Open;
                task.started = None;
            }
        }
    }
}

/// Speichert den Entwurf als Roadmap und entfernt die Entwurfsdatei.
pub fn accept_draft(repo: &Path, draft: &Draft, today: NaiveDate) -> Result<(), RoadmapError> {
    let mut roadmap = draft.roadmap.clone();
    roadmap.meta.updated = Some(today);
    let text = if draft.removed_tasks.is_empty() {
        format!(
            "Plan übernommen ({}, {} neue Aufgaben)",
            roadmap.meta.status,
            draft.added_tasks.len()
        )
    } else {
        format!(
            "Plan übernommen ({}, {} neue, {} entfallene Aufgaben)",
            roadmap.meta.status,
            draft.added_tasks.len(),
            draft.removed_tasks.len()
        )
    };
    roadmap.log(today, text);
    store::save_version(repo, &roadmap)?;
    discard_draft(repo)
}

pub fn discard_draft(repo: &Path) -> Result<(), RoadmapError> {
    for path in [draft_path(repo), request_path(repo)] {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(RoadmapError::Io(e.to_string())),
        }
    }
    Ok(())
}
