//! Misst, ob Menschen das Produkt bedienen können (ADR-0072): automatische
//! Regeln mit `axe-core` in hell und dunkel, dazu ein Durchgang nur mit der
//! Tabulatortaste. Ohne Modell. Was eine Maschine nicht beurteilen kann, sagt
//! die Oberfläche.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::browser::{Broken, Browser};
use super::page::ask;

/// Unverändert von <https://github.com/dequelabs/axe-core>, Lizenz MPL-2.0.
/// `scripts/axe.test.mjs` hält die Datei auf dem Stand von `package.json`.
const AXE: &str = include_str!("axe/axe.min.js");
/// Mehr Stellen je Regel helfen niemandem.
const MAX_PLACES: usize = 40;
/// So viele Stellen gehen in den Auftrag, der Rest folgt demselben Muster.
const TOLD: usize = 8;
const MAX_TABS: usize = 200;
/// Datum und Uhrzeit brauchen mehrere Drücke. Danach sitzt man fest.
const STUCK: usize = 12;

/// Wen oder was ein Fund betrifft, für Menschen ohne Fachwissen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BarrierKind {
    /// Schrift hebt sich zu wenig ab.
    Contrast,
    /// Knöpfe, Links oder Felder ohne Namen.
    Names,
    /// Bilder ohne Beschreibung.
    Pictures,
    /// Ohne Maus nicht benutzbar.
    Keyboard,
    /// Man sieht nicht, wo die Tastatur gerade steht.
    Focus,
    /// Für Finger zu klein.
    Touch,
    /// Vergrößern ist gesperrt.
    Zoom,
    /// Sprache oder Titel der Seite fehlt.
    Language,
    /// Vorleseprogramme verstehen den Aufbau falsch.
    Structure,
}

impl BarrierKind {
    fn of(rule: &str) -> Self {
        match rule {
            "color-contrast" | "link-in-text-block" => Self::Contrast,
            "meta-viewport" => Self::Zoom,
            "target-size" => Self::Touch,
            "focus-hidden" => Self::Focus,
            "keyboard-unreachable"
            | "keyboard-trap"
            | "scrollable-region-focusable"
            | "frame-focusable-content"
            | "server-side-image-map" => Self::Keyboard,
            "document-title"
            | "html-has-lang"
            | "html-lang-valid"
            | "html-xml-lang-mismatch"
            | "valid-lang" => Self::Language,
            "label" | "form-field-multiple-labels" => Self::Names,
            r if r.ends_with("-alt") => Self::Pictures,
            r if r.ends_with("-name") => Self::Names,
            _ => Self::Structure,
        }
    }
}

/// Eine Stelle, an der jemand hängen bleibt.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// Was dort zu lesen ist. Leer bei Elementen ohne Text.
    pub label: String,
    /// `picture`, `button`, `link`, `field`, `page` oder `part`.
    pub element: String,
    pub selector: String,
    /// Die Funktion, auf deren Seite es auffiel. `None` ist die Startseite.
    #[serde(default)]
    pub feature: Option<String>,
    /// Nur im dunklen Aussehen.
    #[serde(default)]
    pub dark: bool,
    /// Nur in Handybreite.
    #[serde(default)]
    pub phone: bool,
    /// Einzelheiten für den Agenten.
    #[serde(default)]
    pub detail: String,
}

/// Eine verletzte Regel mit allen Stellen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Barrier {
    pub kind: BarrierKind,
    pub rule: String,
    /// Worum es geht, für den Agenten.
    pub help: String,
    pub places: Vec<Place>,
}

impl Barrier {
    /// Auszug für den Auftrag.
    pub(crate) fn brief(&self) -> String {
        let mut text = format!("{} ({}):", self.help, self.rule);
        for place in self.places.iter().take(TOLD) {
            let page = match &place.feature {
                Some(feature) => format!("page after using „{feature}“"),
                None => "start page".into(),
            };
            let mode = if place.dark { ", dark mode" } else { "" };
            let phone = if place.phone { ", phone width" } else { "" };
            text.push_str(&format!(
                "\n- `{}` ({page}{mode}{phone}): {}",
                place.selector, place.detail
            ));
        }
        if self.places.len() > TOLD {
            text.push_str(&format!(
                "\n- and {} more places of the same kind",
                self.places.len() - TOLD
            ));
        }
        text
    }
}

