//! Import und Export im Format der Roadmap-Vorlage (HTML mit Datenblock).

use chrono::NaiveDate;
use devwerft_core::roadmap::{
    GateKind, Level, PhaseKind, Placement, RoadmapError, TaskStatus, export_template_html,
    export_template_json, import_template,
};
use serde_json::Value;

const VORLAGE: &str = include_str!("fixtures/roadmap/vorlage-beispiel.html");

fn heute() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
}

fn original() -> Value {
    let start = VORLAGE.find(r#"id="roadmap-data">"#).unwrap() + 18;
    let end = VORLAGE[start..].find("</script>").unwrap() + start;
    serde_json::from_str(&VORLAGE[start..end]).unwrap()
}

#[test]
fn import_uebernimmt_aufbau_termine_und_status() {
    let import = import_template(VORLAGE, heute()).unwrap();
    let r = &import.roadmap;

    assert_eq!(r.meta.title, "Werkstatt-App Roadmap");
    assert_eq!(r.meta.updated, NaiveDate::from_ymd_opt(2026, 12, 1));
    assert_eq!(r.start, NaiveDate::from_ymd_opt(2026, 11, 23).unwrap());
    assert_eq!(r.facts[0].value, "5");
    assert_eq!(r.stages[1].date, NaiveDate::from_ymd_opt(2027, 3, 1));

    assert_eq!(r.phases.len(), 3, "die Pause wird keine Phase");
    assert_eq!(r.pauses[0].label, "Weihnachtspause");
    assert!(r.phases.iter().all(|p| p.fixed));
    assert_eq!(r.phase("test").unwrap().kind, PhaseKind::Test);
    assert_eq!(r.phase("bau").unwrap().notes, vec!["Zugang zum Server"]);

    let erledigt = r.task("bau-1").unwrap();
    assert_eq!(erledigt.title, "Datenmodell klären");
    assert_eq!(erledigt.description, "erledigt 01.12.");
    assert_eq!(erledigt.status, TaskStatus::Done);
    let offen = r.task("bau-2").unwrap();
    assert_eq!(offen.status, TaskStatus::Open);
    // 10 Arbeitstage zu je 4 h auf zwei Aufgaben verteilt.
    assert!((offen.estimate_hours - 20.0).abs() < f32::EPSILON);

    assert_eq!(r.milestones[1].kind, GateKind::GoLive);
    assert_eq!(r.decisions[1].answer.as_deref(), Some("erledigt"));
    assert_eq!(r.risks[0].probability, Level::High);
    assert_eq!(r.risks[1].probability, Level::Low);
    assert!(r.risks[1].mitigation.contains("entfallen"));

    let placements: Vec<Placement> = r.requirements[0]
        .items
        .iter()
        .map(|i| i.placement.clone())
        .collect();
    assert_eq!(
        placements,
        vec![
            Placement::Stage(1),
            Placement::Stage(2),
            Placement::Clarify,
            Placement::Ongoing,
            Placement::Later,
            Placement::OutOfScope,
            Placement::Clarify,
        ]
    );
    assert!(r.presentation.contains_key("mapping"));
    assert!(r.presentation.contains_key("reqStages"));

    assert_eq!(import.warnings.len(), 2, "{:?}", import.warnings);
    assert!(import.warnings.iter().any(|w| w.contains("Altes Risiko")));
    assert!(import.warnings.iter().any(|w| w.contains("XY")));
}

#[test]
fn export_gibt_die_vorlage_zurueck() {
    let r = import_template(VORLAGE, heute()).unwrap().roadmap;
    let out = export_template_json(&r, heute()).unwrap();
    let orig = original();

    for key in [
        "meta",
        "goals",
        "facts",
        "lanes",
        "stages",
        "milestones",
        "decisions",
        "mapping",
        "reqStages",
        "guardrails",
        "sources",
        "requirementsTitle",
    ] {
        assert_eq!(out[key], orig[key], "Abschnitt {key}");
    }
    let phases = out["phases"].as_array().unwrap();
    assert_eq!(phases.len(), 4);
    assert_eq!(phases[0]["kind"], "done", "vergangene Phase ohne Aufgaben");
    assert_eq!(phases[1], orig["phases"][1]);
    assert_eq!(phases[2]["kind"], "pause");
    assert_eq!(phases[3]["tasks"], orig["phases"][3]["tasks"]);
    assert_eq!(out["risks"][0], orig["risks"][0]);
    let codes: Vec<&str> = out["requirements"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["s"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec!["S1", "S2", "KW49", "laufend", "später", "ng", "KW49"]
    );

    // Ein zweiter Durchlauf ändert nichts mehr.
    let html = export_template_html(&r, heute()).unwrap();
    let again = import_template(&html, heute()).unwrap().roadmap;
    assert_eq!(export_template_json(&again, heute()).unwrap(), out);
}

#[test]
fn html_export_ist_eigenstaendig_und_sicher() {
    let mut r = import_template(VORLAGE, heute()).unwrap().roadmap;
    r.meta.title = "A <b>&</b> B".into();
    let html = export_template_html(&r, heute()).unwrap();

    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<title>A &lt;b&gt;&amp;&lt;/b&gt; B</title>"));
    assert!(!html.contains("__ROADMAP_"));
    assert!(!html.contains("googleapis"), "keine externen Schriften");
    // Der Text „</script>“ einer Aufgabe beendet den Datenblock nicht.
    assert_eq!(html.matches("</script>").count(), 2);
    assert!(html.contains(r"einarbeiten <\/script> prüfen"));
}

#[test]
fn neue_roadmap_bekommt_eckdaten_und_beschriftungen() {
    let mut r = import_template(VORLAGE, heute()).unwrap().roadmap;
    r.facts.clear();
    r.presentation.clear();
    let out = export_template_json(&r, heute()).unwrap();

    let labels: Vec<&str> = out["facts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["label"].as_str().unwrap())
        .collect();
    assert!(labels.contains(&"Fortschritt") && labels.contains(&"Aufgaben"));
    let stages = out["reqStages"].as_object().unwrap();
    for key in ["S1", "S2", "laufend", "später", "klären", "ng"] {
        assert!(stages.contains_key(key), "{key}");
    }
    assert!(out.get("mapping").is_none());
}

#[test]
fn reines_json_geht_und_fremdes_wird_abgelehnt() {
    let json = serde_json::to_string(&original()).unwrap();
    assert!(import_template(&json, heute()).is_ok());
    assert!(matches!(
        import_template("<html><body>Hallo</body></html>", heute()),
        Err(RoadmapError::Format(_))
    ));
    assert!(matches!(
        import_template(r#"<script id="roadmap-data">{kaputt</script>"#, heute()),
        Err(RoadmapError::Format(_))
    ));
}
