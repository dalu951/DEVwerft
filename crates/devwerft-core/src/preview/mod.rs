//! Ändern per Klick in der Vorschau (ADR-0071). Zeigt ein Produkt als Bild,
//! auf dem jedes Element wählbar ist, und weiß, woher es kommt.
//!
//! - [`Preview`] hält Produkt und Browser offen, in einem eigenen Faden.
//! - [`locate`] und [`replace`] finden und ändern Texte im Quelltext.
//! - [`compose`] macht aus angehefteten Wünschen einen Auftrag.

mod session;
mod source;
mod wish;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::journey::ProductEnv;

pub use session::Session;
pub use source::{Clues, Direct, MAX_TEXT, Place, SourceError, locate, replace};
pub use wish::{MAX_PINS, Pin, WishError, compose, split};

/// Danach schließt sich eine vergessene Vorschau von selbst.
const IDLE: Duration = Duration::from_secs(15 * 60);
const TICK: Duration = Duration::from_millis(200);

/// Ein Element, das auf dem Bild zu sehen ist. Maße in Bildpunkten der Seite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub id: usize,
    pub kind: String,
    pub label: String,
    pub selector: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub parent: Option<usize>,
}

/// Was gerade zu sehen ist.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scene {
    /// Bild als `data:`-Adresse.
    pub picture: String,
    pub width: u32,
    pub height: u32,
    /// Wie weit geblättert ist und wie hoch die ganze Seite.
    pub scroll: f64,
    pub full: f64,
    /// Adresse innerhalb des Produkts, z. B. `/#/liste`.
    pub page: String,
    pub phone: bool,
    pub elements: Vec<Element>,
}

/// Ein Teil des Aussehens, den eine Variable des Designs bestimmt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paint {
    /// `text`, `background`, `border`, `font` oder `corners`.
    pub part: String,
    /// Name ohne `--`, z. B. `color-primary`.
    pub token: String,
    /// Der Wert, der gerade gilt.
    #[serde(default)]
    pub value: String,
}

/// Ein gewähltes Element mit allem, was seine Änderung braucht.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub kind: String,
    pub label: String,
    pub selector: String,
    pub html: String,
    pub page: String,
    pub phone: bool,
    /// Die Seite zeigt gerade ihre dunkle Fassung.
    pub dark: bool,
    pub clues: Clues,
    pub paints: Vec<Paint>,
    pub places: Vec<Place>,
    /// `None`, wenn das Element keinen eigenen Text hat.
    pub direct: Option<Direct>,
}

/// Warum die Vorschau nicht weiterkommt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum Failure {
    #[error("Die Vorschau ist geschlossen.")]
    Closed,
    #[error("Auf diesem Rechner fehlt ein passender Browser.")]
    NoBrowser,
    #[error("Das Produkt hat keine Seite.")]
    NoPage,
    #[error("Das Produkt startet nur mit eigenen Zugangsdaten.")]
    NeedsSetup,
    #[error("Das Produkt startet nicht: {message}")]
    Start { message: String },
    #[error("Der Browser ließ sich nicht benutzen: {message}")]
    Browser { message: String },
    #[error("Diese Stelle ist nicht mehr zu sehen.")]
    Gone,
    #[error("{message}")]
    Other { message: String },
}

type Job = Box<dyn for<'a> FnOnce(&mut Session<'a>) + Send>;

/// Eine offene Vorschau. Beim Wegwerfen enden Browser und Produkt.
pub struct Preview {
    jobs: Sender<Job>,
    stop: Arc<AtomicBool>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Preview {
    /// Startet Produkt und Browser. `env` sind die Zugangsschlüssel des Produkts
    /// (ADR-0129), `own` ist der Ordner eines nachgeladenen
    /// Browsers, `stop` bricht auch das Öffnen ab.
    pub fn open(
        project: PathBuf,
        env: ProductEnv,
        language: &str,
        own: Option<PathBuf>,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, Failure> {
        let (jobs, inbox) = channel::<Job>();
        let (tell, hear) = channel();
        let locale = crate::trial::visit::locale(language);
        let stopped = Arc::clone(&stop);
        std::thread::spawn(move || {
            match Session::start(project, env, locale, own.as_deref(), &stopped) {
                Ok(session) => {
                    let _ = tell.send(Ok(()));
                    serve(session, &inbox, &stopped);
                }
                Err(failure) => {
                    let _ = tell.send(Err(failure));
                }
            }
        });
        // Ab hier endet der Faden auch, wenn das Öffnen scheitert.
        let preview = Self { jobs, stop };
        hear.recv().unwrap_or(Err(Failure::Closed))?;
        Ok(preview)
    }

    /// Lässt die Vorschau etwas tun und wartet auf das Ergebnis.
    pub fn run<T: Send + 'static>(
        &self,
        work: impl for<'a> FnOnce(&mut Session<'a>) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Failure> {
        let (tell, hear) = channel();
        let job: Job = Box::new(move |session: &mut Session<'_>| {
            let _ = tell.send(work(session));
        });
        self.jobs.send(job).map_err(|_| Failure::Closed)?;
        hear.recv().unwrap_or(Err(Failure::Closed))
    }
}

fn serve(mut session: Session<'_>, inbox: &Receiver<Job>, stop: &AtomicBool) {
    let mut last = Instant::now();
    while !stop.load(Ordering::Relaxed) && session.alive() && last.elapsed() < IDLE {
        match inbox.recv_timeout(TICK) {
            Ok(job) => {
                job(&mut session);
                last = Instant::now();
            }
            // Meldungen der Seite abholen, sonst läuft die Leitung voll.
            Err(RecvTimeoutError::Timeout) => session.listen(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
