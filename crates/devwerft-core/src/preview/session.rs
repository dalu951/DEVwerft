//! Die offene Seite: ansehen, bedienen, ein Element beschreiben.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use base64::Engine;
use serde::Deserialize;
use serde_json::{Value, json};

use super::source::{Clues, locate};
use super::{Element, Failure, Paint, Scene, Spot};
use crate::design::{self, DesignChoice, Mode};
use crate::journey::{ProductEnv, telling};
use crate::trial::browser::{Broken, Browser, Size};
use crate::trial::stage::{Closed, Stage};
use crate::trial::visit::{COMPUTER, PHONE, first_working, without};
use crate::trial::{Unseen, find_browser, page};
use crate::url::same_origin;

const SCRIPT: &str = include_str!("scene.js");
/// So lange braucht eine Seite höchstens, um auf eine Eingabe zu reagieren.
const PATIENCE: Duration = Duration::from_secs(8);
const REACTION: Duration = Duration::from_millis(250);
const LEAKED_MESSAGE: &str =
    "Die Seite hat einen Zugangsschlüssel erhalten. Deshalb wird nichts davon angezeigt.";
const LEFT_ORIGIN_MESSAGE: &str = "Die Vorschau hat die Adresse des Produkts verlassen.";

pub struct Session<'a> {
    project: PathBuf,
    env: ProductEnv,
    secrets: Vec<String>,
    /// Fehlt nur kurz, während das Produkt neu startet.
    stage: Option<Stage>,
    browser: Browser<'a>,
    cancel: &'a AtomicBool,
    locale: &'static str,
    phone: bool,
    /// Der Zeiger steht noch auf der Seite.
    pointing: bool,
    lost: bool,
}

#[derive(Deserialize)]
struct Seen {
    elements: Vec<Element>,
    scroll: f64,
    height: f64,
    origin: String,
    page: String,
}

#[derive(Deserialize)]
struct Detail {
    kind: String,
    label: String,
    selector: String,
    html: String,
    dark: bool,
    clues: Clues,
    paints: Vec<Paint>,
}

fn closed(closed: Closed) -> Failure {
    match closed {
        Closed::Cancelled => Failure::Closed,
        Closed::Fault(fault) => Failure::Start {
            message: fault.detail,
        },
        Closed::Unseen(unseen) => match unseen {
            Unseen::NoBrowser => Failure::NoBrowser,
            Unseen::NoPage => Failure::NoPage,
            Unseen::NeedsSetup => Failure::NeedsSetup,
            Unseen::Browser { message } => Failure::Browser { message },
        },
    }
}

fn redact_failure(failure: Failure, secrets: &[String]) -> Failure {
    if secrets.is_empty() {
        return failure;
    }
    match failure {
        Failure::Start { message } => Failure::Start {
            message: without(&message, secrets),
        },
        Failure::Browser { message } => Failure::Browser {
            message: without(&message, secrets),
        },
        Failure::Other { message } => Failure::Other {
            message: without(&message, secrets),
        },
        other => other,
    }
}

fn redact_seen(seen: &mut Seen, secrets: &[String]) {
    if secrets.is_empty() {
        return;
    }
    seen.page = without(&seen.page, secrets);
    for element in &mut seen.elements {
        element.label = without(&element.label, secrets);
        element.selector = without(&element.selector, secrets);
    }
}

fn redact_spot(spot: &mut Spot, secrets: &[String]) {
    if secrets.is_empty() {
        return;
    }
    spot.label = without(&spot.label, secrets);
    spot.selector = without(&spot.selector, secrets);
    spot.html = without(&spot.html, secrets);
    spot.page = without(&spot.page, secrets);
    if let Some(text) = &mut spot.clues.text {
        *text = without(text, secrets);
    }
    spot.clues.id = without(&spot.clues.id, secrets);
    for class in &mut spot.clues.classes {
        *class = without(class, secrets);
    }
}

