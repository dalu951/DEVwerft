//! Klickwege: Was ein Besucher tut, um eine Funktion zu benutzen, und woran
//! man sieht, dass es geklappt hat. Der Agent kennt den Code und schlägt sie
//! vor. Ausführen und beurteilen ist nicht seine Sache.

use serde::{Deserialize, Serialize};

use super::model::Failure;
use crate::foreign::{NOTICE, Source, fence};
use crate::research::report::{fenced_blocks, first_object};

const MAX_STEPS: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Step {
    Click {
        on: String,
    },
    /// Ersetzt den Inhalt eines Feldes.
    Type {
        on: String,
        text: String,
    },
    /// Wählt einen Eintrag einer Auswahlliste.
    Choose {
        on: String,
        text: String,
    },
    /// Eine Taste, z. B. `Enter`.
    Press {
        key: String,
    },
    Reload,
    /// Dieser Text muss zu sehen sein.
    Expect {
        text: String,
    },
    /// Dieser Text darf nicht mehr zu sehen sein.
    Gone {
        text: String,
    },
}

impl Step {
    /// Verändert der Schritt etwas, oder sieht er nur nach?
    pub fn acts(&self) -> bool {
        !matches!(self, Self::Expect { .. } | Self::Gone { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub feature: String,
    pub steps: Vec<Step>,
}

impl Route {
    /// Zieht den Klickweg nach, wenn der Mensch einen Text selbst geändert hat.
    /// Sonst müsste ein Agent ihn neu suchen.
    pub fn follow(&mut self, old: &str, new: &str) {
        let norm = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let old = norm(old);
        for step in &mut self.steps {
            let (Step::Click { on: name }
            | Step::Type { on: name, .. }
            | Step::Choose { on: name, .. }
            | Step::Expect { text: name }
            | Step::Gone { text: name }) = step
            else {
                continue;
            };
            if norm(name) == old {
                *name = new.to_string();
            }
        }
    }
}

/// Was der Agent zu einer Funktion sagt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Route(Route),
    /// Warum sie sich nicht vorführen lässt.
    Skip(String),
    /// Der bekannte Klickweg stimmt, das Produkt ist kaputt.
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub feature: String,
    pub answer: Answer,
    /// Nummer des Wunsches, der diese Änderung verlangt, ab 1.
    pub wish: Option<usize>,
}

/// Ein aufgehobener Klickweg, der nicht mehr klappt, und die Wünsche, die ihn
/// geändert haben könnten (ADR-0125).
pub(crate) struct Guarded {
    pub route: Route,
    pub failure: Failure,
    pub wishes: Vec<String>,
}

#[derive(Deserialize)]
struct Reply {
    routes: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    feature: usize,
    #[serde(default)]
    steps: Vec<Step>,
    #[serde(default)]
    skip: Option<String>,
    #[serde(default)]
    keep: bool,
    #[serde(default)]
    wish: Option<usize>,
}

/// Liest die Antwort des Agenten: je Funktion ein Klickweg oder ein Grund,
/// warum es keinen gibt. Was fehlt, bleibt weg.
pub fn parse_routes(text: &str, features: &[String]) -> Result<Vec<Proposal>, String> {
    let mut reason = "no JSON object found".to_string();
    for candidate in fenced_blocks(text).into_iter().chain(first_object(text)) {
        let reply = match serde_json::from_str::<Reply>(&candidate) {
            Ok(reply) => reply,
            Err(err) => {
                reason = err.to_string();
                continue;
            }
        };
        let mut found: Vec<Proposal> = Vec::new();
        for entry in reply.routes {
            let Some(feature) = entry
                .feature
                .checked_sub(1)
                .and_then(|i| features.get(i))
                .filter(|f| !found.iter().any(|known| known.feature == **f))
            else {
                continue;
            };
            let skip = entry.skip.filter(|s| !s.trim().is_empty());
            let answer = match skip {
                _ if entry.keep => Answer::Keep,
                Some(why) => Answer::Skip(why.trim().chars().take(300).collect()),
                None if sound(&entry.steps) => Answer::Route(Route {
                    feature: feature.clone(),
                    steps: entry.steps,
                }),
                None => continue,
            };
            found.push(Proposal {
                feature: feature.clone(),
                answer,
                wish: entry.wish,
            });
        }
        if !found.is_empty() {
            return Ok(found);
        }
        reason = "no route with 1 to 20 steps whose last step is expect or gone".into();
    }
    Err(reason)
}

/// Ein Klickweg muss mit einem Beweis enden.
pub(super) fn sound(steps: &[Step]) -> bool {
    let filled = |s: &str| !s.trim().is_empty();
    steps.len() <= MAX_STEPS
        && steps.last().is_some_and(|s| !s.acts())
        && steps.iter().all(|step| match step {
            Step::Click { on } | Step::Type { on, .. } => filled(on),
            Step::Choose { on, text } => filled(on) && filled(text),
            Step::Press { key: text } | Step::Expect { text } | Step::Gone { text } => filled(text),
            Step::Reload => true,
        })
}

const RULES: &str = r#"Rules for the steps:
- Each route starts on the start page as a brand-new visitor with empty browser storage. If the product has a sign-in, the route signs up first with invented data. Products with their own server share one initially empty database between the routes, so use a different invented text in each route.
- "on" names an element the way the visitor sees it: the button text, the label or the placeholder of a field. Only if it has no visible name, use "css:" followed by a CSS selector.
- "text" of expect and gone is short text that is literally visible on the page.
- Text that only stands in the field you typed it into does not count as visible. Expect it where the product shows it, or reload first.
- The last step must be expect or gone, and it must prove the feature: the text must not already be true before the first step. A route may consist of expect alone only if the feature is nothing but showing something.
- Confirmation dialogs of the browser are accepted automatically. New windows, downloads, file uploads, camera and other websites are not available.
- Do exactly what the current code supports. Never describe what it should do.
- If a feature cannot be shown this way, or a later wish removed it, give "skip" with one short plain sentence in {language} instead of steps.

Reply with a single JSON object in a ```json block:
{"routes":[{"feature":1,"steps":[{"do":"type","on":"Name","text":"Milk"},{"do":"click","on":"Add"},{"do":"expect","text":"Milk"}]},{"feature":2,"skip":"..."}]}
Possible steps: {"do":"click","on":""}, {"do":"type","on":"","text":""} (dates as 2026-01-31), {"do":"choose","on":"","text":"visible option"}, {"do":"press","key":"Enter"}, {"do":"reload"}, {"do":"expect","text":""}, {"do":"gone","text":""}. At most 20 steps per route."#;

/// Auftrag für die Klickwege. `failed` sind Wege, die gerade gescheitert sind.
pub(crate) fn ask_routes(
    product: &str,
    language: &str,
    features: &[String],
    wishes: &[String],
    outline: &str,
    failed: &[(Route, Failure)],
    guarded: &[Guarded],
) -> String {
    let list: String = features
        .iter()
        .enumerate()
        .map(|(i, f)| format!("{}. {f}\n", i + 1))
        .collect();
    let wishes = if wishes.is_empty() {
        String::new()
    } else {
        format!(
            "\nWishes the user added later, they take precedence:\n- {}\n",
            wishes.join("\n- ")
        )
    };
    let failed: String = failed
        .iter()
        .map(|(route, failure)| {
            format!(
                "\nThis route for „{}“ just failed: {}\nReason: {}\nIf the route does not match \
                 the code, correct it. If the route is right and the product is broken, return it \
                 unchanged.\n",
                route.feature,
                serde_json::to_string(&route.steps).unwrap_or_default(),
                failure.detail
            )
        })
        .collect();
    let guarded: String = guarded.iter().map(protected).collect();
    format!(
        "Devwerft opens the finished product in a real browser and uses every feature once, to \
         prove to a user who cannot program that it works. Read the code and write down the \
         clicks. Do not edit files and do not run commands.\n\n<product>\n{product}\n</product>\n\
         {wishes}\nFeatures:\n{list}\nWhat the start page currently shows:\n{}\n{NOTICE}\n{failed}{guarded}\n{}",
        fence(Source::Page, outline),
        RULES.replace("{language}", language)
    )
}

/// Ein bestandener Weg ist ein Test. Ihn an das kaputte Produkt anzupassen,
/// würde den Fehler verstecken.
fn protected(guarded: &Guarded) -> String {
    let wishes: String = (1..)
        .zip(&guarded.wishes)
        .map(|(nr, wish)| format!("{nr}. {wish}\n"))
        .collect();
    format!(
        "\nThis route for „{}“ is a permanent test. It passed before and now fails: {}\n\
         Reason: {}\nSince then the user wished:\n{wishes}\
         If one of these wishes asks for a change of exactly this feature, return the route \
         that fits the code now, or \"skip\" if the wish removed the feature, and add \
         \"wish\" with the number of that wish. If the failure is only a side effect of a wish \
         about something else, or if in doubt, return {{\"feature\":number,\"keep\":true}}: then \
         the product gets repaired, not the test.\n",
        guarded.route.feature,
        serde_json::to_string(&guarded.route.steps).unwrap_or_default(),
        guarded.failure.detail
    )
}

pub(crate) fn ask_again(reason: &str, language: &str) -> String {
    format!(
        "Devwerft could not read your answer ({reason}). Reply again with ONLY the JSON object.\n{}",
        RULES.replace("{language}", language)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features() -> Vec<String> {
        vec!["Eintragen".into(), "Mailen".into(), "Suchen".into()]
    }

    #[test]
    fn liest_wege_und_gruende() {
        let text = r#"Hier:
```json
{"routes":[
 {"feature":1,"steps":[{"do":"type","on":"Name","text":"Milch"},{"do":"press","key":"Enter"},{"do":"expect","text":"Milch"}]},
 {"feature":1,"steps":[{"do":"expect","text":"doppelt"}]},
 {"feature":2,"skip":" Verschickt E-Mails. "},
 {"feature":3,"steps":[{"do":"click","on":"Suchen"}]},
 {"feature":9,"steps":[{"do":"expect","text":"x"}]}]}
```"#;
        let found = parse_routes(text, &features()).unwrap();
        assert_eq!(found.len(), 2, "ohne Beweis und unbekannt fällt weg");
        let Answer::Route(route) = &found[0].answer else {
            panic!("{found:?}");
        };
        assert_eq!(route.feature, "Eintragen");
        assert!(route.steps[0].acts() && !route.steps[2].acts());
        assert_eq!(found[1].answer, Answer::Skip("Verschickt E-Mails.".into()));
        assert_eq!(found[0].wish, None);
    }

    #[test]
    fn liest_ob_ein_wunsch_den_weg_aendert() {
        let text = r#"{"routes":[{"feature":1,"keep":true},
            {"feature":2,"wish":2,"steps":[{"do":"expect","text":"x"}]}]}"#;
        let found = parse_routes(text, &features()).unwrap();
        assert_eq!(found[0].answer, Answer::Keep);
        assert_eq!(found[1].wish, Some(2));
    }

    #[test]
    fn unbrauchbare_antworten_werden_begruendet() {
        assert!(parse_routes("Klar!", &features()).is_err());
        let err = parse_routes(
            r#"{"routes":[{"feature":1,"steps":[{"do":"fly"}]}]}"#,
            &features(),
        )
        .unwrap_err();
        assert!(err.contains("fly"), "{err}");
        let err = parse_routes(r#"{"routes":[{"feature":1}]}"#, &features()).unwrap_err();
        assert!(err.contains("last step"));
        assert!(ask_again(&err, "German").contains("last step"));
    }

    #[test]
    fn auftrag_nennt_funktionen_wuensche_und_fehlschlaege() {
        let route = Route {
            feature: "Eintragen".into(),
            steps: vec![Step::Expect {
                text: "Milch".into(),
            }],
        };
        let failure = Failure {
            step: 1,
            kind: super::super::FailureKind::NotShown,
            what: "Milch".into(),
            detail: "nothing there".into(),
        };
        let text = ask_routes(
            "Liste",
            "German",
            &features(),
            &["ohne Mails".into()],
            "button Neu",
            &[(route.clone(), failure.clone())],
            &[Guarded {
                route,
                failure,
                wishes: vec!["grüner Knopf".into()],
            }],
        );
        for part in [
            "2. Mailen",
            "- ohne Mails",
            "button Neu",
            "nothing there",
            "in German",
            "permanent test",
            "1. grüner Knopf",
            r#"{"feature":number,"keep":true}"#,
        ] {
            assert!(text.contains(part), "{part}");
        }
    }
}
