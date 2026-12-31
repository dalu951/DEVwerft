//! Bedient eine offene Seite wie ein Besucher: mit echten Klicks an der Stelle,
//! an der das Element zu sehen ist.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::browser::{Broken, Browser};
use super::model::{Failure, FailureKind};
use super::route::{Route, Step};
use super::sight::{Area, decode};

const SCRIPT: &str = include_str!("page.js");
/// So lange darf eine Reaktion dauern.
const PATIENCE: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(100);
/// Steht etwas so lange still, verrutscht es wohl nicht mehr.
const SETTLED: Duration = Duration::from_millis(100);

pub(super) fn ask(browser: &mut Browser, op: &str, args: &[Value]) -> Result<Value, Broken> {
    let mut list = vec![json!(op)];
    list.extend_from_slice(args);
    let args: Vec<String> = list.iter().map(Value::to_string).collect();
    browser.evaluate(&format!("{}({})", SCRIPT.trim_end(), args.join(",")))
}

/// Während die Seite wechselt, gibt es kurz nichts zu befragen.
fn ask_patiently(browser: &mut Browser, op: &str, args: &[Value]) -> Result<Value, Broken> {
    match ask(browser, op, args) {
        Err(Broken::Refused(_)) => {
            browser.pause(Duration::from_millis(500))?;
            ask(browser, op, args)
        }
        other => other,
    }
}

/// Was nur dem Vergleich dient, darf an einer eigenwilligen Seite scheitern,
/// ohne den Probelauf zu beenden.
fn ask_kindly(browser: &mut Browser, op: &str) -> Result<Value, Broken> {
    match ask_patiently(browser, op, &[]) {
        Err(Broken::Refused(_)) => Ok(Value::Null),
        other => other,
    }
}

/// Wartet, bis etwas zu sehen ist. `true`, wenn die Seite leer bleibt.
pub(crate) fn stays_empty(browser: &mut Browser) -> Result<bool, Broken> {
    let started = Instant::now();
    loop {
        // Nachgeladenes und Einblendungen abwarten.
        browser.pause(Duration::from_millis(500))?;
        let empty = ask_patiently(browser, "state", &[])?["empty"] == true;
        if !empty && !uniform(&browser.screenshot()?) {
            return Ok(false);
        }
        if started.elapsed() > 2 * PATIENCE {
            return Ok(true);
        }
    }
}

/// Bringt Übergänge zu Ende und nennt, was sich trotzdem bewegt oder von der
/// Uhrzeit abhängt.
pub(super) fn moving(browser: &mut Browser) -> Result<Vec<Area>, Broken> {
    let areas = ask_kindly(browser, "moving")?;
    Ok(serde_json::from_value(areas).unwrap_or_default())
}

/// Texte, die sichtbar übereinanderliegen.
pub(super) fn overlaps(browser: &mut Browser) -> Result<Vec<String>, Broken> {
    let found = ask_kindly(browser, "overlaps")?;
    let pairs: Vec<[String; 2]> = serde_json::from_value(found).unwrap_or_default();
    Ok(pairs
        .iter()
        .map(|[a, b]| format!("„{a}“ / „{b}“"))
        .collect())
}

/// Breite, die der Inhalt braucht.
pub(super) fn width(browser: &mut Browser) -> Result<u64, Broken> {
    let state = ask_patiently(browser, "state", &[])?;
    Ok(state["width"].as_f64().unwrap_or_default() as u64)
}

pub(super) fn outline(browser: &mut Browser) -> Result<String, Broken> {
    let text = ask_patiently(browser, "outline", &[])?;
    Ok(text.as_str().unwrap_or_default().to_string())
}

pub(crate) fn has(browser: &mut Browser, text: &str) -> Result<bool, Broken> {
    Ok(ask_patiently(browser, "has", &[json!(text)])? == true)
}