/// Das Ergebnis über alle besuchten Seiten.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usability {
    #[serde(default)]
    pub barriers: Vec<Barrier>,
    /// Texte, deren Kontrast sich nicht messen ließ, etwa über einem Foto.
    #[serde(default)]
    pub unsure: Vec<String>,
    /// Mindestens eine Seite ließ sich nicht messen.
    #[serde(default)]
    pub partial: bool,
}

impl Usability {
    /// Zahl der Stellen, an denen jemand hängen bleibt.
    pub fn places(&self) -> usize {
        self.barriers.iter().map(|b| b.places.len()).sum()
    }

    /// Nimmt das Ergebnis eines weiteren Besuchs auf.
    pub fn merge(&mut self, more: Usability) {
        for barrier in more.barriers {
            for place in barrier.places {
                self.add(&barrier.rule, &barrier.help, place);
            }
        }
        for selector in more.unsure {
            self.doubt(selector);
        }
        self.partial |= more.partial;
    }

    fn doubt(&mut self, selector: String) {
        if !self.unsure.contains(&selector) && self.unsure.len() < MAX_PLACES {
            self.unsure.push(selector);
        }
    }

    /// Dasselbe Element zählt einmal, auch wenn es auf mehreren Seiten steht.
    fn add(&mut self, rule: &str, help: &str, place: Place) {
        let index = self.barriers.iter().position(|b| b.rule == rule);
        let barrier = match index {
            Some(i) => &mut self.barriers[i],
            None => {
                self.barriers.push(Barrier {
                    kind: BarrierKind::of(rule),
                    rule: rule.into(),
                    help: help.into(),
                    places: Vec::new(),
                });
                self.barriers.last_mut().expect("gerade angefügt")
            }
        };
        let room = barrier.places.len() < MAX_PLACES;
        let known = barrier
            .places
            .iter_mut()
            .find(|p| p.selector == place.selector && p.label == place.label);
        match known {
            // Im Dunkeln gelten andere Farben, der Agent braucht beide.
            Some(known) if place.dark && !known.dark && known.detail != place.detail => {
                if !known.detail.contains("In dark mode:") {
                    known.detail += &format!(" In dark mode: {}", place.detail);
                }
            }
            Some(_) => {}
            None if room => barrier.places.push(place),
            None => {}
        }
    }
}

/// Wo gerade gemessen wird.
pub(super) struct Spot<'a> {
    pub feature: Option<&'a str>,
    pub phone: bool,
}

