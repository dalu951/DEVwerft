//! Protokoll und Absturzbericht, beides nur auf diesem Rechner (ADR-0055).
//!
//! Was hier geschrieben wird, soll man bedenkenlos weitergeben können. Deshalb
//! ist der Anlass immer ein fester Satz aus dem Quellcode, und alles
//! Veränderliche geht vorher durch [`clean::clean`]. Texte von Menschen und
//! Agenten gehören gar nicht hierher, dafür gibt es [`note`] ohne Einzelheiten.

mod clean;
mod native;

use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::storage::write_atomic;
pub use clean::Cleaner;

const LOG: &str = "protokoll.log";
const OLDER_LOG: &str = "protokoll.alt.log";
const PENDING: &str = "absturz.json";
const SEEN: &str = "absturz-gesehen.json";
const SIGNAL: &str = "absturz.signal";

/// Danach beginnt eine neue Datei, die vorige bleibt als einzige erhalten.
const MAX_LOG_BYTES: u64 = 128 * 1024;
/// So viele Zeilen des Protokolls kommen in den Bericht.
const REPORT_LINES: usize = 60;
/// Dieselbe Meldung direkt hintereinander steht nur einmal je Minute da.
const REPEAT: Duration = Duration::from_secs(60);

const ISSUE_PAGE: &str = "https://github.com/dalu951/devwerft/issues/new";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CrashKind {
    /// Fehler im eigenen Code, mit Meldung und Fundstelle.
    Panic,
    /// Vom Betriebssystem beendet, etwa durch einen Speicherfehler in einer Bibliothek.
    Signal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crash {
    pub at: String,
    pub version: String,
    pub kind: CrashKind,
    pub message: String,
    pub place: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub crash: Option<Crash>,
    /// Der Absturz ist neu, die App soll ihn von sich aus zeigen.
    pub pending: bool,
    pub log: Vec<String>,
}

pub struct Diagnostics {
    dir: PathBuf,
    version: String,
    cleaner: Cleaner,
    last: Mutex<Option<(String, Instant)>>,
}

impl Diagnostics {
    pub fn new(dir: &Path, version: &str, cleaner: Cleaner) -> Self {
        Self {
            dir: dir.to_path_buf(),
            version: version.to_string(),
            cleaner,
            last: Mutex::new(None),
        }
    }

    /// Hält ein Ereignis fest. `what` ist ein fester Satz ohne Eingaben.
    pub fn note(&self, what: &'static str) {
        self.append(what.to_string());
    }

    /// Hält einen Fehler fest, die Einzelheiten nur bereinigt.
    pub fn fault(&self, what: &'static str, err: &dyn Display) {
        self.append(format!("{what}: {}", self.cleaner.clean(&err.to_string())));
    }

    /// Das Protokoll ist nur Beiwerk: Schlägt es fehl, läuft die App weiter.
    fn append(&self, line: String) {
        // Nie warten: Im Absturz könnte derselbe Thread die Sperre schon halten.
        let Ok(mut last) = self.last.try_lock().or_else(|err| match err {
            std::sync::TryLockError::Poisoned(p) => Ok(p.into_inner()),
            std::sync::TryLockError::WouldBlock => Err(()),
        }) else {
            return;
        };
        if last
            .as_ref()
            .is_some_and(|(text, at)| *text == line && at.elapsed() < REPEAT)
        {
            return;
        }
        let path = self.dir.join(LOG);
        if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
            let _ = fs::rename(&path, self.dir.join(OLDER_LOG));
        }
        let _ = fs::create_dir_all(&self.dir);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = file.write_all(format!("{}  {line}\n", now()).as_bytes());
        }
        *last = Some((line, Instant::now()));
    }

    fn record(&self, crash: &Crash) {
        if let Ok(json) = serde_json::to_vec_pretty(crash) {
            let _ = write_atomic(&self.dir.join(PENDING), &json);
        }
    }

    fn record_panic(&self, info: &PanicHookInfo) {
        let message = info
            .payload_as_str()
            .map_or_else(|| "ohne Meldung".to_string(), |m| self.cleaner.clean(m));
        self.record(&Crash {
            at: now(),
            version: self.version.clone(),
            kind: CrashKind::Panic,
            message,
            place: info
                .location()
                .map(|at| format!("{}:{}", clean::source(at.file()), at.line())),
        });
        self.note("Absturz");
    }

    /// Macht aus der Markierung des letzten Laufs einen Bericht. Ein genauerer
    /// Bericht über denselben Absturz hat Vorrang, siehe [`native`].
    fn adopt_signal(&self) {
        let path = self.dir.join(SIGNAL);
        let Some(code) = fs::read(&path).ok().and_then(|b| b.first().copied()) else {
            return;
        };
        let at = fs::metadata(&path)
            .and_then(|m| m.modified())
            .map_or_else(|_| Utc::now(), DateTime::<Utc>::from);
        self.record(&Crash {
            at: stamp(at),
            version: self.version.clone(),
            kind: CrashKind::Signal,
            message: native::describe(code),
            place: None,
        });
        // Leeren statt löschen: Ein zweiter Start hat dieselbe Datei offen.
        let _ = OpenOptions::new().write(true).truncate(true).open(&path);
    }

    fn crash(&self, name: &str) -> Option<Crash> {
        serde_json::from_slice(&fs::read(self.dir.join(name)).ok()?).ok()
    }

    pub fn report(&self) -> Report {
        let pending = self.crash(PENDING);
        Report {
            pending: pending.is_some(),
            crash: pending.or_else(|| self.crash(SEEN)),
            log: self.log_tail(),
        }
    }

    fn log_tail(&self) -> Vec<String> {
        let read = |name| {
            fs::read(self.dir.join(name))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default()
        };
        let text = read(OLDER_LOG) + &read(LOG);
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(REPORT_LINES)..]
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// Der Mensch hat den Absturz gesehen. Unter „Einrichtung“ bleibt er abrufbar.
    pub fn seen(&self) -> std::io::Result<()> {
        match fs::rename(self.dir.join(PENDING), self.dir.join(SEEN)) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }
}

