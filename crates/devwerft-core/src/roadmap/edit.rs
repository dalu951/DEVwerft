//! Interaktive Änderungen und integrierendes Nachplanen.
//!
//! Jede Änderung an der Roadmap, ob vom Nutzer in der App oder vom Agenten im
//! Hintergrund, ist eine Liste von [`Change`]s. Sie wird auf einer Kopie
//! angewendet, geprüft und erst dann übernommen; danach rechnet Devwerft die
//! Termine davor und danach neu. Ändert der Nutzer Inhalte, entsteht mit
//! [`ripple_brief`] ein Auftrag an den Agenten, die betroffenen Nachbarn
//! einzuplanen: als kleine Änderungsliste, nicht als neuer Plan.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::RoadmapError;
use super::model::{
    Decision, Goal, Phase, Placement, Priority, Requirement, RequirementGroup, Risk, Roadmap, Task,
    TaskStatus,
};
use super::store;

pub const CHANGES_FILE: &str = "roadmap-aenderungen.json";

pub fn changes_path(repo: &Path) -> PathBuf {
    repo.join(store::DIR).join(CHANGES_FILE)
}

/// Eine einzelne Änderung. Felder mit `None` bleiben unverändert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Change {
    AddTask {
        task: Task,
    },
    UpdateTask {
        id: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        acceptance: Option<Vec<String>>,
        #[serde(default)]
        estimate_hours: Option<f32>,
        #[serde(default)]
        depends_on: Option<Vec<String>>,
        #[serde(default)]
        priority: Option<Priority>,
        #[serde(default)]
        phase: Option<String>,
        /// Neue übergeordnete Aufgabe; leerer Text löst die Zuordnung.
        #[serde(default)]
        parent: Option<String>,
    },
    RemoveTask {
        id: String,
    },
    AddPhase {
        phase: Phase,
        /// Einfügen nach dieser Phase (sonst am Ende).
        #[serde(default)]
        after: Option<String>,
    },
    UpdatePhase {
        id: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        short: Option<String>,
        #[serde(default)]
        goal: Option<String>,
        #[serde(default)]
        deliverables: Option<Vec<String>>,
        #[serde(default)]
        done_when: Option<Vec<String>>,
        #[serde(default)]
        depends_on: Option<Vec<String>>,
        #[serde(default)]
        notes: Option<Vec<String>>,
        #[serde(default)]
        lane: Option<String>,
        #[serde(default)]
        stage: Option<u32>,
    },
    RemovePhase {
        id: String,
    },
    AddGoal {
        goal: Goal,
    },
    UpdateGoal {
        index: usize,
        goal: Goal,
    },
    RemoveGoal {
        index: usize,
    },
    UpdateStage {
        id: u32,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        detail: Option<String>,
        #[serde(default)]
        date: Option<NaiveDate>,
    },
    AddDecision {
        decision: Decision,
    },
    AddRisk {
        risk: Risk,
    },
    AddRequirement {
        group: String,
        requirement: Requirement,
    },
}

/// Wer ändert: der Nutzer darf Ziele und Termine setzen, der Agent nicht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    User,
    Agent,
}

/// Ergebnis einer angewendeten Änderungsliste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Applied {
    /// Lesbare Zeilen, eine je Änderung.
    pub lines: Vec<String>,
    /// Phasen, die inhaltlich betroffen sind.
    pub phases: Vec<String>,
    /// Ob Nachbarn eingeplant werden sollten (inhaltliche Nutzer-Änderung).
    pub needs_ripple: bool,
}

/// Wendet Änderungen an. Schlägt eine fehl oder ist das Ergebnis nicht
/// stimmig, bleibt die Roadmap unverändert.
pub fn apply_changes(
    roadmap: &mut Roadmap,
    changes: &[Change],
    origin: Origin,
    today: NaiveDate,
) -> Result<Applied, RoadmapError> {
    let mut work = roadmap.clone();
    let mut lines = Vec::new();
    let mut phases = BTreeSet::new();
    let mut needs_ripple = false;
    for change in changes {
        let (line, phase, content) = apply_one(&mut work, change, origin)?;
        lines.push(line);
        phases.extend(phase);
        needs_ripple |= content && origin == Origin::User;
    }
    work.validate()?;
    if !lines.is_empty() {
        let who = match origin {
            Origin::User => "Geändert",
            Origin::Agent => "Automatisch eingeplant",
        };
        work.log(today, format!("{who}: {}", lines.join("; ")));
    }
    *roadmap = work;
    Ok(Applied {
        lines,
        phases: phases.into_iter().collect(),
        needs_ripple,
    })
}