/// Geht einen Klickweg. `None` heißt: Es hat geklappt. `turning` läuft vor dem
/// Schritt, der am Ende etwas verschwinden lässt.
pub(super) fn walk(
    browser: &mut Browser,
    route: &Route,
    turning: &mut dyn FnMut(&mut Browser) -> Result<(), Broken>,
) -> Result<Option<Failure>, Broken> {
    let acts = route.steps.iter().any(Step::acts);
    if acts && let Some(proven) = already_true(browser, route)? {
        return Ok(Some(proven));
    }
    let removes = removing_step(&route.steps);
    for (i, step) in route.steps.iter().enumerate() {
        if removes == Some(i) {
            turning(browser)?;
        }
        let (kind, what, detail) = match perform(browser, step) {
            Ok(None) => continue,
            Ok(Some(failure)) => failure,
            // Ein einzelner abgelehnter Befehl ist kein kaputter Browser.
            Err(Broken::Refused(err)) => (FailureKind::Page, String::new(), err),
            Err(err) => return Err(err),
        };
        let shows = match outline(browser) {
            Ok(text) => text,
            Err(Broken::Refused(_)) => String::new(),
            Err(err) => return Err(err),
        };
        return Ok(Some(Failure {
            step: i + 1,
            kind,
            what,
            detail: format!(
                "Step {} ({}) failed: {detail}\nThe page showed at that moment:\n{shows}",
                i + 1,
                serde_json::to_string(step).unwrap_or_default()
            ),
        }));
    }
    Ok(None)
}

/// Der Schritt, der das verschwinden lässt, was am Ende weg sein soll.
fn removing_step(steps: &[Step]) -> Option<usize> {
    matches!(steps.last(), Some(Step::Gone { .. })).then_some(())?;
    steps
        .iter()
        .rposition(|s| s.acts() && !matches!(s, Step::Reload))
}

/// Ein Beweis, der schon vor dem ersten Klick gilt, ist keiner.
fn already_true(browser: &mut Browser, route: &Route) -> Result<Option<Failure>, Broken> {
    let Some((text, wanted)) = route.steps.last().and_then(|s| match s {
        Step::Expect { text } => Some((text, true)),
        // Verschwinden kann nur, was zwischendurch zu sehen war.
        Step::Gone { text } => {
            let seen = route.steps.iter().any(|s| match s {
                Step::Expect { text: t } | Step::Type { text: t, .. } => t.contains(text.as_str()),
                _ => false,
            });
            (!seen).then_some((text, false))
        }
        _ => None,
    }) else {
        return Ok(None);
    };
    Ok((has(browser, text)? == wanted).then(|| Failure {
        step: route.steps.len(),
        kind: FailureKind::ProvesNothing,
        what: text.clone(),
        detail: format!(
            "The last step proves nothing: it is already true for „{text}“ before the first step. \
             Choose text that only appears because of the steps."
        ),
    }))
}

type Problem = (FailureKind, String, String);

fn perform(browser: &mut Browser, step: &Step) -> Result<Option<Problem>, Broken> {
    let done = match step {
        Step::Click { on } => click(browser, on, false)?,
        Step::Type { on, text } => {
            let blocked = click(browser, on, true)?;
            if blocked.is_some() {
                return Ok(blocked);
            }
            let ready = ask(browser, "prepare", &[json!(on), json!(text)])?;
            if ready["done"] != true && ready.get("error").is_none() {
                browser.insert(text)?;
            }
            refused(&ready, on)
        }
        Step::Choose { on, text } => wait(browser, |b| {
            let answer = ask_patiently(b, "choose", &[json!(on), json!(text)])?;
            Ok(refused(&answer, on))
        })?,
        Step::Press { key } => {
            browser.press(key)?;
            None
        }
        Step::Reload => {
            // Was gerade gespeichert wird, soll noch ankommen.
            browser.pause(Duration::from_millis(300))?;
            browser.reload()?;
            None
        }
        Step::Expect { text } => wait(browser, |b| {
            Ok((!has(b, text)?).then(|| {
                let detail = format!("„{text}“ is not visible.");
                (FailureKind::NotShown, text.clone(), detail)
            }))
        })?,
        Step::Gone { text } => wait(browser, |b| {
            Ok(has(b, text)?.then(|| {
                let detail = format!("„{text}“ is still visible.");
                (FailureKind::StillShown, text.clone(), detail)
            }))
        })?,
    };
    if done.is_none() && step.acts() {
        browser.pause(TICK)?;
    }
    Ok(done)
}

