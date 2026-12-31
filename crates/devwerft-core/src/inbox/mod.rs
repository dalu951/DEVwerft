//! Posteingang „Wartet auf dich“ (ADR-0062): alles, wofür DEVwerft den Menschen
//! braucht, aus allen Projekten an einer Stelle.
//!
//! Die App sammelt, was gerade offen ist ([`sources`] macht daraus Einträge).
//! [`State`] ordnet sie, merkt sich Schlummern und Erledigtes und entscheidet,
//! wann eine Mitteilung fällig ist. [`push`] schickt auf Wunsch einen Hinweis
//! ohne Inhalt aufs Handy. [`week`] blickt auf die vorige Woche zurück (ADR-0147).

mod notice;
pub mod push;
pub mod sources;
mod state;
pub mod week;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::harness::SessionEvent;

pub use notice::{Notice, notices};
pub use state::{InboxStore, Later, PushSettings, Settings, State, View};

/// Art eines Eintrags, das Dringendste zuerst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Question,
    Approval,
    /// Ein veröffentlichtes Produkt hat eine Störung (ADR-0073).
    Live,
    Ci,
    Review,
    /// Arbeit ohne Aufsicht ruht. Der Mensch darf es dabei belassen.
    Paused,
    Done,
    /// Ein Vorschlag. Hier wartet nichts, deshalb meldet er sich nicht (ADR-0159).
    Tip,
}

impl Kind {
    /// Hier steht Arbeit still. Solche Einträge verschwinden nur durch die
    /// Antwort selbst, nicht durch Abhaken.
    pub fn blocks(self) -> bool {
        matches!(self, Kind::Question | Kind::Approval)
    }

    /// Ist das eine Mitteilung wert, am Rechner oder am Handy?
    pub fn announces(self) -> bool {
        self != Kind::Tip
    }
}

/// Worum es genau geht. Die Oberfläche übersetzt das in einen Satz.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    AgentAsks,
    AgentWantsPermission,
    /// „Mein Produkt“: Das Produktbild wartet auf ein Ja.
    Confirm,
    Stuck,
    /// Der Agent fehlt oder ist nicht angemeldet.
    Agent,
    Secrets,
    /// Das Produkt braucht Zugangsschlüssel (ADR-0129).
    Keys,
    /// Ein vorgemerkter Bau begann nicht (ADR-0149).
    Overslept,
    Problem,
    Budget,
    /// Eine Datei mit Schutzregeln war beschädigt (ADR-0105).
    Damaged,
    Trust,
    /// Mit dieser Anmeldung arbeitet der Agent nur unter Aufsicht (ADR-0081).
    Account,
    CiRed,
    ReviewReady,
    /// Antworten und Änderungen zu einem Pull Request warten auf Freigabe.
    RepliesReady,
    Finished,
    /// Ein Aufräumvorschlag liegt bereit (ADR-0161).
    TidyReady,
    Failed,
    /// Der Agent steht an einer Nutzungsgrenze (ADR-0079).
    LimitReached,
    ProductReady,
    /// Ein lokales Modell ist eingerichtet (ADR-0068).
    ModelReady,
    ModelFailed,
    /// Die App endete mitten in einer Automation (ADR-0077).
    Interrupted,
    /// Die App endete, bevor ein Agent fertig war (ADR-0099).
    CutOff,
    /// Dabei wartete er noch auf eine Antwort.
    Unanswered,
    /// Ein veröffentlichtes Produkt (ADR-0073).
    SiteDown,
    SiteElsewhere,
    CertificateInvalid,
    CertificateSoon,
    DomainSoon,
    SiteFaults,
    /// Fehler darin sind behoben, die Korrektur ist noch nicht online (ADR-0150).
    FixReady,
    /// Die Fassung im Netz hat eine Lücke, die geprüfte Korrektur liegt bereit (ADR-0162).
    GapReady,
    /// Ein Baustein im Netz ist als Schadsoftware gemeldet, und es gibt noch keine Korrektur.
    GapHarmful,
    /// DEVwerft hat eine Lücke im Netz ohne Nachfrage geschlossen.
    GapClosed,
    /// Danach lief die Seite nicht wie geprüft.
    GapShaky,
    /// Menschen haben im Produkt etwas gemeldet (ADR-0154).
    SiteReports,
    /// Derselbe Auftrag kam an mehreren Tagen (ADR-0159).
    Repeated,
}

/// Wo der Mensch weitermacht.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Session,
    Flow,
    Parallel,
    Product,
    Ci,
    Reviews,
    Trust,
    Budget,
    Models,
    Automation,
    /// Versionssprung in der Repo-Pflege (ADR-0091).
    Upgrade,
    /// Codegesundheit in der Repo-Pflege (ADR-0161).
    Health,
    /// Die Projektleitung (ADR-0110).
    Lead,
    /// Der Wächter in „Mein Produkt“.
    Live,
    /// Die Rückmeldungen in „Mein Produkt“.
    Reports,
    /// Die Lücken der Fassung im Netz in „Mein Produkt“.
    Shield,
}

/// Eine Rückfrage, die sich gleich im Posteingang beantworten lässt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    /// Laufende Sitzung, an die die Antwort geht.
    pub session: u64,
    pub request: SessionEvent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Bleibt für dieselbe Sache gleich, damit sie nur einmal erscheint.
    pub id: String,
    pub kind: Kind,
    pub reason: Reason,
    /// `None`, wenn es alle Projekte betrifft.
    pub project: Option<PathBuf>,
    #[serde(default)]
    pub project_name: String,
    /// Auftrag, Pull Request oder Prüfung, um die es geht.
    pub subject: String,
    pub detail: String,
    /// Seit wann es wartet (Unix-Sekunden).
    pub at: i64,
    pub place: Place,
    /// Verlaufs-ID, um genau diese Sitzung oder diesen Ablauf zu öffnen.
    #[serde(default)]
    pub record: Option<String>,
    #[serde(default)]
    pub ask: Option<Ask>,
}
