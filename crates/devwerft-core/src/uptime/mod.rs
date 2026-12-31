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
//! Der Wächter liest nur. Er repariert nichts von selbst.

mod domain;
mod faults;
mod probe;
mod reports;
mod state;

use serde::{Deserialize, Serialize};

pub use domain::{Registration, registration};
pub use faults::{Fault, KEY_FILE, genuine, label_package, new_key, parse_faults};
pub use probe::{Eyes, Web, host};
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

/// Laufzeit eines Zertifikats (Unix-Sekunden).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certificate {
    pub from: i64,
    pub until: i64,
}
