//! Import und Export im Format der Roadmap-Vorlage: eine HTML-Seite mit dem
//! Datenblock `<script type="application/json" id="roadmap-data">` und einem
//! Darsteller, der daraus Zeitplan, Phasen, Fragen und Risiken zeichnet.
//!
//! Die Vorlage beschreibt Phasen mit festen Zeiträumen und Aufgaben als
//! Textzeilen; Devwerft plant mit geschätzten Aufgaben. Beim Import werden die
//! Zeiträume deshalb als feste Termine übernommen und die Arbeitstage einer
//! Phase gleichmäßig auf ihre Aufgaben verteilt. `~~durchgestrichen~~` heißt
//! erledigt. Was Devwerft nicht auswertet (z. B. ein Datenmodell), bleibt in
//! [`Roadmap::presentation`] und kommt beim Export unverändert zurück.

use chrono::{Datelike, NaiveDate, Weekday};
use serde_json::{Map, Value, json};

use super::RoadmapError;
use super::model::{
    Decision, Evidence, EvidenceKind, Fact, Gate, GateKind, Goal, Guardrail, Lane, Level, Meta,
    Pause, Phase, PhaseKind, Placement, Requirement, RequirementGroup, Risk, Roadmap, Stage, Task,
    TaskStatus,
};
use super::schedule::schedule;

const RENDERER: &str = include_str!("vorlage.html");
const DATA_TAG: &str = r#"<script type="application/json" id="roadmap-data">"#;

/// Schlüssel der Vorlage, die Devwerft selbst versteht.
const KNOWN: &[&str] = &[
    "meta",
    "goals",
    "facts",
    "lanes",
    "stages",
    "phases",
    "milestones",
    "decisions",
    "risks",
    "requirements",
    "guardrails",
    "sources",
];

/// Ergebnis eines Imports mit Hinweisen auf alles, was nicht 1:1 passte.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct TemplateImport {
    pub roadmap: Roadmap,
    pub warnings: Vec<String>,
}

fn format_error(text: impl Into<String>) -> RoadmapError {
    RoadmapError::Format(text.into())
}

/// Liest den Datenblock aus einer Vorlagen-Seite; reines JSON geht auch.
fn data_of(text: &str) -> Result<Value, RoadmapError> {
    let json = match text.find(r#"id="roadmap-data""#) {
        Some(at) => {
            let start = text[at..]
                .find('>')
                .map(|i| at + i + 1)
                .ok_or_else(|| format_error("Datenblock „roadmap-data“ ist unvollständig"))?;
            let end = text[start..]
                .find("</script>")
                .map(|i| start + i)
                .ok_or_else(|| format_error("Datenblock „roadmap-data“ ist nicht geschlossen"))?;
            &text[start..end]
        }
        None if text.trim_start().starts_with('{') => text,
        None => {
            return Err(format_error(
                "Keine Roadmap-Vorlage: Datenblock „roadmap-data“ fehlt",
            ));
        }
    };
    serde_json::from_str(json).map_err(|e| format_error(format!("Datenblock: {e}")))
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn date(v: &Value, key: &str) -> Option<NaiveDate> {
    v.get(key)
        .and_then(Value::as_str)
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn items<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}

fn level(raw: &str) -> Option<Level> {
    match raw.trim().to_lowercase().as_str() {
        "hoch" | "high" => Some(Level::High),
        "mittel" | "medium" => Some(Level::Medium),
        "niedrig" | "gering" | "low" => Some(Level::Low),
        _ => None,
    }
}

fn level_text(level: Level) -> &'static str {
    match level {
        Level::High => "hoch",
        Level::Medium => "mittel",
        Level::Low => "niedrig",
    }
}

/// Arbeitstage (Mo–Fr) im Zeitraum, mindestens 1.
fn workdays(from: NaiveDate, to: NaiveDate) -> u32 {
    let days = from
        .iter_days()
        .take_while(|d| *d <= to)
        .filter(|d| !matches!(d.weekday(), Weekday::Sat | Weekday::Sun))
        .count();
    u32::try_from(days).unwrap_or(u32::MAX).max(1)
}

