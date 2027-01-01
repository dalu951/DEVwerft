//! Ein ganzer Besuch: Produkt bereitstellen, ansehen, jede Funktion benutzen,
//! alles wieder abbauen.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha1::{Digest, Sha1};

use super::browser::{Broken, Browser, Noise, Size};
use super::find::find_browser;
use super::model::{DIR, Failure, Fault, FaultKind, Unseen, folder, picture_file};
use super::page;
use super::route::Route;
use super::sight::{Mosaic, Shot, View, of};
use super::stage::{Closed, Stage};
use super::usable::{Spot, Usability, survey};
use super::weigh::{Weight, lighten, time, weigh};
use crate::journey::telling;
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
    /// So sah die Startseite früher aus. Leer: nicht vergleichen (ADR-0138).
    pub earlier: &'a [Shot],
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
    /// Die Startseite in beiden Breiten und wo sie anders aussieht als früher.
    pub shots: Vec<Shot>,
    pub changed: Vec<View>,
    /// Was sie am Handy lädt (ADR-0155).
    pub weight: Option<Weight>,
    /// Was die Startseite zeigt, für den Auftrag an den Agenten.
    pub outline: String,
    /// Ein Zugangsschlüssel kam beim Browser an. Bilder gibt es dann keine.
    pub leaked: bool,
    /// Der Mensch hat angehalten, alles andere ist unvollständig.
    pub cancelled: bool,
}

/// Besucht das Produkt. `own` ist der Ordner eines nachgeladenen Browsers.
pub fn visit(look: &Look<'_>, own: Option<&Path>, cancel: &AtomicBool) -> Visit {
    visit_with(look, &[], own, cancel)
}

/// Dasselbe mit Zugangsschlüsseln für das Produkt (ADR-0129). Im Ergebnis, das
/// ein Agent zu sehen bekommt, stehen sie nie.
pub fn visit_with(
    look: &Look<'_>,
    env: &[(String, String)],
    own: Option<&Path>,
    cancel: &AtomicBool,
) -> Visit {
    let secrets = telling(env);
    let mut visit = tour_of(look, env, &secrets, own, cancel);
    if !secrets.is_empty() {
        conceal(&mut visit, look.project, &secrets);
    }
    visit
}

/// Nimmt Schlüssel aus allen Texten. Kam einer im Browser an, könnte er auch auf
/// den Bildern stehen, dann verschwinden sie.
fn conceal(visit: &mut Visit, project: &Path, secrets: &[String]) {
    visit.outline = without(&visit.outline, secrets);
    clear(&mut visit.unseen, secrets);
    clear(&mut visit.faults, secrets);
    clear(&mut visit.usability, secrets);
    clear(&mut visit.shots, secrets);
    clear(&mut visit.weight, secrets);
    for tried in &mut visit.tried {
        clear(&mut tried.failure, secrets);
    }
    if !visit.leaked {
        return;
    }
    visit.shots.clear();
    visit.changed.clear();
    visit.weight = None;
    let taken = visit
        .tried
        .iter_mut()
        .flat_map(|t| [&mut t.before, &mut t.after]);
    let names = taken.filter_map(Option::take);
    for name in names.chain(std::mem::take(&mut visit.pictures)) {
        let _ = std::fs::remove_file(project.join(DIR).join(name));
    }
}

pub(crate) fn without(text: &str, secrets: &[String]) -> String {
    let replace = |text: String, needle: &str| {
        if !needle.is_empty() && text.contains(needle) {
            text.replace(needle, "[Zugangsschlüssel]")
        } else {
            text
        }
    };
    secrets.iter().fold(text.to_string(), |text, secret| {
        let text = replace(text, secret);
        let text = replace(text, &super::browser::url_encoded(secret));
        replace(text, &super::browser::url_encoded_lower(secret))
    })
}

fn clear<T: Serialize + DeserializeOwned + Default>(value: &mut T, secrets: &[String]) {
    fn walk(value: &mut Value, secrets: &[String]) {
        match value {
            Value::String(text) => *text = without(text, secrets),
            Value::Array(list) => list.iter_mut().for_each(|v| walk(v, secrets)),
            Value::Object(map) => map.values_mut().for_each(|v| walk(v, secrets)),
            _ => {}
        }
    }
    let mut json = serde_json::to_value(&*value).unwrap_or_default();
    walk(&mut json, secrets);
    *value = serde_json::from_value(json).unwrap_or_default();
}

