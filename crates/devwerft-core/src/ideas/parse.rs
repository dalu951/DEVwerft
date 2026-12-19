//! Liest die Vorschläge aus der Schlussantwort des Agenten.
//!
//! Agenten halten sich nicht immer genau an das Format: mal steht Text um den
//! JSON-Block, mal fehlt die Hülle `{"ideas": …}`, mal fehlt ein Feld. Was sich
//! sinnvoll lesen lässt, wird genommen; einzelne kaputte Einträge fallen weg.

use serde_json::Value;

use super::IdeaError;
use super::book::Proposal;

/// Kandidaten für den JSON-Teil, der beste zuerst.
fn candidates(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    // Eingezäunte Blöcke, der letzte zuerst (die Schlussantwort steht am Ende).
    let mut fenced = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("```") {
        let after = &rest[start + 3..];
        let body_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let Some(end) = after[body_start..].find("```") else {
            break;
        };
        fenced.push(&after[body_start..body_start + end]);
        rest = &after[body_start + end + 3..];
    }
    out.extend(fenced.into_iter().rev());
    if let (Some(a), Some(b)) = (text.find('{'), text.rfind('}'))
        && a < b
    {
        out.push(&text[a..=b]);
    }
    if let (Some(a), Some(b)) = (text.find('['), text.rfind(']'))
        && a < b
    {
        out.push(&text[a..=b]);
    }
    out
}

fn proposals_from(value: Value) -> Option<Vec<Proposal>> {
    let list = match value {
        Value::Array(list) => list,
        Value::Object(mut map) => match map.remove("ideas").or_else(|| map.remove("ideen")) {
            Some(Value::Array(list)) => list,
            _ => return None,
        },
        _ => return None,
    };
    Some(
        list.into_iter()
            .filter_map(|mut item| {
                // „null“ und unbekannte Werte nicht am ganzen Eintrag scheitern lassen.
                if let Value::Object(map) = &mut item {
                    for key in ["kind", "effort"] {
                        let known = matches!(
                            (key, map.get(key).and_then(Value::as_str)),
                            ("kind", Some("next_step" | "improvement" | "quality"))
                                | ("effort", Some("small" | "medium" | "large"))
                        );
                        if !known {
                            map.remove(key);
                        }
                    }
                    if map.get("phase").is_some_and(|v| !v.is_string()) {
                        map.remove("phase");
                    }
                }
                serde_json::from_value::<Proposal>(item).ok()
            })
            .filter(|p| !p.title.trim().is_empty())
            .collect(),
    )
}

/// Vorschläge aus der Antwort. Fehler, wenn sich gar nichts lesen lässt.
pub fn parse_reply(text: &str) -> Result<Vec<Proposal>, IdeaError> {
    for candidate in candidates(text) {
        if let Ok(value) = serde_json::from_str::<Value>(candidate.trim())
            && let Some(list) = proposals_from(value)
        {
            return Ok(list);
        }
    }
    let start: String = text.trim().chars().take(160).collect();
    Err(IdeaError::Reply(if start.is_empty() {
        "leere Antwort".into()
    } else {
        start
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ideas::{Effort, IdeaKind};

    #[test]
    fn liest_eingezaeunten_block_mit_text_drumherum() {
        let text = "Ich habe mich umgesehen.\n```json\n{\"ideas\": [{\"kind\": \"quality\", \"title\": \"Tests für Export\", \"detail\": \"d\", \"why\": \"w\", \"effort\": \"small\", \"phase\": \"basis\", \"acceptance\": [\"grün\"]}]}\n```\nViel Erfolg!";
        let list = parse_reply(text).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, IdeaKind::Quality);
        assert_eq!(list[0].effort, Effort::Small);
        assert_eq!(list[0].phase.as_deref(), Some("basis"));
        assert_eq!(list[0].acceptance, vec!["grün"]);
    }

    #[test]
    fn nimmt_den_letzten_block() {
        let text = "```\nnicht json\n```\nund dann\n```json\n[{\"title\": \"B\"}]\n```";
        assert_eq!(parse_reply(text).unwrap()[0].title, "B");
    }

    #[test]
    fn verzeiht_fehlende_und_falsche_felder() {
        let text = r#"{"ideas": [{"title": "A", "kind": "feature", "effort": null, "phase": null}, {"kind": "quality"}, {"title": "  "}]}"#;
        let list = parse_reply(text).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].kind, IdeaKind::NextStep);
        assert_eq!(list[0].effort, Effort::Medium);
        assert_eq!(list[0].phase, None);
    }

    #[test]
    fn rohes_json_ohne_zaun_und_deutsche_huelle() {
        assert_eq!(
            parse_reply(r#"Hier: {"ideen": [{"title": "X"}]}"#).unwrap()[0].title,
            "X"
        );
        assert_eq!(parse_reply(r#"[{"title": "Y"}]"#).unwrap()[0].title, "Y");
    }

    #[test]
    fn fehler_ohne_json() {
        assert!(matches!(
            parse_reply("Ich konnte nichts finden."),
            Err(IdeaError::Reply(t)) if t.starts_with("Ich konnte")
        ));
        assert!(matches!(parse_reply(""), Err(IdeaError::Reply(t)) if t == "leere Antwort"));
        assert!(parse_reply(r#"{"anders": 1}"#).is_err());
    }
}