/// `~~Titel~~ Rest` → (Titel, Rest, erledigt).
fn task_line(line: &str) -> (String, String, bool) {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("~~")
        && let Some(end) = rest.find("~~")
    {
        let title = rest[..end].trim().to_string();
        let tail = rest[end + 2..].trim().to_string();
        return (title, tail, true);
    }
    (line.to_string(), String::new(), false)
}

/// Ordnet einen Status-Schlüssel der Anforderungen einer Einplanung zu.
fn placement_for(key: &str, label: &str, stages: &[Stage]) -> Option<Placement> {
    let k = key.to_lowercase();
    let l = label.to_lowercase();
    if let Some(n) = k.strip_prefix('s').and_then(|n| n.parse::<u32>().ok())
        && stages.iter().any(|s| s.id == n)
    {
        return Some(Placement::Stage(n));
    }
    if let Some(stage) = stages
        .iter()
        .find(|s| !s.short.is_empty() && s.short.eq_ignore_ascii_case(label))
    {
        return Some(Placement::Stage(stage.id));
    }
    if k == "laufend" || l.contains("laufend") {
        Some(Placement::Ongoing)
    } else if k == "später" || k == "spaeter" || l.contains("später") {
        Some(Placement::Later)
    } else if k.contains("klär") || k.contains("klaer") || l.contains("klär") || k.starts_with("kw")
    {
        Some(Placement::Clarify)
    } else if k == "ng" || k.contains("außerhalb") || l.contains("nicht") {
        Some(Placement::OutOfScope)
    } else {
        None
    }
}

