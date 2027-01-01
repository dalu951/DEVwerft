//! Nachrichten zwischen Handy und Desktop: JSON, eine Nachricht pro Zeile,
//! auf einem bidirektionalen Stream.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use crate::error::LinkError;

/// Höchstgröße einer Nachricht, damit ein Gegenüber keinen Speicher fluten kann.
pub const MAX_LINE: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ToDesktop {
    /// Erste Nachricht. `code` nur beim Koppeln.
    Hello {
        device: String,
        #[serde(default)]
        code: Option<String>,
    },
    Status,
    /// Ab jetzt Sitzungs-Ereignisse live mitschicken.
    Subscribe,
    /// Antwort auf eine Freigabe oder Frage eines Agenten (ADR-0026).
    /// `answer` hat die Form von `devwerft_core::harness::Answer`.
    Answer {
        session: u64,
        request: String,
        answer: serde_json::Value,
    },
    /// Projekt-Übersicht und aktuellen Fernsteuerungs-Schalter anfordern.
    Projects,
    /// Eine neue Sitzung oder einen Feature-Ablauf in einem bekannten Projekt starten.
    /// Das Handy schickt niemals Pfade, nur `project_id`.
    Start {
        project_id: String,
        kind: RemoteStartKind,
        task: String,
        #[serde(default)]
        harness: Option<String>,
    },
    /// Eine laufende Sitzung oder einen laufenden Feature-Ablauf anhalten.
    Stop {
        session: u64,
    },
    /// Anfrage mit eigener Antwort ([`ToCompanion::Reply`]) unter derselben `id`
    /// (ADR-0078). `ask` hat die Form von [`Ask`] und bleibt hier roh, damit ein
    /// älterer Desktop Unbekanntes ablehnt, statt die Verbindung zu trennen. Das
    /// Handy fragt nur, was der Desktop in `Projects::abilities` nennt.
    Ask {
        id: u64,
        ask: serde_json::Value,
    },
    /// Von einer neueren Version. Wird übergangen.
    #[serde(other)]
    Unknown,
}

/// Was sich am Desktop einzeln freigeben lässt (ADR-0078).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Ability {
    /// Frühere Sitzungen und ganze Unterhaltungen lesen.
    History,
    /// Nachrichten in bestehende Unterhaltungen schicken.
    FollowUp,
    /// „Mein Produkt“ mit Bildern ansehen.
    Product,
    /// Dort Fragen beantworten und Änderungen wünschen.
    Decide,
    /// Geänderte Dateien, Pull Requests und CI ansehen.
    Changes,
    /// Offene Auswahlfragen eines Agenten einfach erklären lassen (ADR-0107).
    Explain,
    /// Neue Produkte beginnen (ADR-0126).
    Begin,
    /// Die Pins der Projektleitung ansehen (ADR-0144).
    Pins,
    /// Ihnen antworten, sie anhalten und fortsetzen.
    Steer,
}

impl Ability {
    pub const ALL: [Ability; 9] = [
        Ability::History,
        Ability::FollowUp,
        Ability::Product,
        Ability::Decide,
        Ability::Changes,
        Ability::Explain,
        Ability::Begin,
        Ability::Pins,
        Ability::Steer,
    ];

    /// Name auf der Leitung.
    pub fn name(self) -> &'static str {
        match self {
            Ability::History => "history",
            Ability::FollowUp => "follow-up",
            Ability::Product => "product",
            Ability::Decide => "decide",
            Ability::Changes => "changes",
            Ability::Explain => "explain",
            Ability::Begin => "begin",
            Ability::Pins => "pins",
            Ability::Steer => "steer",
        }
    }
}

