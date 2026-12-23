//! Ein ganzer Besuch: Produkt bereitstellen, ansehen, jede Funktion benutzen,
//! alles wieder abbauen.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sha1::{Digest, Sha1};

use super::browser::{Broken, Browser, Noise, Size};
use super::find::find_browser;
use super::model::{Failure, Fault, FaultKind, Unseen, folder};
use super::page;
use super::route::Route;
use super::stage::{Closed, Stage};
use super::usable::{Spot, Usability, survey};
use crate::storage::write_atomic;

pub(crate) const COMPUTER: Size = Size {
    width: 1280,
    height: 800,
    scale: 1,
    mobile: false,
};
pub(crate) const PHONE: Size = Size {
    width: 390,
    height: 844,
    scale: 2,
    mobile: true,
};
/// Ein paar Pixel zu viel stören niemanden.
const SLACK: u64 = 8;

/// Was angesehen werden soll.
pub struct Look<'a> {
    pub project: &'a Path,
    /// Sprache des Produkts (`de` oder `en`).
    pub language: &'a str,
    pub routes: &'a [Route],
}

/// Ein begangener Klickweg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    pub route: Route,
    pub failure: Option<Failure>,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Visit {
    pub unseen: Option<Unseen>,
    pub faults: Vec<Fault>,
    pub pictures: Vec<String>,
    pub tried: Vec<Tried>,
    /// Bedienbarkeit der Startseite und jeder Seite am Ende eines Klickwegs.
    pub usability: Option<Usability>,
    /// Was die Startseite zeigt, für den Auftrag an den Agenten.
    pub outline: String,
    /// Der Mensch hat angehalten, alles andere ist unvollständig.
    pub cancelled: bool,
}

/// Besucht das Produkt. `own` ist der Ordner eines nachgeladenen Browsers.
pub fn visit(look: &Look<'_>, own: Option<&Path>, cancel: &AtomicBool) -> Visit {
    let mut visit = Visit::default();
    let stage = match Stage::open(look.project, cancel) {
        Ok(stage) => stage,
        Err(Closed::Unseen(unseen)) => {
            visit.unseen = Some(unseen);
            return visit;
        }
        Err(Closed::Fault(fault)) => {
            visit.faults.push(fault);
            return visit;
        }
        Err(Closed::Cancelled) => {
            visit.cancelled = true;
            return visit;
        }
    };
    let result = first_working(find_browser(own), cancel)
        .and_then(|mut browser| tour(&mut browser, &stage.url(), look, &mut visit));
    match result {
        Ok(()) => {}
        Err(_) if cancel.load(Ordering::Relaxed) => visit.cancelled = true,
        Err(None) => visit.unseen = Some(Unseen::NoBrowser),
        Err(Some(message)) => visit.unseen = Some(Unseen::Browser { message }),
    }
    visit
}

pub(crate) fn locale(language: &str) -> &'static str {
    if language == "en" { "en-US" } else { "de-DE" }
}

/// Legt ein Bild unter diesem Namen ab. `None`, wenn das nicht ging.
type Keep<'a> = dyn Fn(&mut Browser, String) -> Result<Option<String>, Broken> + 'a;

/// `None`: Es gibt keinen Browser. Sonst die letzte Meldung.
pub(crate) type Stopped = Option<String>;

pub(crate) fn first_working(
    found: Vec<PathBuf>,
    cancel: &AtomicBool,
) -> Result<Browser<'_>, Stopped> {
    let mut last = None;
    for program in found {
        match Browser::start(&program, cancel) {
            Ok(browser) => return Ok(browser),
            Err(err) => last = message(err),
        }
    }
    Err(last)
}

pub(crate) fn message(err: Broken) -> Stopped {
    Some(match err {
        Broken::Cancelled => String::new(),
        Broken::Lost(text) | Broken::Refused(text) => text,
    })
}

fn tour(
    browser: &mut Browser,
    url: &str,
    look: &Look<'_>,
    visit: &mut Visit,
) -> Result<(), Stopped> {
    let dir = folder(look.project).map_err(|e| Some(e.to_string()))?;
    let locale = locale(look.language);
    let keep = |browser: &mut Browser, name: String| -> Result<Option<String>, Broken> {
        let png = browser.screenshot()?;
        Ok(write_atomic(&dir.join(&name), &png).is_ok().then_some(name))
    };

    if !start_page(browser, url, locale, visit, &keep)? {
        return Ok(());
    }
    for route in look.routes {
        let name = file_name(&route.feature);
        let mut walk = || -> Result<Tried, Broken> {
            browser.open(url, COMPUTER, locale)?;
            page::stays_empty(browser)?;
            let mut before = keep(browser, format!("{name}-vorher.png"))?;
            // Was verschwinden soll, muss auf dem ersten Bild noch da sein.
            let failure = page::walk(browser, route, &mut |browser| {
                before = keep(browser, format!("{name}-vorher.png"))?;
                Ok(())
            })?;
            let after = keep(browser, format!("{name}-nachher.png"))?;
            Ok(Tried {
                route: route.clone(),
                failure,
                before,
                after,
            })
        };
        let tried = walk().map_err(message)?;
        complain(&browser.noise, Some(&route.feature), &mut visit.faults);
        visit.tried.push(tried);
        let spot = Spot {
            feature: Some(&route.feature),
            phone: false,
        };
        survey(browser, &spot, visit.usability.get_or_insert_default()).map_err(message)?;
    }
    Ok(())
}

