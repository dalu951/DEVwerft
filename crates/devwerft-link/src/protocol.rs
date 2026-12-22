//! Nachrichten zwischen Handy und Desktop: JSON, eine Nachricht pro Zeile,
//! auf einem bidirektionalen Stream.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::error::LinkError;

/// Höchstgröße einer Nachricht, damit ein Gegenüber keinen Speicher fluten kann.
pub(crate) const MAX_LINE: usize = 256 * 1024;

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

pub(crate) async fn read_msg<R, T>(recv: &mut BufReader<R>) -> Result<T, LinkError>
where
    R: tokio::io::AsyncRead + Unpin,
    T: for<'de> Deserialize<'de>,
{
    let mut line = Vec::new();
    let mut limited = (&mut *recv).take(MAX_LINE as u64 + 1);
    let read = limited
        .read_until(b'\n', &mut line)
        .await
        .map_err(|_| LinkError::Closed)?;
    if read == 0 {
        return Err(LinkError::Closed);
    }
    if line.len() > MAX_LINE {
        return Err(LinkError::Protocol("Nachricht zu groß".into()));
    }
    serde_json::from_slice(&line).map_err(|e| LinkError::Protocol(e.to_string()))
}

use tokio::io::AsyncReadExt;