/// Liest eine Roadmap-Vorlage (HTML-Seite oder deren JSON-Datenblock).
pub fn import_template(source: &str, today: NaiveDate) -> Result<TemplateImport, RoadmapError> {
    let data = data_of(source)?;
    let obj = data
        .as_object()
        .ok_or_else(|| format_error("Der Datenblock ist kein JSON-Objekt"))?;
    let mut warnings = Vec::new();

    let meta_raw = data.get("meta").cloned().unwrap_or(Value::Null);
    let meta = Meta {
        title: Some(text(&meta_raw, "title"))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Roadmap".into()),
        eyebrow: text(&meta_raw, "eyebrow"),
        subtitle: text(&meta_raw, "subtitle"),
        status: text(&meta_raw, "status"),
        owner: text(&meta_raw, "owner"),
        note: text(&meta_raw, "note"),
        updated: date(&meta_raw, "stand").or_else(|| date(&meta_raw, "updated")),
    };
    let mut roadmap = Roadmap::new(&meta.title, today);
    roadmap.meta = meta;

    roadmap.goals = items(&data, "goals")
        .map(|g| Goal {
            label: text(g, "label"),
            date: date(g, "date"),
            detail: text(g, "detail"),
            primary: g.get("primary").and_then(Value::as_bool).unwrap_or(false),
        })
        .collect();
    roadmap.facts = items(&data, "facts")
        .map(|f| Fact {
            label: text(f, "label"),
            value: match f.get("value") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Null) | None => String::new(),
                Some(other) => other.to_string(),
            },
            hint: text(f, "hint"),
        })
        .collect();
    roadmap.lanes = items(&data, "lanes")
        .map(|l| Lane {
            id: text(l, "id"),
            label: text(l, "label"),
        })
        .filter(|l| !l.id.is_empty())
        .collect();
    roadmap.stages = items(&data, "stages")
        .filter_map(|s| {
            Some(Stage {
                id: u32::try_from(s.get("id")?.as_u64()?).ok()?,
                short: text(s, "short"),
                label: text(s, "label"),
                date: date(s, "date"),
                detail: text(s, "detail"),
            })
        })
        .collect();

    roadmap.milestones = items(&data, "milestones")
        .filter_map(|m| {
            Some(Gate {
                date: date(m, "date")?,
                label: text(m, "label"),
                kind: if text(m, "type") == "golive" {
                    GateKind::GoLive
                } else {
                    GateKind::Gate
                },
                phase: None,
            })
        })
        .collect();
    // Go-Lives in Reihenfolge den Stufen zuordnen, wenn die Anzahl passt.
    let golives: Vec<NaiveDate> = roadmap
        .milestones
        .iter()
        .filter(|m| m.kind == GateKind::GoLive)
        .map(|m| m.date)
        .collect();
    if golives.len() == roadmap.stages.len() {
        let mut order: Vec<usize> = (0..roadmap.stages.len()).collect();
        order.sort_by_key(|i| roadmap.stages[*i].id);
        for (i, date) in order.into_iter().zip(golives) {
            if roadmap.stages[i].date.is_none() {
                roadmap.stages[i].date = Some(date);
            }
        }
    }

    let hours_per_day =
        roadmap.capacity.hours_per_week / f32::from(roadmap.capacity.days_per_week.max(1));
    let mut earliest: Option<NaiveDate> = None;
    for (index, raw) in items(&data, "phases").enumerate() {
        let id = Some(text(raw, "id"))
            .filter(|i| !i.is_empty())
            .unwrap_or_else(|| format!("phase-{}", index + 1));
        let name = text(raw, "name");
        let kind_raw = text(raw, "kind");
        let (from, to) = (date(raw, "from"), date(raw, "to"));
        if let Some(from) = from {
            earliest = Some(earliest.map_or(from, |e| e.min(from)));
        }
        if kind_raw == "pause" {
            match (from, to) {
                (Some(from), Some(to)) => roadmap.pauses.push(Pause {
                    label: name,
                    from,
                    to,
                }),
                _ => warnings.push(format!("Pause „{name}“ ohne Zeitraum ausgelassen")),
            }
            continue;
        }
        let mut phase = Phase::new(&id, &name, &text(raw, "goal"));
        phase.short = text(raw, "short");
        phase.kind = match kind_raw.as_str() {
            "test" => PhaseKind::Test,
            "support" => PhaseKind::Support,
            "legal" => PhaseKind::Legal,
            "" | "work" | "done" => PhaseKind::Work,
            other => {
                warnings.push(format!(
                    "Phase {id}: Art „{other}“ unbekannt, als Bauphase übernommen"
                ));
                PhaseKind::Work
            }
        };
        let lane = text(raw, "lane");
        if !lane.is_empty() {
            if roadmap.lanes.iter().any(|l| l.id == lane) {
                phase.lane = Some(lane);
            } else {
                warnings.push(format!("Phase {id}: unbekannte Bahn „{lane}“ entfernt"));
            }
        }
        if let Some(stage) = raw
            .get("stage")
            .and_then(Value::as_u64)
            .and_then(|s| u32::try_from(s).ok())
        {
            if roadmap.stage(stage).is_some() {
                phase.stage = Some(stage);
            } else {
                warnings.push(format!("Phase {id}: unbekannte Stufe {stage} entfernt"));
            }
        }
        phase.deliverables = strings(raw, "deliverables");
        phase.done_when = strings(raw, "done");
        phase.notes = strings(raw, "deps");
        if let Some(owner) = raw.get("owner").and_then(Value::as_str) {
            phase.notes.push(format!("Verantwortlich: {owner}"));
        }
        phase.from = from;
        phase.to = to;
        phase.fixed = from.is_some() && to.is_some();

        let lines = strings(raw, "tasks");
        let phase_done = kind_raw == "done";
        let hours = match (from, to) {
            (Some(from), Some(to)) if !lines.is_empty() => {
                let total = workdays(from, to) as f32 * hours_per_day;
                (total / lines.len() as f32).max(1.0)
            }
            _ => 4.0,
        };
        let finished = to.map(|t| t.min(today)).unwrap_or(today);
        for (n, line) in lines.iter().enumerate() {
            let (title, rest, struck) = task_line(line);
            let mut task = Task::new(&format!("{id}-{}", n + 1), &id, &title, hours);
            task.description = rest;
            if struck || phase_done {
                task.status = TaskStatus::Done;
                task.finished = Some(finished);
                task.evidence.push(Evidence {
                    kind: EvidenceKind::Manual,
                    reference: "Roadmap-Vorlage".into(),
                    note: "beim Import als erledigt markiert".into(),
                });
            }
            roadmap.tasks.push(task);
        }
        roadmap.phases.push(phase);
    }
    roadmap.start = earliest.unwrap_or(today);

    roadmap.decisions = items(&data, "decisions")
        .map(|d| {
            // „Fällig“ steht manchmal als Text da, z. B. „erledigt“: das ist die Antwort.
            let due_text = text(d, "due");
            let due = date(d, "due");
            let answer = Some(text(d, "answer"))
                .filter(|a| !a.is_empty())
                .or_else(|| Some(due_text).filter(|t| due.is_none() && !t.is_empty()));
            Decision {
                question: Some(text(d, "q"))
                    .filter(|q| !q.is_empty())
                    .unwrap_or_else(|| text(d, "question")),
                owner: text(d, "owner"),
                due,
                impact: text(d, "impact"),
                answer,
                decided: date(d, "decided"),
            }
        })
        .collect();

    for r in items(&data, "risks") {
        let risk = text(r, "risk");
        let (p_raw, i_raw) = (text(r, "p"), text(r, "i"));
        let mut mitigation = text(r, "mitigation");
        let mut unclear = Vec::new();
        let probability = level(&p_raw).unwrap_or_else(|| {
            unclear.push(format!("Wahrscheinlichkeit: {p_raw}"));
            Level::Low
        });
        let impact = level(&i_raw).unwrap_or_else(|| {
            unclear.push(format!("Auswirkung: {i_raw}"));
            Level::Low
        });
        if !unclear.is_empty() {
            warnings.push(format!(
                "Risiko „{}“: {} als „niedrig“ übernommen",
                risk.chars().take(40).collect::<String>(),
                unclear.join(", ")
            ));
            mitigation = format!("({}) {mitigation}", unclear.join(", "))
                .trim()
                .to_string();
        }
        roadmap.risks.push(Risk {
            risk,
            probability,
            impact,
            mitigation,
            owner: text(r, "owner"),
        });
    }

    let req_stages = data.get("reqStages").and_then(Value::as_object);
    let mut unknown_codes = Vec::new();
    roadmap.requirements = items(&data, "requirements")
        .map(|g| RequirementGroup {
            title: text(g, "title"),
            items: items(g, "items")
                .map(|it| {
                    let code = text(it, "s");
                    let label = req_stages
                        .and_then(|m| m.get(&code))
                        .map(|s| text(s, "label"))
                        .unwrap_or_default();
                    let placement =
                        placement_for(&code, &label, &roadmap.stages).unwrap_or_else(|| {
                            if !unknown_codes.contains(&code) {
                                unknown_codes.push(code.clone());
                            }
                            Placement::Clarify
                        });
                    Requirement {
                        text: Some(text(it, "t"))
                            .filter(|t| !t.is_empty())
                            .unwrap_or_else(|| text(it, "text")),
                        placement,
                    }
                })
                .collect(),
        })
        .collect();
    if !unknown_codes.is_empty() {
        warnings.push(format!(
            "Anforderungen mit unbekannter Zuordnung ({}) stehen auf „zu klären“",
            unknown_codes.join(", ")
        ));
    }
    roadmap.guardrails = items(&data, "guardrails")
        .map(|g| Guardrail {
            title: text(g, "title"),
            items: strings(g, "items"),
        })
        .collect();
    roadmap.sources = strings(&data, "sources");

    roadmap.presentation = obj
        .iter()
        .filter(|(k, _)| !KNOWN.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    roadmap.log(today, "Aus einer Roadmap-Vorlage importiert");
    roadmap.validate()?;
    Ok(TemplateImport { roadmap, warnings })
}