impl<'a> Session<'a> {
    pub(super) fn start(
        project: PathBuf,
        env: ProductEnv,
        locale: &'static str,
        own: Option<&Path>,
        cancel: &'a AtomicBool,
    ) -> Result<Self, Failure> {
        let programs = find_browser(own);
        if programs.is_empty() {
            return Err(Failure::NoBrowser);
        }
        let secrets = telling(&env);
        let stage = Stage::open(&project, &env, cancel)
            .map_err(|err| redact_failure(closed(err), &secrets))?;
        let mut browser = first_working(programs, cancel).map_err(|message| {
            redact_failure(
                Failure::Browser {
                    message: message.unwrap_or_default(),
                },
                &secrets,
            )
        })?;
        browser.secrets = secrets.clone();
        let mut session = Self {
            project,
            env,
            secrets,
            stage: Some(stage),
            browser,
            cancel,
            locale,
            phone: false,
            pointing: false,
            lost: false,
        };
        session.go("")?;
        Ok(session)
    }

    pub(super) fn alive(&self) -> bool {
        !self.lost
    }

    pub(super) fn listen(&mut self) {
        let heard = self.browser.pause(Duration::from_millis(1));
        let _ = self.checked(heard);
    }

    fn checked<T>(&mut self, result: Result<T, Broken>) -> Result<T, Failure> {
        result.map_err(|err| match err {
            Broken::Refused(message) => redact_failure(Failure::Other { message }, &self.secrets),
            Broken::Cancelled | Broken::Lost(_) => {
                self.lost = true;
                Failure::Closed
            }
        })
    }

    fn stage_url(&self) -> Result<String, Failure> {
        self.stage.as_ref().map(Stage::url).ok_or(Failure::Closed)
    }

    fn ensure_no_leak(&self) -> Result<(), Failure> {
        if self.browser.leaked {
            return Err(Failure::Other {
                message: LEAKED_MESSAGE.into(),
            });
        }
        Ok(())
    }

    fn current_origin(&mut self) -> Result<String, Failure> {
        let origin = self.browser.evaluate("location.origin");
        let origin = self.checked(origin)?;
        Ok(origin.as_str().unwrap_or_default().to_string())
    }

    /// Prüft, dass der Browser noch auf Host und Port des Produkts ist.
    /// Andernfalls kehrt er zur Produkt-URL zurück.
    fn ensure_own_origin(&mut self) -> Result<(), Failure> {
        let origin = self.current_origin()?;
        let start = self.stage_url()?;
        if !same_origin(&origin, &start) {
            self.go("")?;
            return Err(Failure::Gone);
        }
        Ok(())
    }

    fn ask(&mut self, op: &str, args: &[Value]) -> Result<Value, Failure> {
        let list: Vec<String> = std::iter::once(json!(op))
            .chain(args.iter().cloned())
            .map(|v| v.to_string())
            .collect();
        let expression = format!("{}({})", SCRIPT.trim_end(), list.join(","));
        let mut answer = self.browser.evaluate(&expression);
        // Während die Seite wechselt, gibt es kurz nichts zu befragen.
        if matches!(answer, Err(Broken::Refused(_))) {
            answer = self
                .browser
                .pause(REACTION)
                .and_then(|()| self.browser.evaluate(&expression));
        }
        self.checked(answer)
    }

    fn size(&self) -> Size {
        if self.phone { PHONE } else { COMPUTER }
    }

    /// Öffnet eine Seite des Produkts als neuer Besucher.
    fn go(&mut self, page: &str) -> Result<(), Failure> {
        let start = self.stage_url()?;
        let url = if page.is_empty() {
            start
        } else {
            format!("{}{page}", start.trim_end_matches('/'))
        };
        let size = self.size();
        let opened = self.browser.open(&url, size, self.locale);
        self.checked(opened)?;
        let shown = page::stays_empty(&mut self.browser);
        self.checked(shown).map(drop)
    }

    fn settle(&mut self) -> Result<(), Failure> {
        let started = Instant::now();
        loop {
            let waited = self.browser.pause(REACTION);
            self.checked(waited)?;
            if self.ask("ready", &[])? == true || started.elapsed() > PATIENCE {
                return Ok(());
            }
        }
    }

