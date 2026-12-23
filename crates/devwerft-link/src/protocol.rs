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
}

impl Ability {
    pub const ALL: [Ability; 2] = [Ability::History, Ability::FollowUp];

    /// Name auf der Leitung.
    pub fn name(self) -> &'static str {
        match self {
            Ability::History => "history",
            Ability::FollowUp => "follow-up",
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
}

impl Ask {
    /// Was dafür freigegeben sein muss.
    pub fn needs(&self) -> Ability {
        match self {
            Ask::History { .. } | Ask::Conversation { .. } => Ability::History,
            Ask::FollowUp { .. } | Ask::Withdraw { .. } | Ask::SendWaiting { .. } => {
                Ability::FollowUp
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RemoteStartKind {
    Session,
    Flow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectBrief {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub dirty: usize,
    #[serde(default)]
    pub running: usize,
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
}

pub(crate) async fn write_msg<W, T>(send: &mut W, msg: &T) -> Result<(), LinkError>
where
    W: tokio::io::AsyncWrite + Unpin,
    T: Serialize,
{
    let mut line = serde_json::to_vec(msg).map_err(|e| LinkError::Protocol(e.to_string()))?;
    line.push(b'\n');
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
    fn unbekanntes_trennt_die_verbindung_nicht() {
        let from_phone: ToDesktop =
            serde_json::from_str(r#"{"type":"beamen","ziel":"Mars"}"#).unwrap();
        assert_eq!(from_phone, ToDesktop::Unknown);
        let from_desktop: ToCompanion =
            serde_json::from_str(r#"{"type":"hologramm","n":1}"#).unwrap();
        assert_eq!(from_desktop, ToCompanion::Unknown);
    }
}