/// Klickt, sobald das Ziel zweimal am selben Ort steht. Lädt die Seite noch etwas
/// nach, verrutscht es sonst zwischen Messen und Klicken.
fn click(browser: &mut Browser, on: &str, field: bool) -> Result<Option<Problem>, Broken> {
    let started = Instant::now();
    let mut before = Value::Null;
    loop {
        let mut at = Value::Null;
        let blocked = wait(browser, |b| {
            at = ask_patiently(b, "locate", &[json!(on), json!(field)])?;
            Ok(refused(&at, on))
        })?;
        if blocked.is_some() {
            return Ok(blocked);
        }
        // Was sich dauernd bewegt, muss trotzdem anklickbar sein.
        if at["place"] == before || started.elapsed() > PATIENCE {
            let place = |name: &str| at[name].as_f64().unwrap_or_default();
            browser.click(place("x"), place("y"))?;
            return Ok(None);
        }
        before = at["place"].take();
        browser.pause(SETTLED)?;
    }
}

fn refused(answer: &Value, on: &str) -> Option<Problem> {
    let by = answer["by"].as_str().unwrap_or_default();
    let (kind, detail) = match answer["error"].as_str()? {
        "covered" => (
            FailureKind::Covered,
            format!("„{on}“ is covered by „{by}“, a visitor cannot click it."),
        ),
        "disabled" => (FailureKind::Disabled, format!("„{on}“ is disabled.")),
        _ if by.is_empty() => (
            FailureKind::NotFound,
            format!("There is no visible element „{on}“."),
        ),
        _ => (FailureKind::NotFound, format!("„{on}“ only offers: {by}.")),
    };
    Some((kind, on.to_string(), detail))
}

/// Wiederholt `look`, bis es klappt oder die Geduld zu Ende ist.
fn wait(
    browser: &mut Browser,
    mut look: impl FnMut(&mut Browser) -> Result<Option<Problem>, Broken>,
) -> Result<Option<Problem>, Broken> {
    let started = Instant::now();
    loop {
        let problem = look(browser)?;
        if problem.is_none() || started.elapsed() > PATIENCE {
            return Ok(problem);
        }
        browser.pause(TICK)?;
    }
}

/// Besteht das Bild nur aus einer Farbe? Dann sieht auch ein Mensch nichts,
/// etwa bei weißer Schrift auf weißem Grund.
fn uniform(png: &[u8]) -> bool {
    let Some(image) = decode(png) else {
        return false;
    };
    let first = &image.pixels[..image.samples];
    image
        .pixels
        .chunks_exact(image.samples)
        .all(|p| p.iter().zip(first).all(|(a, b)| a.abs_diff(*b) <= 4))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 2, 2);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn erkennt_einfarbige_bilder() {
        assert!(uniform(&picture(&[250; 12])));
        let mut pixels = [250; 12];
        pixels[7] = 0;
        assert!(!uniform(&picture(&pixels)));
        assert!(!uniform(b"kein bild"));
    }

    #[test]
    fn findet_den_schritt_der_etwas_entfernt() {
        let click = Step::Click { on: "x".into() };
        let gone = Step::Gone {
            text: "Brot".into(),
        };
        let expect = Step::Expect {
            text: "Brot".into(),
        };
        let removes = [click.clone(), expect.clone(), click.clone()];
        let with = |end: &[Step]| removing_step(&[&removes[..], end].concat());
        assert_eq!(with(&[Step::Reload, gone.clone()]), Some(2));
        assert_eq!(with(&[expect]), None);
        assert_eq!(removing_step(&[gone]), None);
    }

    #[test]
    fn nennt_gruende_verstaendlich() {
        let covered = refused(&json!({"error":"covered","by":"Hinweis"}), "Neu").unwrap();
        assert_eq!(covered.0, FailureKind::Covered);
        assert!(covered.2.contains("Hinweis"));
        let options = refused(&json!({"error":"not-found","by":"A, B"}), "Art").unwrap();
        assert!(options.2.contains("only offers: A, B"));
        assert!(refused(&json!({"x":1}), "Neu").is_none());
    }
}