/// Sieht die Startseite in beiden Breiten an. `false`, wenn sie nicht
/// benutzbar ist und sich alles Weitere erübrigt.
fn start_page(
    browser: &mut Browser,
    url: &str,
    locale: &str,
    visit: &mut Visit,
    keep: &Keep<'_>,
) -> Result<bool, Stopped> {
    for (size, name) in [(COMPUTER, "start-computer.png"), (PHONE, "start-handy.png")] {
        match browser.open(url, size, locale) {
            Err(Broken::Refused(err)) => {
                visit.faults.push(Fault {
                    kind: FaultKind::Load,
                    detail: format!("The start page could not be opened: {err}"),
                });
                return Ok(false);
            }
            other => other.map_err(message)?,
        }
        let empty = page::stays_empty(browser).map_err(message)?;
        visit
            .pictures
            .extend(keep(browser, name.into()).map_err(message)?);
        if let Some(status) = browser.noise.status.filter(|s| *s >= 400) {
            visit.faults.push(Fault {
                kind: FaultKind::Load,
                detail: format!("The start page answers with status {status}."),
            });
            return Ok(false);
        }
        if empty {
            visit.faults.push(Fault {
                kind: FaultKind::Blank,
                detail: format!(
                    "The start page stays empty in a real browser at a width of {} pixels: no \
                     visible text, picture or control after ten seconds.{}",
                    size.width,
                    heard(&browser.noise)
                ),
            });
            return Ok(false);
        }
        if size.mobile {
            let width = page::width(browser).map_err(message)?;
            if width > u64::from(size.width) + SLACK {
                visit.faults.push(Fault {
                    kind: FaultKind::Phone,
                    detail: format!(
                        "On a phone that is {} pixels wide the start page needs {width} pixels, \
                         so it is cut off or tiny. Check the viewport meta tag and wide elements.",
                        size.width
                    ),
                });
            }
        } else {
            visit.outline = page::outline(browser).map_err(message)?;
        }
        complain(&browser.noise, None, &mut visit.faults);
        let spot = Spot {
            feature: None,
            phone: size.mobile,
        };
        survey(browser, &spot, visit.usability.get_or_insert_default()).map_err(message)?;
    }
    Ok(true)
}

/// Was die Seite gemeldet hat, als Anhang für den Agenten.
fn heard(noise: &Noise) -> String {
    let lines: Vec<&str> = noise
        .errors
        .iter()
        .chain(&noise.missing)
        .map(String::as_str)
        .collect();
    if lines.is_empty() {
        String::new()
    } else {
        format!("\nThe browser reported:\n- {}", lines.join("\n- "))
    }
}

/// Sammelt Meldungen je Art, jede nur einmal.
fn complain(noise: &Noise, feature: Option<&str>, faults: &mut Vec<Fault>) {
    for (kind, lines, intro) in [
        (
            FaultKind::Errors,
            &noise.errors,
            "The browser console reports errors:",
        ),
        (
            FaultKind::Missing,
            &noise.missing,
            "The page asks for files of its own that do not exist:",
        ),
    ] {
        for line in lines {
            let index = faults.iter().position(|f| f.kind == kind);
            let fault = match index {
                Some(i) => &mut faults[i],
                None => {
                    faults.push(Fault {
                        kind,
                        detail: intro.into(),
                    });
                    faults.last_mut().expect("gerade angefügt")
                }
            };
            if !fault.detail.contains(line.as_str()) {
                fault.detail.push_str(&format!("\n- {line}"));
                if let Some(feature) = feature {
                    fault
                        .detail
                        .push_str(&format!(" (while using „{feature}“)"));
                }
            }
        }
    }
}

fn file_name(feature: &str) -> String {
    let hash = Sha1::digest(feature.as_bytes());
    let hex: String = hash.iter().take(5).map(|b| format!("{b:02x}")).collect();
    format!("funktion-{hex}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sammelt_meldungen_je_art_und_nur_einmal() {
        let noise = Noise {
            errors: vec!["TypeError: x".into()],
            missing: vec!["404 /a.js".into()],
            ..Noise::default()
        };
        let mut faults = Vec::new();
        complain(&noise, None, &mut faults);
        complain(&noise, Some("Suchen"), &mut faults);
        assert_eq!(faults.len(), 2);
        assert_eq!(faults[0].detail.matches("TypeError").count(), 1);
        assert!(heard(&noise).contains("404 /a.js"));
        assert_eq!(heard(&Noise::default()), "");
        assert_ne!(file_name("a"), file_name("b"));
    }
}