fn guard_task(r: &Roadmap, id: &str, origin: Origin) -> Result<(), RoadmapError> {
    let task = r
        .task(id)
        .ok_or_else(|| RoadmapError::UnknownTask(id.into()))?;
    if task.status == TaskStatus::Done && origin == Origin::Agent {
        return Err(RoadmapError::AlreadyDone(id.into()));
    }
    Ok(())
}

fn user_only(origin: Origin, what: &str) -> Result<(), RoadmapError> {
    if origin == Origin::Agent {
        return Err(RoadmapError::Invalid(format!(
            "{what} legt nur der Nutzer fest"
        )));
    }
    Ok(())
}

/// Wendet eine Änderung an; liefert Zeile, betroffene Phase und ob es eine
/// inhaltliche Änderung war.
fn apply_one(
    r: &mut Roadmap,
    change: &Change,
    origin: Origin,
) -> Result<(String, Option<String>, bool), RoadmapError> {
    Ok(match change {
        Change::AddTask { task } => {
            if r.task(&task.id).is_some() {
                return Err(RoadmapError::Invalid(format!(
                    "Aufgabe {} gibt es schon",
                    task.id
                )));
            }
            let mut task = task.clone();
            task.status = TaskStatus::Open;
            task.started = None;
            task.finished = None;
            task.evidence.clear();
            task.branch = None;
            task.blocked_reason = None;
            let line = format!("Aufgabe {} „{}“ ergänzt", task.id, task.title);
            let phase = task.phase.clone();
            // Unteraufgaben direkt hinter ihre übergeordnete Aufgabe setzen.
            let at = task
                .parent
                .as_deref()
                .and_then(|p| {
                    let mut last = r.tasks.iter().position(|t| t.id == p)?;
                    for (i, t) in r.tasks.iter().enumerate() {
                        if r.ancestors(&t.id).any(|a| a == p) {
                            last = last.max(i);
                        }
                    }
                    Some(last + 1)
                })
                .unwrap_or(r.tasks.len());
            r.tasks.insert(at, task);
            (line, Some(phase), true)
        }
        Change::UpdateTask {
            id,
            title,
            description,
            acceptance,
            estimate_hours,
            depends_on,
            priority,
            phase,
            parent,
        } => {
            guard_task(r, id, origin)?;
            let moves_children = phase.clone();
            let t = r.task_mut(id)?;
            let mut what = Vec::new();
            let mut content = false;
            if let Some(v) = title {
                t.title = v.clone();
                what.push("Titel");
                content = true;
            }
            if let Some(v) = description {
                t.description = v.clone();
                what.push("Beschreibung");
                content = true;
            }
            if let Some(v) = acceptance {
                t.acceptance = v.clone();
                what.push("Abnahme");
                content = true;
            }
            if let Some(v) = estimate_hours {
                t.estimate_hours = *v;
                what.push("Schätzung");
            }
            if let Some(v) = depends_on {
                t.depends_on = v.clone();
                what.push("Abhängigkeiten");
                content = true;
            }
            if let Some(v) = priority {
                t.priority = *v;
                what.push("Priorität");
            }
            if let Some(v) = phase {
                t.phase = v.clone();
                what.push("Phase");
                content = true;
            }
            if let Some(v) = parent {
                t.parent = (!v.trim().is_empty()).then(|| v.clone());
                what.push("Einordnung");
                content = true;
            }
            let line = format!("Aufgabe {id}: {} geändert", what.join(", "));
            let phase_id = t.phase.clone();
            // Unteraufgaben ziehen mit in die neue Phase.
            if let Some(new_phase) = moves_children {
                let below: Vec<String> = r
                    .tasks
                    .iter()
                    .filter(|x| r.ancestors(&x.id).any(|a| a == id))
                    .map(|x| x.id.clone())
                    .collect();
                for b in below {
                    r.task_mut(&b)?.phase = new_phase.clone();
                }
            }
            (line, Some(phase_id), content)
        }
        Change::RemoveTask { id } => {
            let task = r
                .task(id)
                .cloned()
                .ok_or_else(|| RoadmapError::UnknownTask(id.into()))?;
            if task.status == TaskStatus::Done {
                return Err(RoadmapError::AlreadyDone(id.into()));
            }
            if r.leaves_under(id).any(|t| t.status == TaskStatus::Done) {
                return Err(RoadmapError::Invalid(format!(
                    "{id} enthält erledigte Unteraufgaben"
                )));
            }
            // Wer von der Aufgabe abhing, hängt jetzt von ihren Abhängigkeiten ab;
            // Unteraufgaben rücken eine Ebene nach oben.
            for t in r.tasks.iter_mut() {
                if t.depends_on.iter().any(|d| d == id) {
                    t.depends_on.retain(|d| d != id);
                    for d in &task.depends_on {
                        if !t.depends_on.contains(d) && d != &t.id {
                            t.depends_on.push(d.clone());
                        }
                    }
                }
                if t.parent.as_deref() == Some(id) {
                    t.parent = task.parent.clone();
                }
            }
            r.tasks.retain(|t| t.id != *id);
            (
                format!("Aufgabe {id} „{}“ entfernt", task.title),
                Some(task.phase),
                true,
            )
        }
        Change::AddPhase { phase, after } => {
            if r.phase(&phase.id).is_some() {
                return Err(RoadmapError::Invalid(format!(
                    "Phase {} gibt es schon",
                    phase.id
                )));
            }
            let at = after
                .as_deref()
                .and_then(|a| r.phases.iter().position(|p| p.id == a))
                .map(|i| i + 1)
                .unwrap_or(r.phases.len());
            let mut phase = phase.clone();
            if !phase.fixed {
                phase.from = None;
                phase.to = None;
            }
            let line = format!("Phase „{}“ ergänzt", phase.name);
            let id = phase.id.clone();
            r.phases.insert(at, phase);
            (line, Some(id), true)
        }
        Change::UpdatePhase {
            id,
            name,
            short,
            goal,
            deliverables,
            done_when,
            depends_on,
            notes,
            lane,
            stage,
        } => {
            let p = r
                .phases
                .iter_mut()
                .find(|p| p.id == *id)
                .ok_or_else(|| RoadmapError::Invalid(format!("Unbekannte Phase {id}")))?;
            let mut what = Vec::new();
            if let Some(v) = name {
                p.name = v.clone();
                what.push("Name");
            }
            if let Some(v) = short {
                p.short = v.clone();
                what.push("Kurzname");
            }
            if let Some(v) = goal {
                p.goal = v.clone();
                what.push("Ziel");
            }
            if let Some(v) = deliverables {
                p.deliverables = v.clone();
                what.push("Lieferumfang");
            }
            if let Some(v) = done_when {
                p.done_when = v.clone();
                what.push("Fertig-wenn");
            }
            if let Some(v) = depends_on {
                p.depends_on = v.clone();
                what.push("Abhängigkeiten");
            }
            if let Some(v) = notes {
                p.notes = v.clone();
                what.push("Hinweise");
            }
            if let Some(v) = lane {
                p.lane = (!v.trim().is_empty()).then(|| v.clone());
                what.push("Bahn");
            }
            if let Some(v) = stage {
                p.stage = Some(*v);
                what.push("Stufe");
            }
            (
                format!("Phase „{}“: {} geändert", p.name, what.join(", ")),
                Some(id.clone()),
                true,
            )
        }
        Change::RemovePhase { id } => {
            if r.tasks.iter().any(|t| t.phase == *id) {
                return Err(RoadmapError::Invalid(format!(
                    "Phase {id} hat noch Aufgaben"
                )));
            }
            let name = r
                .phase(id)
                .map(|p| p.name.clone())
                .ok_or_else(|| RoadmapError::Invalid(format!("Unbekannte Phase {id}")))?;
            r.phases.retain(|p| p.id != *id);
            for p in r.phases.iter_mut() {
                p.depends_on.retain(|d| d != id);
            }
            for g in r.milestones.iter_mut() {
                if g.phase.as_deref() == Some(id) {
                    g.phase = None;
                }
            }
            (format!("Phase „{name}“ entfernt"), None, true)
        }
        Change::AddGoal { goal } => {
            user_only(origin, "Ziele")?;
            r.goals.push(goal.clone());
            (format!("Ziel „{}“ ergänzt", goal.label), None, true)
        }
        Change::UpdateGoal { index, goal } => {
            user_only(origin, "Ziele")?;
            let slot = r
                .goals
                .get_mut(*index)
                .ok_or_else(|| RoadmapError::Invalid("Unbekanntes Ziel".into()))?;
            *slot = goal.clone();
            (format!("Ziel „{}“ geändert", goal.label), None, true)
        }
        Change::RemoveGoal { index } => {
            user_only(origin, "Ziele")?;
            if *index >= r.goals.len() {
                return Err(RoadmapError::Invalid("Unbekanntes Ziel".into()));
            }
            let goal = r.goals.remove(*index);
            (format!("Ziel „{}“ entfernt", goal.label), None, true)
        }
        Change::UpdateStage {
            id,
            label,
            detail,
            date,
        } => {
            if date.is_some() {
                user_only(origin, "Stufen-Termine")?;
            }
            let s = r
                .stages
                .iter_mut()
                .find(|s| s.id == *id)
                .ok_or_else(|| RoadmapError::Invalid(format!("Unbekannte Stufe {id}")))?;
            if let Some(v) = label {
                s.label = v.clone();
            }
            if let Some(v) = detail {
                s.detail = v.clone();
            }
            if let Some(v) = date {
                s.date = Some(*v);
            }
            (format!("{} geändert", s.short), None, true)
        }
        Change::AddDecision { decision } => {
            let mut d = decision.clone();
            if origin == Origin::Agent {
                d.answer = None;
                d.decided = None;
            }
            let line = format!("Offene Frage ergänzt: {}", d.question);
            r.decisions.push(d);
            (line, None, false)
        }
        Change::AddRisk { risk } => {
            r.risks.push(risk.clone());
            (format!("Risiko ergänzt: {}", risk.risk), None, false)
        }
        Change::AddRequirement { group, requirement } => {
            if let Placement::Stage(s) = requirement.placement
                && r.stage(s).is_none()
            {
                return Err(RoadmapError::Invalid(format!("Unbekannte Stufe {s}")));
            }
            match r.requirements.iter_mut().find(|g| g.title == *group) {
                Some(g) => g.items.push(requirement.clone()),
                None => r.requirements.push(RequirementGroup {
                    title: group.clone(),
                    items: vec![requirement.clone()],
                }),
            }
            (
                format!("Anforderung ergänzt: {}", requirement.text),
                None,
                true,
            )
        }
    })
}

