//! Zurückgesetzte Dateien im Verlauf und Abzweige davon (ADR-0075).

use devwerft_core::git::CommitInfo;
use devwerft_core::harness::{HarnessKind, SessionEvent};
use devwerft_core::history::handoff::{Language, State, branch_brief, session_brief};
use devwerft_core::history::{Entry, SessionRecord};

fn turn(record: &mut SessionRecord, task: &str, checkpoint: &str, answer: &str) {
    record.begin_turn(task, 1);
    record.set_checkpoint(checkpoint);
    record.apply(
        &SessionEvent::Finished {
            success: true,
            summary: answer.into(),
            session_id: Some("agent".into()),
            cost_usd: None,
            tokens: None,
        },
        2,
    );
}

fn session() -> SessionRecord {
    let mut record = SessionRecord::new("s1", "/p".into(), HarnessKind::Claude, 1);
    turn(&mut record, "Export bauen", "c1", "Export steht.");
    turn(&mut record, "Tests dazu", "c2", "Tests stehen.");
    turn(&mut record, "Alles umbauen", "c3", "Umgebaut.");
    record
}

fn tasks(record: &SessionRecord) -> Vec<&str> {
    let texts = record.standing().into_iter().filter_map(|e| match e {
        Entry::Task { text, .. } => Some(text.as_str()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn zurueckgenommene_auftraege_zaehlen_nicht_mehr() {
    let mut record = session();
    let entry = record.reset("c2", "r1", 5).unwrap();
    assert_eq!(
        entry,
        Entry::Reset {
            task: Some("Tests dazu".into()),
            to: "c2".into(),
            checkpoint: "r1".into(),
        }
    );
    assert_eq!(tasks(&record), ["Export bauen"]);
    let brief = session_brief(&record, None, Language::De);
    assert!(brief.contains("> Export steht."), "{brief}");
    assert!(!brief.contains("umbauen"), "{brief}");

    // Das Zurücksetzen selbst lässt sich umkehren.
    assert!(matches!(
        record.reset("r1", "r2", 6).unwrap(),
        Entry::Reset { task: None, .. }
    ));
    assert_eq!(tasks(&record).len(), 3);
    record.reset("r2", "r3", 7).unwrap();
    turn(&mut record, "Anders", "c4", "Gut.");
    assert_eq!(tasks(&record), ["Export bauen", "Anders"]);

    assert!(record.reset("fremd", "r4", 8).is_err());
    assert!(record.knows("c4") && record.knows("r3") && !record.knows("fremd"));
}

#[test]
fn der_agent_erfaehrt_einmal_vom_zuruecksetzen() {
    let mut record = session();
    assert_eq!(record.brief_agent("Weiter"), "Weiter");
    record.reset("c3", "r1", 5).unwrap();
    let told = record.brief_agent("Weiter");
    assert!(told.starts_with("Weiter\n"), "{told}");
    assert!(told.contains("vor dem Auftrag „Alles umbauen“"), "{told}");
    turn(&mut record, "Weiter", "c4", "Ja.");
    assert_eq!(record.brief_agent("Noch was"), "Noch was");
}

#[test]
fn ein_abzweig_kennt_nur_was_davor_war() {
    let record = session();
    let brief = branch_brief(&record, "c3", None, Language::De).unwrap();
    assert!(
        brief.contains("1. Export bauen\n2. Tests dazu\n"),
        "{brief}"
    );
    assert!(brief.contains("> Tests stehen."));
    assert!(!brief.contains("Umgebaut"));
    assert!(brief.ends_with("## Mein nächster Auftrag\n\nAlles umbauen"));
    assert!(!brief.contains("noch offen ist"));

    // Vor dem ersten Auftrag beginnt die neue Sitzung einfach mit ihm.
    let first = branch_brief(&record, "c1", None, Language::En).unwrap();
    assert_eq!(first, "Export bauen");
    assert_eq!(branch_brief(&record, "c9", None, Language::En), None);
}

#[test]
fn verworfene_commits_stehen_als_verworfen_da() {
    let commit = |id: &str, summary: &str| CommitInfo {
        id: id.into(),
        summary: summary.into(),
        author: "Ada".into(),
        time: 5,
    };
    let mut state = State {
        commits: vec![commit("b", "feat: Umbau"), commit("a", "feat: Export")],
        ..State::default()
    };
    state.discard_after("a");
    let brief = branch_brief(&session(), "c3", Some(&state), Language::De).unwrap();
    assert!(brief.contains("feat: Export"), "{brief}");
    assert!(!brief.contains("feat: Umbau"), "{brief}");
    assert!(brief.contains("zurückgenommen): 1\n"), "{brief}");
}

#[test]
fn alte_verlaeufe_bleiben_lesbar() {
    let old = r#"{"type":"task","text":"x"}"#;
    let entry: Entry = serde_json::from_str(old).unwrap();
    assert!(matches!(
        &entry,
        Entry::Task {
            checkpoint: None,
            ..
        }
    ));
    assert_eq!(serde_json::to_string(&entry).unwrap(), old);
}