    pub fn scene(&mut self) -> Result<Scene, Failure> {
        self.ask("calm", &[])?;
        let mut seen = self.look()?;
        let start = self.stage_url()?;
        // Ein Link kann zu einem anderen Host oder Port führen. Dort gibt es nichts zu ändern.
        if !same_origin(&seen.origin, &start) {
            self.go("")?;
            self.ask("calm", &[])?;
            seen = self.look()?;
            if !same_origin(&seen.origin, &start) {
                return Err(Failure::Other {
                    message: LEFT_ORIGIN_MESSAGE.into(),
                });
            }
        }
        let picture = self.browser.screenshot();
        let picture = self.checked(picture)?;
        self.ensure_no_leak()?;
        redact_seen(&mut seen, &self.secrets);
        let size = self.size();
        Ok(Scene {
            picture: format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(picture)
            ),
            width: size.width,
            height: size.height,
            scroll: seen.scroll,
            full: seen.height,
            page: seen.page,
            phone: self.phone,
            elements: seen.elements,
        })
    }

    fn look(&mut self) -> Result<Seen, Failure> {
        let seen = self.ask("scene", &[])?;
        serde_json::from_value(seen).map_err(|e| Failure::Other {
            message: e.to_string(),
        })
    }

    pub fn scroll(&mut self, by: f64) -> Result<(), Failure> {
        self.ask("scrollBy", &[json!(by)])?;
        let waited = self.browser.pause(Duration::from_millis(60));
        self.checked(waited)
    }

    pub fn click(&mut self, x: f64, y: f64) -> Result<(), Failure> {
        self.pointing = true;
        let clicked = self.browser.click(x, y);
        self.checked(clicked)?;
        self.settle()
    }

    pub fn enter(&mut self, text: &str) -> Result<(), Failure> {
        let entered = self.browser.insert(text);
        self.checked(entered)?;
        self.settle()
    }

    pub fn press(&mut self, key: &str) -> Result<(), Failure> {
        let pressed = self.browser.press(key);
        self.checked(pressed)?;
        self.settle()
    }

    /// Wechselt zwischen Computer und Handy. Die Seite bleibt dieselbe.
    pub fn show_as(&mut self, phone: bool) -> Result<(), Failure> {
        self.phone = phone;
        let size = self.size();
        let changed = self
            .browser
            .resize(size)
            .and_then(|()| self.browser.reload());
        self.checked(changed)?;
        self.settle()
    }

    /// Zurück zur Startseite, als wäre niemand hier gewesen.
    pub fn restart(&mut self) -> Result<(), Failure> {
        self.go("")
    }

    /// Zeigt den neuen Stand des Projekts an derselben Stelle.
    pub fn refresh(&mut self) -> Result<(), Failure> {
        let before = self.look()?;
        if matches!(self.stage, Some(Stage::Page(_))) {
            let loaded = self.browser.reload_fresh();
            self.checked(loaded)?;
            self.settle()?;
        } else {
            // Erst beenden: Manche Produkte bestehen auf einem festen Anschluss.
            self.stage = None;
            let stage = Stage::open(&self.project, &self.env, self.cancel)
                .map_err(|err| redact_failure(closed(err), &self.secrets))?;
            self.stage = Some(stage);
            self.go(&before.page)?;
        }
        self.ask("scrollTo", &[json!(before.scroll)]).map(drop)
    }

    /// Ist dieser Text jetzt zu sehen?
    pub fn shows(&mut self, text: &str) -> Result<bool, Failure> {
        let shown = page::has(&mut self.browser, text);
        self.checked(shown)
    }

    /// Beschreibt ein Element des letzten Bildes.
    pub fn inspect(&mut self, id: usize) -> Result<Spot, Failure> {
        self.ensure_own_origin()?;
        if std::mem::take(&mut self.pointing) {
            let left = self
                .browser
                .leave()
                .and_then(|()| self.browser.pause(Duration::from_millis(400)));
            self.checked(left)?;
            // Übergänge sollen vorbei sein, bevor Farben verglichen werden.
            self.ask("calm", &[])?;
        }
        let choice = design::load(&self.project).ok().flatten();
        let tokens: Vec<String> = choice.iter().flat_map(names).collect();
        let detail = self.ask("detail", &[json!(id), json!(tokens)])?;
        let detail: Option<Detail> =
            serde_json::from_value(detail).map_err(|e| Failure::Other {
                message: e.to_string(),
            })?;
        let detail = detail.ok_or(Failure::Gone)?;
        let page = self.look_page()?;
        self.ensure_no_leak()?;
        let (direct, places) = locate(&self.project, &detail.clues);
        let values = choice.map(|c| values(&c, detail.dark)).unwrap_or_default();
        let mut spot = Spot {
            paints: detail
                .paints
                .into_iter()
                .map(|p| Paint {
                    value: values
                        .get(&format!("--{}", p.token))
                        .cloned()
                        .unwrap_or_default(),
                    ..p
                })
                .collect(),
            kind: detail.kind,
            label: detail.label,
            selector: detail.selector,
            html: detail.html,
            dark: detail.dark,
            clues: detail.clues,
            page,
            phone: self.phone,
            places,
            direct,
        };
        redact_spot(&mut spot, &self.secrets);
        Ok(spot)
    }

    fn look_page(&mut self) -> Result<String, Failure> {
        let page = self
            .browser
            .evaluate("location.pathname + location.search + location.hash");
        let page = self.checked(page)?;
        Ok(page.as_str().unwrap_or_default().to_string())
    }

    /// Bild der Seite, auf dem das Element umrahmt und nummeriert ist.
    pub fn mark(&mut self, id: usize, number: usize) -> Result<Vec<u8>, Failure> {
        self.ensure_own_origin()?;
        self.ask("calm", &[])?;
        if self.ask("mark", &[json!(id), json!(number)])? != true {
            return Err(Failure::Gone);
        }
        let picture = self.browser.screenshot();
        self.ask("unmark", &[])?;
        let picture = self.checked(picture)?;
        self.ensure_no_leak()?;
        Ok(picture)
    }

    /// Zeigt eine Wahl des Designs, ohne sie zu speichern. `None` nimmt sie
    /// zurück.
    pub fn try_out(&mut self, choice: Option<&DesignChoice>) -> Result<(), Failure> {
        let dark = self.dark()?;
        let values = choice.map(|c| values(c, dark)).unwrap_or_default();
        self.ask("tryOut", &[json!(values)])?;
        let waited = self.browser.pause(Duration::from_millis(400));
        self.checked(waited)
    }

    fn dark(&mut self) -> Result<bool, Failure> {
        Ok(self.ask("dark", &[])? == true)
    }
}

