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
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopStatus {
    pub desktop: String,
    pub sessions: Vec<SessionSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: u64,
    pub task: String,
    pub running: bool,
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