/// Schlüssel und Beschriftung je Einplanung, aus der importierten Vorlage oder neu.
fn requirement_codes(roadmap: &Roadmap) -> (Map<String, Value>, Vec<(Placement, String)>) {
    let mut stages = match roadmap.presentation.get("reqStages") {
        Some(Value::Object(map)) => map.clone(),
        _ => {
            let mut map = Map::new();
            for s in &roadmap.stages {
                let cls = match s.id {
                    1 => "",
                    2 => "s2",
                    _ => "s3",
                };
                map.insert(
                    format!("S{}", s.id),
                    json!({ "label": if s.short.is_empty() { format!("Stufe {}", s.id) } else { s.short.clone() }, "cls": cls }),
                );
            }
            map.insert("laufend".into(), json!({ "label": "laufend", "cls": "ok" }));
            map.insert(
                "später".into(),
                json!({ "label": "später", "cls": "muted" }),
            );
            map.insert(
                "klären".into(),
                json!({ "label": "zu klären", "cls": "warn" }),
            );
            map.insert(
                "ng".into(),
                json!({ "label": "nicht geplant", "cls": "muted" }),
            );
            map
        }
    };
    let mut codes: Vec<(Placement, String)> = Vec::new();
    for (key, value) in &stages {
        if let Some(p) = placement_for(key, &text(value, "label"), &roadmap.stages)
            && !codes.iter().any(|(q, _)| *q == p)
        {
            codes.push((p, key.clone()));
        }
    }
    // Fehlende Einplanungen ergänzen, damit jede Anforderung eine Beschriftung hat.
    let needed: Vec<Placement> = roadmap
        .requirements
        .iter()
        .flat_map(|g| g.items.iter().map(|i| i.placement.clone()))
        .collect();
    for p in needed {
        if codes.iter().any(|(q, _)| *q == p) {
            continue;
        }
        let (key, label, cls) = match &p {
            Placement::Stage(n) => (format!("S{n}"), format!("Stufe {n}"), "s3"),
            Placement::Ongoing => ("laufend".into(), "laufend".into(), "ok"),
            Placement::Later => ("später".into(), "später".into(), "muted"),
            Placement::Clarify => ("klären".into(), "zu klären".into(), "warn"),
            Placement::OutOfScope => ("ng".into(), "nicht geplant".into(), "muted"),
        };
        stages.insert(key.clone(), json!({ "label": label, "cls": cls }));
        codes.push((p, key));
    }
    (stages, codes)
}

