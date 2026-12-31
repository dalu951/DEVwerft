//! Wächter für veröffentlichte Produkte (ADR-0073): Ist die Seite da, gilt das
//! Zertifikat, läuft die Domain ab, stürzt etwas ab?
//!
//! - [`Eyes`] sieht nach, [`Web`] tut es wirklich.
//! - [`look`] entscheidet, was gerade dran ist, und fragt nur das.
//! - [`Watch`] merkt sich das Ergebnis und nennt die Störungen ([`Trouble`]).
//!
//! Dazu holt er ab, was Menschen im Produkt melden ([`Report`], ADR-0154). Das ist
//! keine Störung und wird erst durch einen Klick zum Wunsch.
//!
//! Ist der Rechner aus, sieht auf Wunsch ein kleiner Dienst auf dem eigenen Server
//! nach. Was er gesehen hat, steht in [`Guard`] (ADR-0164).
//!
//! Der Wächter liest nur. Fehler im Programm behebt der Weg zum Produkt
//! (`journey::Mending`, ADR-0150).

mod domain;
mod faults;
mod guard;
mod probe;
mod reports;
mod state;

use serde::{Deserialize, Serialize};

pub use domain::{Registration, registration};
pub use faults::{Fault, KEY_FILE, genuine, label_package, new_key, parse_faults};
pub use guard::{
    Event, EventKind, Guard, GuardOrder, Guarding, MailState, MailTest, is_address, parse_guard,
};
pub use probe::{Eyes, Naming, Web, host};
pub use reports::{Report, Topic, parse_reports, split_reports, topics, wish};
pub use state::{Findings, Subject, Trouble, Turn, UptimeStore, Verdict, Watch, look};

/// Was unter der Adresse geantwortet hat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case")]
pub enum Answer {
    Fine,
    /// Gar keine Antwort: Name unbekannt, Verbindung abgelehnt oder zu langsam.
    Silent,
    /// Der Server meldet einen Fehler.
    Status {
        code: u16,
    },
    /// Es erscheint eine andere Seite.
    Elsewhere,
    /// Das Zertifikat gilt nicht, Browser warnen vor der Seite.
    Untrusted,
}

/// Woran eine Störung liegt, wenn es nicht das Programm ist (ADR-0150).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cause {
    /// Der Name führt nirgendwohin oder die Domain ist abgelaufen.
    Address,
    /// Der Anbieter der Seite ist gestört.
    Provider,
    /// Beim Anbieter fehlen die Dateien.
    Files,
}

/// Laufzeit eines Zertifikats (Unix-Sekunden).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certificate {
    pub from: i64,
    pub until: i64,
}
