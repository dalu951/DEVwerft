//! Formulare, mit denen Agenten und ihre MCP-Server über JSON-RPC nachfragen:
//! hin zu Fragen für die Oberfläche und mit den Antworten zurück (ADR-0082).

use serde_json::{Map, Value, json};

use super::stream::{Question, QuestionOption};

/// Zusätze, unter denen OpenCode und Antigravity CLI eine eigene Antwort
/// erwarten.
const CUSTOM: [&str; 2] = ["_custom", "_other"];

/// Fragen, wie das Modell sie selbst gestellt hat.
pub(super) fn questions(raw: &Value) -> Vec<Question> {
    let mut all: Vec<Question> = Vec::new();
    for (at, asked) in raw.as_array().into_iter().flatten().enumerate() {
        let text = |from: &Value, key: &str| from[key].as_str().unwrap_or_default().to_string();
        let question = text(asked, "question");
        if question.is_empty() {
            continue;
        }
        all.push(Question {
            question: unique(&all, &question, at),
            header: text(asked, "header"),
            options: asked["options"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|option| QuestionOption {
                    label: text(option, "label"),
                    description: text(option, "description"),
                })
                .filter(|option| !option.label.is_empty())
                .collect(),
            multi_select: asked["multiSelect"] == true,
        });
    }
    all
}

/// Antworten kommen unter ihrer Frage zurück, sie muss eindeutig sein.
fn unique(before: &[Question], text: &str, at: usize) -> String {
    match before.iter().any(|q| q.question == text) {
        true => format!("{text} ({})", at + 1),
        false => text.to_string(),
    }
}

/// Macht aus einem Formular Fragen für die Oberfläche. `raw` sind die Fragen,
/// wie das Modell sie gestellt hat; Kimi Code lässt sie im Formular weg. Die
/// Felder daneben sagen, wie die Antworten zurück ins Formular kommen.
pub(super) fn form(params: &Value, raw: Option<&Value>) -> (Vec<Question>, Vec<Value>) {
    let empty = Map::new();
    let properties = params
        .pointer("/requestedSchema/properties")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut shown: Vec<_> = properties
        .iter()
        .filter(|(key, _)| {
            !CUSTOM
                .iter()
                .filter_map(|end| key.strip_suffix(end))
                .any(|base| properties.contains_key(base))
        })
        .collect();
    // Die Felder heißen q0, q1 und so weiter; q10 kommt nach q9.
    shown.sort_by_key(|(key, _)| (key.len(), *key));
    let message = params["message"].as_str().unwrap_or_default();
    let raw = raw
        .and_then(Value::as_array)
        .filter(|raw| raw.len() == shown.len());
    let mut questions: Vec<Question> = Vec::new();
    let mut fields = Vec::new();
    for (at, (key, schema)) in shown.iter().enumerate() {
        let title = schema["title"].as_str().unwrap_or_default();
        let text = raw
            .and_then(|raw| raw[at]["question"].as_str())
            .or_else(|| schema["description"].as_str())
            .or_else(|| Some(message).filter(|m| shown.len() == 1 && !m.is_empty()))
            .unwrap_or(if title.is_empty() { key } else { title });
        let text = unique(&questions, text, at);
        let multiple = schema["type"] == "array";
        let from = if multiple { &schema["items"] } else { *schema };
        let options = options(from);
        let custom = CUSTOM
            .map(|end| format!("{key}{end}"))
            .into_iter()
            .find(|custom| properties.contains_key(custom));
        fields.push(json!({
            "key": key,
            "question": text,
            "multiple": multiple,
            "type": from["type"],
            "custom": custom,
            "options": options
                .iter()
                .map(|(option, value)| json!({ "label": option.label, "value": value }))
                .collect::<Vec<_>>(),
        }));
        questions.push(Question {
            // Antigravity CLI nennt die Frage selbst als Titel.
            header: Some(title)
                .filter(|t| *t != text)
                .unwrap_or_default()
                .into(),
            question: text,
            options: options.into_iter().map(|(option, _)| option).collect(),
            multi_select: multiple,
        });
    }
    (questions, fields)
}