/// Nächste freie Aufgaben-ID im Muster `T-001`.
pub fn next_task_id(roadmap: &Roadmap) -> String {
    let max = roadmap
        .tasks
        .iter()
        .filter_map(|t| t.id.strip_prefix("T-")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("T-{:03}", max + 1)
}

/// Phasen, die eine Änderung an `changed` berühren kann: die Phasen selbst,
/// ihr Vorgänger und Nachfolger in der Reihenfolge sowie alle Phasen, die von
/// ihnen abhängen oder von denen sie abhängen. Ohne Phase (z. B. ein Ziel)
/// ist alles betroffen, was noch nicht erledigt ist.
pub fn affected_phases(roadmap: &Roadmap, changed: &[String]) -> Vec<String> {
    let open = |id: &str| {
        roadmap
            .tasks
            .iter()
            .filter(|t| t.phase == id)
            .any(|t| t.status != TaskStatus::Done)
            || !roadmap.tasks.iter().any(|t| t.phase == id)
    };
    if changed.is_empty() {
        return roadmap
            .phases
            .iter()
            .filter(|p| open(&p.id))
            .map(|p| p.id.clone())
            .collect();
    }
    let mut out = BTreeSet::new();
    for id in changed {
        let Some(i) = roadmap.phases.iter().position(|p| p.id == *id) else {
            continue;
        };
        out.insert(id.clone());
        if i > 0 {
            out.insert(roadmap.phases[i - 1].id.clone());
        }
        if let Some(next) = roadmap.phases.get(i + 1) {
            out.insert(next.id.clone());
        }
        for p in &roadmap.phases {
            if p.depends_on.contains(id) {
                out.insert(p.id.clone());
            }
        }
        out.extend(roadmap.phases[i].depends_on.iter().cloned());
    }
    roadmap
        .phases
        .iter()
        .filter(|p| out.contains(&p.id) && open(&p.id))
        .map(|p| p.id.clone())
        .collect()
}

const CHANGE_FORMAT: &str = r#"{
  "summary": "Ein Satz, was eingeplant wurde",
  "changes": [
    {"op": "add_task", "task": {"id": "T-123", "phase": "…", "parent": "T-010", "title": "…",
      "description": "…", "acceptance": ["…"], "estimate_hours": 3, "depends_on": ["T-011"]}},
    {"op": "update_task", "id": "T-011", "depends_on": ["T-123"], "estimate_hours": 5},
    {"op": "remove_task", "id": "T-019"},
    {"op": "add_phase", "after": "…", "phase": {"id": "…", "name": "…", "goal": "…", "lane": "…", "stage": 1}},
    {"op": "update_phase", "id": "…", "deliverables": ["…"], "done_when": ["…"], "depends_on": ["…"]},
    {"op": "add_decision", "decision": {"question": "…", "owner": "…", "due": "JJJJ-MM-TT", "impact": "…"}},
    {"op": "add_risk", "risk": {"risk": "…", "probability": "medium", "impact": "high", "mitigation": "…", "owner": "…"}}
  ]
}"#;