/// Der Datenblock der Vorlage aus der Roadmap, mit berechneten Terminen.
pub fn export_template_json(roadmap: &Roadmap, today: NaiveDate) -> Result<Value, RoadmapError> {
    let plan = schedule(roadmap, today)?;
    let iso = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    let mut out: Map<String, Value> = roadmap.presentation.clone();

    let m = &roadmap.meta;
    out.insert(
        "meta".into(),
        json!({
            "title": m.title, "eyebrow": m.eyebrow, "subtitle": m.subtitle, "status": m.status,
            "stand": iso(m.updated.unwrap_or(today)), "owner": m.owner, "note": m.note,
        }),
    );
    out.insert(
        "goals".into(),
        roadmap
            .goals
            .iter()
            .filter_map(|g| {
                let mut v = json!({ "label": g.label, "date": iso(g.date?), "detail": g.detail });
                if g.primary {
                    v["primary"] = json!(true);
                }
                Some(v)
            })
            .collect(),
    );
    let facts: Vec<Value> = if roadmap.facts.is_empty() {
        let f = &plan.facts;
        let mut facts = vec![
            json!({ "label": "Fortschritt", "value": format!("{:.0} %", f.progress * 100.0),
                    "hint": format!("{:.0} h erledigt, {:.0} h offen", f.hours_done, f.hours_left) }),
            json!({ "label": "Aufgaben", "value": format!("{} von {}", f.tasks_done, f.tasks_total),
                    "hint": if f.blocked_tasks > 0 { format!("{} blockiert", f.blocked_tasks) } else { String::new() } }),
            json!({ "label": "Offene Fragen", "value": f.open_questions.to_string(), "hint": "" }),
        ];
        if let Some(finish) = f.finish {
            facts.push(json!({ "label": "Fertig voraussichtlich", "value": finish.format("%d.%m.%Y").to_string(), "hint": "nach aktueller Planung" }));
        }
        facts
    } else {
        roadmap
            .facts
            .iter()
            .map(|f| json!({ "label": f.label, "value": f.value, "hint": f.hint }))
            .collect()
    };
    out.insert("facts".into(), facts.into());
    out.insert(
        "lanes".into(),
        roadmap
            .lanes
            .iter()
            .map(|l| json!({ "id": l.id, "label": l.label }))
            .collect(),
    );
    out.insert(
        "stages".into(),
        roadmap
            .stages
            .iter()
            .map(|s| json!({ "id": s.id, "short": s.short, "label": if s.label.is_empty() { &s.short } else { &s.label }, "detail": s.detail }))
            .collect(),
    );

    let mut phases: Vec<(NaiveDate, Value)> = Vec::new();
    for p in &roadmap.phases {
        let dates = plan.phase(&p.id);
        let (Some(from), Some(to)) = (
            p.from.or(dates.map(|d| d.from)),
            p.to.or(dates.map(|d| d.to)),
        ) else {
            continue;
        };
        let top: Vec<&Task> = roadmap
            .tasks
            .iter()
            .filter(|t| t.phase == p.id && t.parent.is_none())
            .collect();
        let status = |t: &Task| roadmap.rolled_status(&t.id);
        // Ohne Aufgaben gilt eine vergangene Phase als erledigt.
        let done = if top.is_empty() {
            to < today
        } else {
            top.iter().all(|t| status(t) == TaskStatus::Done)
        };
        let kind = match (done, p.kind) {
            (true, PhaseKind::Work) => Some("done"),
            (_, PhaseKind::Work) => None,
            (_, PhaseKind::Test) => Some("test"),
            (_, PhaseKind::Support) => Some("support"),
            (_, PhaseKind::Legal) => Some("legal"),
        };
        let tasks: Vec<String> = top
            .iter()
            .map(|t| {
                let tail = if t.description.is_empty() {
                    String::new()
                } else {
                    format!(" {}", t.description)
                };
                if status(t) == TaskStatus::Done {
                    format!("~~{}~~{tail}", t.title)
                } else {
                    format!("{}{tail}", t.title)
                }
            })
            .collect();
        let mut deps: Vec<String> = p
            .depends_on
            .iter()
            .map(|d| {
                let name = roadmap.phase(d).map_or(d.as_str(), |x| x.name.as_str());
                format!("Nach „{name}“")
            })
            .collect();
        deps.extend(p.notes.iter().cloned());
        let mut v = json!({
            "id": p.id, "name": p.name, "short": if p.short.is_empty() { &p.name } else { &p.short },
            "from": iso(from), "to": iso(to), "goal": p.goal,
            "deliverables": p.deliverables, "tasks": tasks, "done": p.done_when, "deps": deps,
        });
        if let Some(lane) = &p.lane {
            v["lane"] = json!(lane);
        }
        if let Some(stage) = p.stage {
            v["stage"] = json!(stage);
        }
        if let Some(kind) = kind {
            v["kind"] = json!(kind);
        }
        phases.push((from, v));
    }
    for (n, pause) in roadmap.pauses.iter().enumerate() {
        phases.push((
            pause.from,
            json!({ "id": format!("pause-{}", n + 1), "kind": "pause", "name": pause.label,
                    "short": pause.label, "from": iso(pause.from), "to": iso(pause.to) }),
        ));
    }
    phases.sort_by_key(|(from, _)| *from);
    out.insert(
        "phases".into(),
        phases.into_iter().map(|(_, v)| v).collect(),
    );

    out.insert(
        "milestones".into(),
        roadmap
            .milestones
            .iter()
            .map(|g| {
                let date = g
                    .phase
                    .as_deref()
                    .and_then(|p| plan.phase(p))
                    .map_or(g.date, |d| d.to);
                json!({ "date": iso(date), "label": g.label,
                        "type": if g.kind == GateKind::GoLive { "golive" } else { "gate" } })
            })
            .collect(),
    );
    out.insert(
        "decisions".into(),
        roadmap
            .decisions
            .iter()
            .map(|d| {
                let mut v = json!({ "q": d.question, "owner": d.owner, "impact": d.impact });
                match (&d.answer, d.decided, d.due) {
                    (Some(a), Some(when), _) => {
                        v["q"] = json!(format!(
                            "{} Entschieden {}: {a}",
                            d.question,
                            when.format("%d.%m.%Y")
                        ));
                        v["due"] = json!(iso(when));
                    }
                    // Kurze Antwort ohne Datum steht wie in der Vorlage in der Spalte „Fällig“.
                    (Some(a), None, None) => v["due"] = json!(a),
                    (Some(a), None, Some(due)) => {
                        v["q"] = json!(format!("{} Entschieden: {a}", d.question));
                        v["due"] = json!(iso(due));
                    }
                    (None, _, Some(due)) => v["due"] = json!(iso(due)),
                    (None, _, None) => {}
                }
                v
            })
            .collect(),
    );
    out.insert(
        "risks".into(),
        roadmap
            .risks
            .iter()
            .map(|r| {
                json!({ "risk": r.risk, "p": level_text(r.probability), "i": level_text(r.impact),
                             "mitigation": r.mitigation, "owner": r.owner })
            })
            .collect(),
    );
    let (req_stages, codes) = requirement_codes(roadmap);
    if !roadmap.requirements.is_empty() {
        out.insert("reqStages".into(), Value::Object(req_stages));
    }
    out.insert(
        "requirements".into(),
        roadmap
            .requirements
            .iter()
            .map(|g| {
                json!({ "title": g.title, "items": g.items.iter().map(|i| {
                    let code = codes.iter().find(|(p, _)| *p == i.placement).map(|(_, c)| c.as_str()).unwrap_or("klären");
                    json!({ "t": i.text, "s": code })
                }).collect::<Vec<_>>() })
            })
            .collect(),
    );
    out.insert(
        "guardrails".into(),
        roadmap
            .guardrails
            .iter()
            .map(|g| json!({ "title": g.title, "items": g.items }))
            .collect(),
    );
    out.insert("sources".into(), json!(roadmap.sources));
    Ok(Value::Object(out))
}

/// Eine eigenständige HTML-Seite im Aufbau der Vorlage (ohne externe Schriften).
pub fn export_template_html(roadmap: &Roadmap, today: NaiveDate) -> Result<String, RoadmapError> {
    let data = export_template_json(roadmap, today)?;
    let json =
        serde_json::to_string_pretty(&data).map_err(|e| RoadmapError::Format(e.to_string()))?;
    // `</script>` im Text darf den Datenblock nicht beenden.
    let json = json.replace("</", "<\\/");
    let title = roadmap
        .meta
        .title
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    debug_assert!(RENDERER.contains(DATA_TAG));
    Ok(RENDERER
        .replacen("__ROADMAP_TITLE__", &title, 1)
        .replacen("__ROADMAP_DATA__", &json, 1))
}
