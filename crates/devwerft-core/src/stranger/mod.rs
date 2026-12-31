//! Fremdenblick (ADR-0053): Kommt jemand ohne Anmeldung an die Daten?
//!
//! - [`survey`] liest im gesicherten Stand, welche Datenbank das Produkt nutzt,
//!   was deren Regeln erlauben und welche Adressen ein eigener Server hat.
//!   Dabei wird nichts abgefragt.
//! - [`Survey::visit`] sieht nach: als Unbekannter und als frisch angemeldeter
//!   zweiter Nutzer. Ohne ausdrücklichen Wunsch nur auf diesem Rechner.
//! - [`trial`] startet Produkte aus einem Baustein selbst und probiert sie mit
//!   Testkonten in einer Wegwerf-Datenbank aus, auch jede Rolle einer Gruppe
//!   (ADR-0064, ADR-0108, ADR-0143).
//! - [`Report`] sagt, was offen ist und was sich nicht klären ließ. Beides
//!   verlangt vor dem Veröffentlichen eine Bestätigung.

mod rules;
pub(crate) mod run;
mod survey;
mod trial;
mod visit;

use serde::{Deserialize, Serialize};

pub(crate) use survey::master_key;
pub use survey::{Survey, survey};
pub use trial::trial;
pub use visit::{Answer, Ask, Guest, Visitor, WebVisitor};

/// Wer an die Daten herankommt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Audience {
    Everyone,
    /// Jeder, der sich ein Konto anlegt.
    Members,
    /// Wer in einer Gruppe eintragen, sie aber nicht verwalten darf (ADR-0143).
    Writers,
    /// Wer in einer Gruppe nur lesen darf.
    Readers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    /// Tabelle oder Sicht einer Datenbank.
    Table,
    /// Hochgeladene Dateien.
    Uploads,
    /// Adresse des eigenen Servers.
    Address,
    /// Eine Datei, die mit der Seite online geht.
    File,
}

/// Etwas, an das Fremde herankommen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exposure {
    pub place: Place,
    pub name: String,
    pub audience: Audience,
    /// Fremde können Einträge auch ändern oder löschen.
    pub change: bool,
    /// Beim Nachsehen kamen wirklich Einträge zurück.
    pub seen: bool,
    /// Namen der Felder, die zu sehen waren. Inhalte werden nie behalten.
    pub fields: Vec<String>,
}

/// Was sich nicht klären ließ.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "doubt", rename_all = "kebab-case")]
pub enum Doubt {
    /// Das Produkt nutzt eine Datenbank, deren Regeln nicht im Projekt stehen.
    Rules,
    /// Für diese Tabelle steht im Projekt keine Regel.
    Table { name: String },
    /// Einen Dienst dieser Art kann DEVwerft noch nicht prüfen.
    Service { name: String },
    /// Beim Ausprobieren führte keine Adresse zu Einträgen dieser Tabelle.
    Untried { name: String },
    /// Der eigene Server lief nicht oder antwortete nicht.
    Server,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub exposures: Vec<Exposure>,
    pub doubts: Vec<Doubt>,
    /// Das Produkt speichert Daten außerhalb des Browsers.
    pub shared: bool,
    /// So viele Tabellen und Adressen wurden angesehen.
    pub checked: usize,
    /// Server einer Datenbank im Netz, bei der noch niemand nachgesehen hat.
    pub remote: Option<String>,
    /// Es wurde wirklich abgefragt, nicht nur gelesen.
    pub visited: bool,
    /// Ein zweites Konto ließ sich nicht anlegen. Ob Angemeldete fremde
    /// Einträge sehen, ist nur aus den Regeln bekannt.
    pub no_second_user: bool,
    /// Das Produkt antwortet nur an diesem Rechner und lehnt alles andere ab.
    pub only_here: bool,
    /// Ein Testkonto derselben Gruppe bekam einen geteilten Eintrag zu sehen.
    pub grouped: bool,
    /// Kann sich jeder ein Konto anlegen? `None`, wenn es niemand ausprobiert hat.
    pub open_sign_up: Option<bool>,
}

impl Report {
    /// Darf es ohne Rückfrage online gehen?
    pub fn clear(&self) -> bool {
        self.exposures.is_empty() && self.doubts.is_empty()
    }

    /// Ergänzt einen Besuch in der Datenbank im Netz um das, was beim
    /// Ausprobieren des eigenen Servers schon herauskam.
    pub fn with_trial(mut self, tried: &Report) -> Self {
        let server = |d: &Doubt| matches!(d, Doubt::Server | Doubt::Untried { .. });
        self.doubts.retain(|d| !server(d));
        self.doubts
            .extend(tried.doubts.iter().filter(|d| server(d)).cloned());
        self.exposures.retain(|e| e.place != Place::Address);
        let addresses = tried.exposures.iter().filter(|e| e.place == Place::Address);
        self.exposures.extend(addresses.cloned());
        self.no_second_user = tried.no_second_user;
        self.only_here = tried.only_here;
        self.grouped = tried.grouped;
        self.open_sign_up = tried.open_sign_up;
        self
    }
}
