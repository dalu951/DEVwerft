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
use crate::journey::ProductEnv;
use crate::trial::browser::{Broken, Browser, Size};
use crate::trial::stage::{Closed, Stage};
use crate::trial::visit::{COMPUTER, PHONE, first_working};
use crate::trial::{Unseen, find_browser, page};

const SCRIPT: &str = include_str!("scene.js");
/// So lange braucht eine Seite höchstens, um auf eine Eingabe zu reagieren.
const PATIENCE: Duration = Duration::from_secs(8);
const REACTION: Duration = Duration::from_millis(250);

pub struct Session<'a> {
    project: PathBuf,
    env: ProductEnv,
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
        let stage = Stage::open(&project, &env, cancel).map_err(closed)?;
        let browser = first_working(programs, cancel).map_err(|message| Failure::Browser {
            message: message.unwrap_or_default(),
        })?;
        let mut session = Self {
            project,
            env,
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
            Broken::Refused(message) => Failure::Other { message },
            Broken::Cancelled | Broken::Lost(_) => {
                self.lost = true;
                Failure::Closed
            }
        })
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
        let start = self.stage.as_ref().map(Stage::url).ok_or(Failure::Closed)?;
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
        // Ein Link kann aus dem Produkt hinausführen. Dort gibt es nichts zu ändern.
        let own = ["http://localhost:", "http://127.0.0.1:"];
        if !own.iter().any(|o| seen.origin.starts_with(o)) {
            self.go("")?;
            self.ask("calm", &[])?;
            seen = self.look()?;
        }
        let picture = self.browser.screenshot();
        let picture = self.checked(picture)?;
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
            self.stage = Some(Stage::open(&self.project, &self.env, self.cancel).map_err(closed)?);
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
        let (direct, places) = locate(&self.project, &detail.clues);
        let values = choice.map(|c| values(&c, detail.dark)).unwrap_or_default();
        Ok(Spot {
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
        })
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
        self.ask("calm", &[])?;
        if self.ask("mark", &[json!(id), json!(number)])? != true {
            return Err(Failure::Gone);
        }
        let picture = self.browser.screenshot();
        self.ask("unmark", &[])?;
        self.checked(picture)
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