fn now() -> String {
    stamp(Utc::now())
}

fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

static CURRENT: OnceLock<Diagnostics> = OnceLock::new();

/// Schaltet Protokoll und Absturzfänger für diesen Prozess ein.
pub fn install(dir: &Path, version: &str) {
    let diagnostics = Diagnostics::new(dir, version, Cleaner::for_this_computer());
    if CURRENT.set(diagnostics).is_err() {
        return;
    }
    let Some(current) = current() else { return };
    let _ = fs::create_dir_all(dir);
    current.adopt_signal();

    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        native::ignore();
        current.record_panic(info);
        before(info);
    }));
    native::install(&dir.join(SIGNAL));
}

pub fn current() -> Option<&'static Diagnostics> {
    CURRENT.get()
}

/// Wie [`Diagnostics::note`], ohne eingerichtetes Protokoll nur auf der Konsole.
#[allow(clippy::print_stderr)]
pub fn note(what: &'static str) {
    eprintln!("DEVwerft: {what}");
    if let Some(current) = current() {
        current.note(what);
    }
}

/// Wie [`Diagnostics::fault`]. Die Konsole zeigt den ganzen Fehler.
#[allow(clippy::print_stderr)]
pub fn fault(what: &'static str, err: impl Display) {
    eprintln!("DEVwerft: {what}: {err}");
    if let Some(current) = current() {
        current.fault(what, &err);
    }
}

/// Für Fehler, in denen Worte des Nutzers oder eines Agenten stehen können: Die
/// Einzelheiten sieht nur die Konsole.
#[allow(clippy::print_stderr)]
pub fn private_fault(what: &'static str, err: impl Display) {
    eprintln!("DEVwerft: {what}: {err}");
    if let Some(current) = current() {
        current.note(what);
    }
}

/// Das leere Formular für Fehler. Der Bericht selbst steht nicht in der Adresse,
/// sonst bekäme GitHub ihn schon vor dem Absenden.
pub fn issue_url(version: &str) -> String {
    form_url("fehler.yml", version)
}

/// Das leere Formular für unangemessene Inhalte einer KI. Der Microsoft Store
/// verlangt einen solchen Weg (Richtlinie 11.16, ADR-0054).
pub fn content_url(version: &str) -> String {
    form_url("ki-inhalt.yml", version)
}

fn form_url(form: &str, version: &str) -> String {
    let version: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .collect();
    format!("{ISSUE_PAGE}?template={form}&version={version}")
}