fn tour_of(
    look: &Look<'_>,
    env: &[(String, String)],
    secrets: &[String],
    own: Option<&Path>,
    cancel: &AtomicBool,
) -> Visit {
    let mut visit = Visit::default();
    let stage = match Stage::open(look.project, env, cancel) {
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
    let result = first_working(find_browser(own), cancel).and_then(|mut browser| {
        browser.secrets = secrets.to_vec();
        let done = tour(&mut browser, &stage.url(), look, &mut visit);
        visit.leaked = browser.leaked;
        done
    });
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

    if !start_page(browser, url, look, visit, &keep, &dir)? {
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
    look: &Look<'_>,
    visit: &mut Visit,
    keep: &Keep<'_>,
    dir: &Path,
) -> Result<bool, Stopped> {
    let locale = locale(look.language);
    for view in View::ALL {
        let size = view.size();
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
        let moving = page::moving(browser).map_err(message)?;
        let picture = keep(browser, view.picture().into()).map_err(message)?;
        visit.pictures.extend(picture.clone());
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
            // Vor allem anderen: Messungen holen selbst noch etwas.
            visit.weight = Some(weigh(browser).map_err(message)?);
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
        let overlaps = page::overlaps(browser).map_err(message)?;
        let spot = Spot {
            feature: None,
            phone: size.mobile,
        };
        survey(browser, &spot, visit.usability.get_or_insert_default()).map_err(message)?;
        if let Some(weight) = visit.weight.as_mut().filter(|_| size.mobile) {
            lighten(browser, dir, weight).map_err(message)?;
        }
        let Some(picture) = picture else {
            continue;
        };
        let shot = Shot {
            view,
            picture,
            commit: String::new(),
            moving,
            overlaps,
        };
        if let Some(earlier) = of(look.earlier, view)
            && looks_different(browser, url, look, earlier, &shot).map_err(message)?
        {
            visit.changed.push(view);
        }
        visit.shots.push(shot);
    }
    if let Some(weight) = &mut visit.weight {
        time(browser, url, locale, weight).map_err(message)?;
    }
    Ok(true)
}

/// Sieht die Startseite anders aus als auf `earlier`? Erst ein zweiter Blick
/// zeigt, ob das an der Änderung liegt oder die Seite immer wieder anders ist.
fn looks_different(
    browser: &mut Browser,
    url: &str,
    look: &Look<'_>,
    earlier: &Shot,
    now: &Shot,
) -> Result<bool, Broken> {
    let size = now.view.size();
    let read = |shot: &Shot| {
        let png = std::fs::read(picture_file(look.project, &shot.picture)?).ok()?;
        Mosaic::new(&png, size.width, &shot.moving)
    };
    let (Some(before), Some(mut after)) = (read(earlier), read(now)) else {
        return Ok(false);
    };
    if !after.differs(&before) {
        return Ok(false);
    }
    let mut again = || {
        browser.open(url, size, locale(look.language))?;
        page::stays_empty(browser)?;
        let moving = page::moving(browser)?;
        Ok((browser.screenshot()?, moving))
    };
    match again() {
        Ok((png, moving)) => {
            if let Some(again) = Mosaic::new(&png, size.width, &moving) {
                after.settle(&again);
            }
        }
        // Der erste Blick gilt auch ohne den zweiten.
        Err(Broken::Refused(_)) => {}
        Err(err) => return Err(err),
    }
    Ok(after.differs(&before))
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
    fn schluessel_verschwinden_aus_allem_was_ein_agent_sieht() {
        let key = "ab\"c-geheim-123";
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(DIR)).unwrap();
        let picture = dir.path().join(DIR).join("a.png");
        std::fs::write(&picture, "bild").unwrap();
        let mut visit = Visit {
            outline: format!("Text {key}"),
            faults: vec![Fault {
                kind: FaultKind::Start,
                detail: format!("Error: {key} refused"),
            }],
            unseen: Some(Unseen::Browser {
                message: key.into(),
            }),
            pictures: vec!["a.png".into()],
            ..Visit::default()
        };
        conceal(&mut visit, dir.path(), &[key.into()]);
        assert!(!format!("{visit:?}").contains("geheim"));
        assert_eq!(visit.faults[0].detail, "Error: [Zugangsschlüssel] refused");
        assert!(picture.exists());
        visit.leaked = true;
        conceal(&mut visit, dir.path(), &[key.into()]);
        assert!(visit.pictures.is_empty() && !picture.exists());
    }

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

    #[test]
    fn maskiert_url_kodierte_schluessel_gross_und_klein() {
        let key = "Ab+Geheim/1=2";
        let upper = "Ab%2BGeheim%2F1%3D2";
        let lower = "Ab%2bGeheim%2f1%3d2";
        let text = format!("roh={key} gross={upper} klein={lower}");
        let masked = without(&text, &[key.into()]);
        assert_eq!(
            masked,
            "roh=[Zugangsschlüssel] gross=[Zugangsschlüssel] klein=[Zugangsschlüssel]"
        );
    }
}