/// Auftrag an den Agenten, eine Änderung in den bestehenden Plan einzuplanen.
pub fn ripple_brief(
    roadmap: &Roadmap,
    change_lines: &[String],
    changed_phases: &[String],
) -> String {
    let affected = affected_phases(roadmap, changed_phases);
    let mut out = format!(
        "In der Roadmap „{}“ (`{}/{}`) hat sich etwas geändert:\n",
        roadmap.meta.title,
        store::DIR,
        store::FILE
    );
    for l in change_lines {
        out.push_str(&format!("- {l}\n"));
    }
    out.push_str(
        "\nPlane diese Änderung in den bestehenden Plan ein, ohne ihn neu aufzustellen.\n",
    );
    out.push_str(
        "Prüfe die betroffenen Phasen davor und danach und passe nur an, was dadurch nötig wird:\n",
    );
    for id in &affected {
        if let Some(p) = roadmap.phase(id) {
            out.push_str(&format!("- {} ({}): {}\n", p.name, p.id, p.goal));
        }
    }
    out.push_str(
        "\nRegeln:\n\
- Kleine, gezielte Änderungen: Aufgaben ergänzen, in Unteraufgaben teilen (Feld parent), Abhängigkeiten umhängen, Schätzungen anpassen, überflüssig gewordene offene Aufgaben entfernen.\n\
- Erledigte Aufgaben, Ziele, Stufen-Termine, Kapazität und Pausen nicht ändern.\n\
- Neue Aufgaben 1 bis 8 Stunden, mit prüfbaren Abnahmekriterien. Neue IDs fortlaufend ab ",
    );
    out.push_str(&next_task_id(roadmap));
    out.push_str(".\n- Was unklar ist, als offene Frage ergänzen statt raten.\n- Termine nicht ausrechnen, das macht Devwerft.\n");
    out.push_str(&format!(
        "\nSchreibe nur die Änderungsliste als JSON nach `{}/{}` (die Roadmap-Datei selbst nicht anfassen), in diesem Aufbau:\n{CHANGE_FORMAT}\n",
        store::DIR,
        CHANGES_FILE
    ));
    out
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeSet {
    #[serde(default)]
    pub summary: String,
    pub changes: Vec<Change>,
}

/// Liest die Änderungsliste des Agenten, wendet sie an, speichert und
/// entfernt die Datei. Ungültige Listen werden verworfen, die Roadmap bleibt.
pub fn apply_agent_changes(repo: &Path, today: NaiveDate) -> Result<Applied, RoadmapError> {
    let path = changes_path(repo);
    let text = fs::read_to_string(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            RoadmapError::Io("Die Änderungsliste wurde nicht geschrieben".into())
        }
        _ => RoadmapError::Io(e.to_string()),
    })?;
    let _ = fs::remove_file(&path);
    let set: ChangeSet =
        serde_json::from_str(&text).map_err(|e| RoadmapError::Format(e.to_string()))?;
    let mut roadmap = store::load(repo)?.ok_or(RoadmapError::Missing)?;
    let applied = apply_changes(&mut roadmap, &set.changes, Origin::Agent, today)?;
    if !applied.lines.is_empty() {
        store::save_version(repo, &roadmap)?;
    }
    Ok(applied)
}

/// Wendet Änderungen des Nutzers an und speichert (mit Sicherung für „Rückgängig“).
pub fn edit(
    repo: &Path,
    changes: &[Change],
    today: NaiveDate,
) -> Result<(Roadmap, Applied), RoadmapError> {
    let mut roadmap = store::load(repo)?.ok_or(RoadmapError::Missing)?;
    let applied = apply_changes(&mut roadmap, changes, Origin::User, today)?;
    store::save_version(repo, &roadmap)?;
    Ok((roadmap, applied))
}
