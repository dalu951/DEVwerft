//! Hält den Rechner wach, solange Agenten arbeiten (ADR-0116). Der Bildschirm
//! darf ausgehen, und auf Akku gilt die Sperre nicht. Jedes Betriebssystem
//! hebt sie selbst auf, wenn die App endet, auch nach einem Absturz.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "macos")]
use macos as system;
#[cfg(windows)]
use windows as system;

use std::any::Any;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::storage::write_atomic;

/// So lange gilt die Sperre nach dem letzten Auftrag weiter. Zwischen zwei
/// Schritten schliefe ein Rechner sonst ein, an dem lange niemand saß.
pub const LINGER: Duration = Duration::from_secs(10);
/// So oft wird bei laufender Arbeit nach Akku und Sperre gesehen.
pub const TICK: Duration = Duration::from_secs(20);
/// Verging so viel mehr Zeit als erwartet, hat der Rechner geschlafen.
const SLEPT: Duration = Duration::from_secs(30);

/// Eine Sperre. Sie gilt, solange es den Wert gibt.
pub type Lock = Box<dyn Any + Send>;

/// Was das Betriebssystem beiträgt.
pub trait Power {
    fn lock(&mut self) -> Result<Lock, String>;
    fn on_battery(&self) -> bool;
}

/// Der Rechner, auf dem die App läuft.
pub struct Computer;

impl Power for Computer {
    fn lock(&mut self) -> Result<Lock, String> {
        system::lock().map(|lock| Box::new(lock) as Lock)
    }

    fn on_battery(&self) -> bool {
        system::on_battery()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum State {
    /// Kein Agent arbeitet, oder alle warten auf den Menschen.
    #[default]
    Idle,
    /// Der Mensch hat es ausgeschaltet.
    Off,
    /// Agenten arbeiten, und der Rechner bleibt wach.
    Awake,
    /// Agenten arbeiten, aber der Rechner läuft auf Akku.
    Battery,
    /// Agenten arbeiten, aber das Betriebssystem lässt keine Sperre zu.
    Failed {
        /// Fürs Protokoll, die Worte stammen vom System.
        #[serde(skip)]
        reason: String,
    },
}

/// Setzt und löst die Sperre.
pub struct Keeper<P> {
    power: P,
    lock: Option<Lock>,
    /// Wann zuletzt gearbeitet wurde.
    worked: SystemTime,
    /// Wann zuletzt nachgesehen wurde.
    looked: SystemTime,
}

impl<P: Power> Keeper<P> {
    pub fn new(power: P) -> Self {
        Self {
            power,
            lock: None,
            worked: SystemTime::UNIX_EPOCH,
            looked: SystemTime::UNIX_EPOCH,
        }
    }

    /// Gleicht die Sperre mit dem ab, was gerade läuft.
    pub fn settle(&mut self, enabled: bool, working: bool, now: SystemTime) -> State {
        // Rückt die Uhr zurück, gilt die Frist als abgelaufen.
        let since = |then| now.duration_since(then).unwrap_or(Duration::MAX);
        // Windows beendet Sperren, wenn der Mensch den Rechner schlafen legt.
        if since(self.looked) > TICK + SLEPT {
            self.lock = None;
        }
        self.looked = now;
        if working {
            self.worked = now;
        }
        if !enabled {
            self.lock = None;
            return State::Off;
        }
        if !working && (self.lock.is_none() || since(self.worked) >= LINGER) {
            self.lock = None;
            return State::Idle;
        }
        if self.power.on_battery() {
            self.lock = None;
            return State::Battery;
        }
        if self.lock.is_none() {
            match self.power.lock() {
                Ok(lock) => self.lock = Some(lock),
                Err(reason) => return State::Failed { reason },
            }
        }
        State::Awake
    }

    /// Wann spätestens wieder nachzusehen ist. `None`: erst, wenn sich etwas tut.
    pub fn next_look(&self, state: &State, working: bool) -> Option<Duration> {
        match state {
            State::Idle | State::Off => None,
            _ if working => Some(TICK),
            _ => Some(LINGER),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub enabled: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

pub struct AwakeStore {
    file: PathBuf,
}

impl AwakeStore {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self { file: file.into() }
    }

    pub fn load(&self) -> Settings {
        crate::damaged::read(&self.file).unwrap_or_default()
    }

    pub fn save(&self, settings: Settings) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(&settings).map_err(io::Error::other)?;
        write_atomic(&self.file, &json)
    }
}