/// Variablen, die sich mit einem Handgriff ändern lassen.
fn names(choice: &DesignChoice) -> Vec<String> {
    let set = design::derive(choice);
    set.light
        .keys()
        .cloned()
        .chain(
            set.base
                .keys()
                .filter(|n| {
                    matches!(n.as_str(), "font-body" | "font-heading")
                        || (n.starts_with("radius-") && *n != "radius-full")
                })
                .cloned(),
        )
        .collect()
}

fn values(choice: &DesignChoice, dark: bool) -> BTreeMap<String, String> {
    let set = design::derive(choice);
    let dark = match set.mode {
        Mode::Auto => dark,
        mode => mode == Mode::Dark,
    };
    set.base
        .iter()
        .chain(if dark { &set.dark } else { &set.light })
        .map(|(name, value)| (format!("--{name}"), value.css()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geheimnisse_werden_aus_fehlern_und_elementen_entfernt() {
        let secrets = vec!["sk-super-geheim-123".to_string()];
        let failure = redact_failure(
            Failure::Start {
                message: "Fehler mit sk-super-geheim-123".into(),
            },
            &secrets,
        );
        assert_eq!(
            failure,
            Failure::Start {
                message: "Fehler mit [Zugangsschlüssel]".into()
            }
        );

        let mut spot = Spot {
            kind: "text".into(),
            label: "Wert sk-super-geheim-123".into(),
            selector: "#k-sk-super-geheim-123".into(),
            html: "<p>sk-super-geheim-123</p>".into(),
            page: "/?k=sk-super-geheim-123".into(),
            phone: false,
            dark: false,
            clues: Clues {
                text: Some("sk-super-geheim-123".into()),
                id: "sk-super-geheim-123".into(),
                classes: vec!["sk-super-geheim-123".into()],
                ..Clues::default()
            },
            paints: vec![],
            places: vec![],
            direct: None,
        };
        redact_spot(&mut spot, &secrets);
        assert!(!format!("{spot:?}").contains("sk-super-geheim-123"));
        assert_eq!(spot.label, "Wert [Zugangsschlüssel]");
        assert_eq!(spot.html, "<p>[Zugangsschlüssel]</p>");
    }
}