/// Anfragen des Handys. Es nennt nur Kennungen, nie Pfade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "kebab-case")]
pub enum Ask {
    /// Die letzten Unterhaltungen eines Projekts.
    History { project: String },
    /// Ein Stück einer Unterhaltung: ab Eintrag `from` bis zum Ende, oder was vor
    /// Eintrag `before` steht. Ohne beides das Ende.
    Conversation {
        id: String,
        #[serde(default)]
        from: Option<usize>,
        #[serde(default)]
        before: Option<usize>,
    },
    /// Eine Nachricht. Arbeitet der Agent noch, wartet sie (ADR-0070).
    FollowUp { conversation: String, text: String },
    /// Zieht eine wartende Nachricht zurück.
    Withdraw {
        conversation: String,
        message: String,
    },
    /// Macht nach einer Pause mit den wartenden Nachrichten weiter.
    SendWaiting { conversation: String },
    /// Macht gleich weiter, was in [`DesktopStatus::paused`] steht (ADR-0103).
    /// `text` sagt dem Agenten, dass er weitermachen soll.
    Resume { id: String, text: String },
    /// Der Stand von „Mein Produkt“.
    Product { project: String },
    /// Ein Stück eines Bildes aus dem Probelauf, ab Byte `from`.
    ProductPicture {
        project: String,
        name: String,
        #[serde(default)]
        from: usize,
    },
    /// Eine Entscheidung zu „Mein Produkt“.
    ProductStep { project: String, step: ProductStep },
    /// Welche Dateien geändert sind.
    Changes { project: String },
    /// Eine davon, mit dem Schlüssel aus der Liste.
    Change { project: String, key: String },
    /// Offene Pull Requests und der Stand der CI.
    Checks { project: String },
    /// Frage Nummer `question` der offenen Anfrage `request` einfach erklären.
    /// Den Wortlaut kennt der Desktop, das Handy schickt ihn nicht.
    ExplainRequest {
        session: u64,
        request: String,
        question: usize,
        language: String,
    },
    /// Dasselbe für eine Frage zum Bild mit dem Kennzeichen `seen`.
    ExplainPicture {
        project: String,
        seen: String,
        question: usize,
        language: String,
    },
    /// Eine Idee, aus der ein neues Produkt werden soll (ADR-0126). `key` würfelt
    /// das Handy und nennt ihn bei jedem neuen Versuch wieder: So entsteht auch
    /// nach einem Funkloch nur ein Projekt. Die Antwort nennt entweder
    /// `project` oder unter `missing`, welche der `photos` noch fehlen.
    Begin {
        key: String,
        name: String,
        idea: String,
        language: String,
        #[serde(default)]
        photos: Vec<String>,
    },
    /// Ein Stück eines Fotos dazu, ab Byte `from` von `total`. `data` ist Base64.
    BeginPhoto {
        key: String,
        photo: String,
        from: usize,
        total: usize,
        data: String,
    },
    /// Die Pins der Projektleitung (ADR-0144).
    Pins { project: String },
    /// Eine Nachricht an einen davon. Wer hängt, macht damit weiter.
    PinNote {
        project: String,
        pin: u64,
        text: String,
    },
    /// Hält einen an, ohne `pin` alle. 0 ist die Leitung.
    PinStop {
        project: String,
        #[serde(default)]
        pin: Option<u64>,
    },
    /// Setzt einen fort, ohne `pin` alles Angehaltene.
    PinGoOn {
        project: String,
        #[serde(default)]
        pin: Option<u64>,
    },
}

/// Was sich zu „Mein Produkt“ unterwegs entscheiden lässt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum ProductStep {
    /// Bestätigt das Bild mit dem Kennzeichen `seen`. `keep` sind die Nummern der
    /// gewünschten Funktionen, `answers` je Frage die Nummer der Antwort.
    Confirm {
        seen: String,
        keep: Vec<usize>,
        answers: Vec<usize>,
    },
    /// Am Bild stimmt etwas nicht.
    Revise {
        text: String,
    },
    /// Ein Änderungswunsch.
    Wish {
        text: String,
    },
    /// Fehler reparieren, die im Betrieb auftraten (ADR-0150). Ältere Rechner
    /// kennen das nicht, sie nennen auch keinen Stand der Reparatur.
    Mend,
    /// Gescheitertes noch einmal versuchen: je Aufgabe mit der Nummer des
    /// gewählten Vorschlags, sonst mit dem Tipp.
    Retry {
        hint: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        ways: BTreeMap<String, usize>,
    },
    /// Gescheitertes weglassen.
    Skip,
    Continue,
    Pause,
}

