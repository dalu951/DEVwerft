//! Eingebautes Terminal und Projektaufgaben (ADR-0020): Shells und erkannte
//! Skripte (npm, Cargo, Make) laufen in einem Pseudo-Terminal. Die Ausgabe
//! wird nach einer lokalen Adresse durchsucht, damit Devwerft die Vorschau
//! eines Dev-Servers anbieten kann.

mod output;
mod ports;
mod pty;
mod scripts;

pub use output::{Scrollback, Utf8Decoder};
pub use ports::{PortWatcher, is_local_url};
pub use pty::{Spawn, Terminal};
pub use scripts::{Script, ScriptSource, detect, find};