/// Misst die offene Seite. Klappt das nicht, bleibt der Probelauf trotzdem
/// gültig; das Ergebnis sagt dann, dass etwas fehlt.
pub(super) fn survey(
    browser: &mut Browser,
    spot: &Spot<'_>,
    into: &mut Usability,
) -> Result<(), Broken> {
    let mut work = || -> Result<(), Broken> {
        // Als Ausdruck ausgewertet gilt das Skript auch bei strengen Regeln der Seite.
        browser.evaluate(&format!("{AXE};0"))?;
        browser.dark(false)?;
        rules(browser, spot, false, into)?;
        if !spot.phone {
            browser.dark(true)?;
            rules(browser, spot, true, into)?;
            browser.dark(false)?;
            keyboard(browser, spot, into)?;
        }
        Ok(())
    };
    match work() {
        Err(Broken::Cancelled) => Err(Broken::Cancelled),
        Err(_) => {
            into.partial = true;
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}

fn rules(
    browser: &mut Browser,
    spot: &Spot<'_>,
    dark: bool,
    into: &mut Usability,
) -> Result<(), Broken> {
    let found = ask(browser, "rules", &[])?;
    for barrier in list(&found["barriers"]) {
        enter(into, barrier, &barrier["places"], spot, dark);
    }
    for selector in list(&found["unsure"]) {
        into.doubt(text(selector));
    }
    Ok(())
}

fn enter(into: &mut Usability, rule: &Value, places: &Value, spot: &Spot<'_>, dark: bool) {
    for place in list(places) {
        into.add(
            &text(&rule["rule"]),
            &text(&rule["help"]),
            Place {
                label: text(&place["label"]),
                element: text(&place["element"]),
                selector: text(&place["selector"]),
                feature: spot.feature.map(str::to_string),
                dark,
                phone: spot.phone,
                detail: text(&place["detail"]),
            },
        );
    }
}

/// Geht die Seite nur mit der Tabulatortaste ab.
fn keyboard(browser: &mut Browser, spot: &Spot<'_>, into: &mut Usability) -> Result<(), Broken> {
    if ask(browser, "mark", &[])? == 0 {
        return Ok(());
    }
    let (mut same, mut nowhere, mut complete) = (0, 0, false);
    for _ in 0..MAX_TABS {
        browser.press("Tab")?;
        let stop = ask(browser, "stop", &[])?;
        same = if stop["same"] == true { same + 1 } else { 0 };
        nowhere += usize::from(stop["nowhere"] == true);
        // Am Ende der Seite geht es über das leere Dokument von vorn los.
        complete = stop["round"] == true || nowhere > 2;
        if complete || same >= STUCK {
            break;
        }
    }
    let found = ask(browser, "journey", &[])?;
    let mut report = |rule: &str, help: &str, places: &Value| {
        let rule = serde_json::json!({"rule": rule, "help": help});
        enter(into, &rule, places, spot, false);
    };
    if same >= STUCK {
        report(
            "keyboard-trap",
            "The Tab key cannot leave this element, keyboard users are stuck in it",
            &found["last"],
        );
    } else if complete {
        report(
            "keyboard-unreachable",
            "Reacts to the mouse but cannot be reached with the Tab key. Use a real button, link \
             or form field",
            &found["missed"],
        );
    }
    report(
        "focus-hidden",
        "Looks the same with and without keyboard focus. Give it a clearly visible \
         :focus-visible style",
        &found["dim"],
    );
    Ok(())
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(selector: &str) -> Place {
        Place {
            selector: selector.into(),
            detail: "1.9:1".into(),
            ..Place::default()
        }
    }

    #[test]
    fn zaehlt_dasselbe_element_einmal() {
        let mut all = Usability::default();
        all.add("color-contrast", "h", place("p"));
        let dark = Place {
            dark: true,
            detail: "2.2:1".into(),
            ..place("p")
        };
        let mut more = Usability {
            partial: true,
            unsure: vec!["h1".into(), "h1".into()],
            ..Usability::default()
        };
        more.add("color-contrast", "h", dark.clone());
        more.add("image-alt", "h", place("img"));
        all.merge(more.clone());
        all.merge(more);
        assert_eq!(all.places(), 2);
        assert_eq!(all.unsure, ["h1"]);
        assert!(all.partial);
        let detail = &all.barriers[0].places[0].detail;
        assert_eq!(detail, "1.9:1 In dark mode: 2.2:1");
    }

    #[test]
    fn auftrag_bleibt_kurz_und_nennt_die_seite() {
        let mut all = Usability::default();
        for i in 0..60 {
            let feature = (i == 1).then(|| "Suchen".to_string());
            all.add(
                "label",
                "Felder",
                Place {
                    feature,
                    phone: i == 2,
                    ..place(&format!("#f{i}"))
                },
            );
        }
        assert_eq!(all.places(), MAX_PLACES);
        let text = all.barriers[0].brief();
        for part in ["`#f0` (start page)", "using „Suchen“", "phone width"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(text.contains("and 32 more places") && !text.contains("#f8"));
    }

    #[test]
    fn ordnet_regeln_alltagsbegriffen_zu() {
        for (rule, kind) in [
            ("color-contrast", BarrierKind::Contrast),
            ("button-name", BarrierKind::Names),
            ("label", BarrierKind::Names),
            ("svg-img-alt", BarrierKind::Pictures),
            ("keyboard-trap", BarrierKind::Keyboard),
            ("focus-hidden", BarrierKind::Focus),
            ("target-size", BarrierKind::Touch),
            ("meta-viewport", BarrierKind::Zoom),
            ("html-has-lang", BarrierKind::Language),
            ("aria-roles", BarrierKind::Structure),
        ] {
            assert_eq!(BarrierKind::of(rule), kind, "{rule}");
        }
    }
}