fn options(schema: &Value) -> Vec<(QuestionOption, Value)> {
    let option = |label: &str, description: &str, value: Value| {
        let (label, description) = (label.to_string(), description.to_string());
        (QuestionOption { label, description }, value)
    };
    let titled = schema["oneOf"].as_array().or(schema["anyOf"].as_array());
    if let Some(titled) = titled {
        return titled
            .iter()
            .filter_map(|o| {
                let value = o["const"].as_str()?;
                let label = o["title"].as_str().unwrap_or(value);
                let description = o["description"].as_str().unwrap_or_default();
                Some(option(label, description, json!(value)))
            })
            .collect();
    }
    if let Some(plain) = schema["enum"].as_array() {
        return plain
            .iter()
            .filter_map(Value::as_str)
            .map(|value| option(value, "", json!(value)))
            .collect();
    }
    if schema["type"] == "boolean" {
        return vec![
            option("Ja", "", json!(true)),
            option("Nein", "", json!(false)),
        ];
    }
    Vec::new()
}

/// Trägt die Antworten ins Formular ein. Eigener Text, für den es dort kein
/// Feld gibt, kommt gesondert zurück und muss dem Agenten gesagt werden.
pub(super) fn filled(
    fields: &Value,
    chosen: &Map<String, Value>,
) -> (Map<String, Value>, Vec<String>) {
    let mut content = Map::new();
    let mut own = Vec::new();
    for field in fields.as_array().into_iter().flatten() {
        let question = field["question"].as_str().unwrap_or_default();
        let key = field["key"].as_str().unwrap_or_default().to_string();
        let answer = chosen
            .get(question)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let known: Vec<(&str, &Value)> = field["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| Some((o["label"].as_str()?, &o["value"])))
            .collect();
        let rest = if field["multiple"] == true {
            let (values, rest) = split(answer, &known);
            if !values.is_empty() {
                content.insert(key, json!(values));
            }
            rest
        } else if let Some((_, value)) = known.iter().find(|(label, _)| *label == answer) {
            content.insert(key, (*value).clone());
            String::new()
        } else if known.is_empty()
            && let Some(value) = typed(field["type"].as_str(), answer)
        {
            content.insert(key, value);
            String::new()
        } else {
            answer.to_string()
        };
        if rest.is_empty() {
            continue;
        }
        match field["custom"].as_str() {
            Some(custom) => {
                content.insert(custom.to_string(), json!(rest));
            }
            None => own.push(format!("The user's own answer to \"{question}\": {rest}")),
        }
    }
    (content, own)
}

/// Eine Antwort in ein Feld ohne Auswahl.
fn typed(kind: Option<&str>, answer: &str) -> Option<Value> {
    match kind {
        Some("integer") => answer.parse::<i64>().ok().map(|n| json!(n)),
        Some("number") => answer.parse::<f64>().ok().map(|n| json!(n)),
        _ => Some(json!(answer)),
    }
}

/// Mehrere Antworten stehen durch Komma getrennt in einem Text. Auch die
/// Auswahlmöglichkeiten selbst können Kommas enthalten.
fn split<'a>(answer: &str, known: &[(&str, &'a Value)]) -> (Vec<&'a Value>, String) {
    let mut values = Vec::new();
    let mut own: Vec<&str> = Vec::new();
    let mut left = answer;
    while !left.is_empty() {
        let hit = known
            .iter()
            .filter(|(label, _)| {
                left.strip_prefix(label)
                    .is_some_and(|after| after.is_empty() || after.starts_with(", "))
            })
            .max_by_key(|(label, _)| label.len());
        let part = match hit {
            Some((label, value)) => {
                values.push(*value);
                label.len()
            }
            None => {
                let end = left.find(", ").unwrap_or(left.len());
                own.push(&left[..end]);
                end
            }
        };
        left = left[part..].strip_prefix(", ").unwrap_or("");
    }
    (values, own.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auswahl_darf_kommas_enthalten() {
        let (one, two, three) = (json!(1), json!(2), json!(3));
        let known = [("Ja", &one), ("Ja, sofort", &two), ("Nein", &three)];
        let (values, own) = split("Ja, sofort, Nein, vielleicht, später", &known);
        assert_eq!(values, [&two, &three]);
        assert_eq!(own, "vielleicht, später");
        assert_eq!(split("Jahr", &known), (vec![], "Jahr".to_string()));
    }
}