impl Ask {
    /// Was dafür freigegeben sein muss.
    pub fn needs(&self) -> Ability {
        match self {
            Ask::History { .. } | Ask::Conversation { .. } => Ability::History,
            Ask::FollowUp { .. }
            | Ask::Withdraw { .. }
            | Ask::SendWaiting { .. }
            | Ask::Resume { .. } => Ability::FollowUp,
            Ask::Product { .. } | Ask::ProductPicture { .. } => Ability::Product,
            Ask::ProductStep { .. } | Ask::ExplainPicture { .. } => Ability::Decide,
            Ask::Changes { .. } | Ask::Change { .. } | Ask::Checks { .. } => Ability::Changes,
            Ask::ExplainRequest { .. } => Ability::Explain,
            Ask::Begin { .. } | Ask::BeginPhoto { .. } => Ability::Begin,
            Ask::Pins { .. } => Ability::Pins,
            Ask::PinNote { .. } | Ask::PinStop { .. } | Ask::PinGoOn { .. } => Ability::Steer,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RemoteStartKind {
    Session,
    Flow,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectBrief {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub dirty: usize,
    #[serde(default)]
    pub running: usize,
    /// DEVwerft begleitet hier „Mein Produkt“, und das Handy darf es sehen.
    #[serde(default)]
    pub product: bool,
    /// Es wartet auf eine Entscheidung.
    #[serde(default)]
    pub product_waits: bool,
    /// Es steht an einer Nutzungsgrenze und geht dann von selbst weiter
    /// (Unix-Sekunden, ADR-0103).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_resumes: Option<i64>,
    /// Läuft das veröffentlichte Produkt noch? Fehlt, wenn niemand nachsieht oder
    /// das Handy „Mein Produkt“ nicht sehen darf (ADR-0144).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub online: Option<OnlineBrief>,
    /// Fehlt ohne Projektleitung oder ohne Freigabe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pins: Option<PinsBrief>,
}

/// Was der Wächter zuletzt sah.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineBrief {
    /// `soon`, `good`, `unsure` oder `bad`. Als Text, damit ein älteres Handy
    /// auch einen neuen Zustand annimmt.
    pub state: String,
    /// Unix-Sekunden.
    #[serde(default)]
    pub checked_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinsBrief {
    pub open: usize,
    #[serde(default)]
    pub running: usize,
    /// Kommen ohne den Menschen nicht weiter.
    #[serde(default)]
    pub waits: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ToCompanion {
    Welcome {
        desktop: String,
    },
    Rejected {
        reason: String,
    },
    Status(DesktopStatus),
    /// Ein Sitzungs-Ereignis, wie es die Desktop-Oberfläche bekommt.
    Event {
        session: u64,
        event: serde_json::Value,
    },
    /// Übersicht über die bekannten Projekte und ob Fernsteuerung aktiv ist.
    Projects {
        projects: Vec<ProjectBrief>,
        remote_control: bool,
        /// Name jeder Fähigkeit, die dieser Desktop kennt, und ob sie
        /// freigegeben ist. Fehlt sie, ist der Desktop zu alt dafür.
        #[serde(default)]
        abilities: BTreeMap<String, bool>,
    },
    /// Antwort auf [`ToDesktop::Ask`]: `data` oder `error`.
    Reply {
        id: u64,
        #[serde(default)]
        data: Option<serde_json::Value>,
        #[serde(default)]
        error: Option<String>,
    },
    /// Rückmeldung auf `Start` oder `Stop`.
    ActionResult {
        ok: bool,
        #[serde(default)]
        session: Option<u64>,
        message: String,
    },
    /// Eine Anfrage des Handys ging nicht durch, z. B. weil die Frage schon
    /// am Desktop beantwortet wurde.
    Error {
        message: String,
    },
    /// Von einer neueren Version. Wird übergangen.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DesktopStatus {
    pub desktop: String,
    pub sessions: Vec<SessionSummary>,
    /// Was an einer Nutzungsgrenze steht (ADR-0103).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paused: Vec<PausedWork>,
}

/// Arbeit, die wegen einer Nutzungsgrenze ruht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PausedWork {
    /// Verlaufs-ID, bei freien Sitzungen gleich [`SessionSummary::conversation`].
    pub id: String,
    /// Nummer des letzten Auftrags, falls er noch in `sessions` steht.
    #[serde(default)]
    pub session: Option<u64>,
    pub task: String,
    pub project: String,
    pub agent: String,
    /// Bis dahin nimmt der Anbieter nichts an (Unix-Sekunden), falls bekannt.
    #[serde(default)]
    pub until: Option<i64>,
    /// Dann geht es von selbst weiter. Fehlt, wenn nichts vorgemerkt ist.
    #[serde(default)]
    pub at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: u64,
    pub task: String,
    pub running: bool,
    /// `true` für einen geführten Feature-Ablauf, sonst eine freie Sitzung.
    #[serde(default)]
    pub flow: bool,
    /// Kennung im Verlauf. Jeder Auftrag einer Unterhaltung hat eine eigene
    /// `id`, aber dieselbe `conversation`.
    #[serde(default)]
    pub conversation: Option<String>,
    /// Offene Freigaben und Fragen als Ereignisse, damit ein Handy, das sich
    /// später verbindet, sie trotzdem beantworten kann.
    #[serde(default)]
    pub open: Vec<serde_json::Value>,
    /// Bisheriger Fortschritt eines Ablaufs als Ereignisse, für ein Handy, das
    /// zwischendurch nicht verbunden war (ADR-0101).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub progress: Vec<serde_json::Value>,
}

pub(crate) fn fits_line<T: Serialize>(msg: &T) -> bool {
    serde_json::to_vec(msg).is_ok_and(|line| line.len() < MAX_LINE)
}

pub(crate) async fn write_msg<W, T>(send: &mut W, msg: &T) -> Result<(), LinkError>
where
    W: tokio::io::AsyncWrite + Unpin,
    T: Serialize,
{
    let mut line = serde_json::to_vec(msg).map_err(|e| LinkError::Protocol(e.to_string()))?;
    line.push(b'\n');
    if line.len() > MAX_LINE {
        return Err(LinkError::Protocol("Nachricht zu groß".into()));
    }
    send.write_all(&line).await.map_err(|_| LinkError::Closed)
}

/// Liest Zeile für Zeile. Der Anfang einer Zeile bleibt erhalten, wenn das Lesen
/// in `tokio::select!` unterbrochen wird. Sonst ginge bei einer Nachricht, die in
/// mehreren Paketen kommt, der Anfang verloren.
pub(crate) struct Reader<R> {
    stream: BufReader<R>,
    line: Vec<u8>,
}

impl<R: tokio::io::AsyncRead + Unpin> Reader<R> {
    pub(crate) fn new(stream: R) -> Self {
        Self {
            stream: BufReader::new(stream),
            line: Vec::new(),
        }
    }

    pub(crate) async fn next<T>(&mut self) -> Result<T, LinkError>
    where
        T: for<'de> Deserialize<'de>,
    {
        let left = (MAX_LINE + 1).saturating_sub(self.line.len());
        (&mut self.stream)
            .take(left as u64)
            .read_until(b'\n', &mut self.line)
            .await
            .map_err(|_| LinkError::Closed)?;
        let line = std::mem::take(&mut self.line);
        if line.len() > MAX_LINE {
            return Err(LinkError::Protocol("Nachricht zu groß".into()));
        }
        if line.last() != Some(&b'\n') {
            return Err(LinkError::Closed);
        }
        serde_json::from_slice(&line).map_err(|e| LinkError::Protocol(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unterbrochenes_lesen_verliert_nichts() {
        let (mut far, near) = tokio::io::duplex(64);
        let mut reader = Reader::new(near);
        far.write_all(br#"{"type":"st"#).await.unwrap();
        // Wie in `select!`, wenn zugleich ein Ereignis kommt.
        let early = std::time::Duration::from_millis(20);
        assert!(
            tokio::time::timeout(early, reader.next::<ToDesktop>())
                .await
                .is_err()
        );
        far.write_all(b"atus\"}\n").await.unwrap();
        assert_eq!(reader.next::<ToDesktop>().await, Ok(ToDesktop::Status));
    }

    #[tokio::test]
    async fn zu_lange_zeilen_brechen_ab() {
        let line = vec![b'x'; MAX_LINE + 10];
        let mut reader = Reader::new(line.as_slice());
        assert!(matches!(
            reader.next::<ToDesktop>().await,
            Err(LinkError::Protocol(_))
        ));
    }

    #[test]
    fn vorschlaege_vom_handy_und_aeltere_apps_ohne_sie() {
        let old: ProductStep =
            serde_json::from_str(r#"{"do":"retry","hint":"nur lokal"}"#).unwrap();
        let plain = ProductStep::Retry {
            hint: "nur lokal".into(),
            ways: BTreeMap::new(),
        };
        assert_eq!(old, plain);
        // Ein älterer Rechner bekommt nur, was er kennt.
        assert!(!serde_json::to_string(&plain).unwrap().contains("ways"));

        let chosen = ProductStep::Retry {
            hint: String::new(),
            ways: BTreeMap::from([("T-001".into(), 1)]),
        };
        let line = serde_json::to_string(&chosen).unwrap();
        assert_eq!(serde_json::from_str::<ProductStep>(&line).unwrap(), chosen);
    }

    #[test]
    fn alte_und_neue_fassungen_verstehen_die_uebersicht() {
        // Ein älterer Rechner schickt weder Wächter noch Pins.
        let old: ProjectBrief = serde_json::from_str(r#"{"id":"p","name":"P"}"#).unwrap();
        assert_eq!((&old.online, &old.pins), (&None, &None));
        // Ein älteres Handy bekommt sie nicht zu sehen, wo es nichts gibt.
        let line = serde_json::to_string(&old).unwrap();
        assert!(!line.contains("online") && !line.contains("pins"));
        // Kommt später etwas dazu, bleibt der Rest lesbar.
        let newer =
            r#"{"id":"p","name":"P","online":{"state":"moved","by":1},"pins":{"open":2,"x":[]}}"#;
        let newer: ProjectBrief = serde_json::from_str(newer).unwrap();
        assert_eq!(newer.online.unwrap().state, "moved");
        assert_eq!(newer.pins.unwrap().open, 2);
    }

    #[test]
    fn unbekanntes_trennt_die_verbindung_nicht() {
        let from_phone: ToDesktop =
            serde_json::from_str(r#"{"type":"beamen","ziel":"Mars"}"#).unwrap();
        assert_eq!(from_phone, ToDesktop::Unknown);
        let from_desktop: ToCompanion =
            serde_json::from_str(r#"{"type":"hologramm","n":1}"#).unwrap();
        assert_eq!(from_desktop, ToCompanion::Unknown);
    }

    #[tokio::test]
    async fn zu_grosse_nachrichten_werden_nicht_gesendet() {
        let big = ToCompanion::Error {
            message: "a".repeat(MAX_LINE),
        };
        assert!(!fits_line(&big));
        let (mut near, _far) = tokio::io::duplex(64);
        assert!(matches!(
            write_msg(&mut near, &big).await,
            Err(LinkError::Protocol(_))
        ));
        let small = ToCompanion::Error {
            message: "ok".into(),
        };
        assert!(fits_line(&small));
    }
}
