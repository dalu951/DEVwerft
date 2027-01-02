//! Handy-Seite: verbindet sich mit dem eigenen Desktop.

use iroh::endpoint::{Connection, RecvStream, SendStream};
use iroh::{Endpoint, EndpointAddr, SecretKey};

use crate::error::LinkError;
use crate::protocol::{Reader, ToCompanion, ToDesktop, write_msg};
use crate::{ALPN, Network, bind};

pub struct CompanionLink {
    endpoint: Endpoint,
    conn: Connection,
    send: SendStream,
    recv: Reader<RecvStream>,
    desktop: String,
}

impl CompanionLink {
    /// Verbindet sich mit dem Desktop. `code` nur beim ersten Koppeln.
    pub async fn connect(
        secret: SecretKey,
        desktop: EndpointAddr,
        device: &str,
        code: Option<String>,
        network: Network,
    ) -> Result<Self, LinkError> {
        let endpoint = bind(secret, network).await?;
        let conn = endpoint
            .connect(desktop, ALPN)
            .await
            .map_err(|e| LinkError::Network(e.to_string()))?;
        let (mut send, recv) = match conn.open_bi().await {
            Ok(pair) => pair,
            Err(e) => {
                let err =
                    close_rejection(&conn).unwrap_or_else(|| LinkError::Network(e.to_string()));
                endpoint.close().await;
                return Err(err);
            }
        };
        let mut recv = Reader::new(recv);
        if let Err(e) = write_msg(
            &mut send,
            &ToDesktop::Hello {
                device: device.to_string(),
                code,
            },
        )
        .await
        {
            let err = close_rejection(&conn).unwrap_or(e);
            endpoint.close().await;
            return Err(err);
        }
        let reply = match recv.next::<ToCompanion>().await {
            Ok(reply) => reply,
            Err(e) => {
                let err = close_rejection(&conn).unwrap_or(e);
                endpoint.close().await;
                return Err(err);
            }
        };
        match reply {
            ToCompanion::Welcome { desktop } => Ok(Self {
                endpoint,
                conn,
                send,
                recv,
                desktop,
            }),
            ToCompanion::Rejected { reason } => {
                endpoint.close().await;
                Err(LinkError::Rejected(reason))
            }
            other => {
                endpoint.close().await;
                Err(LinkError::Protocol(format!("{other:?}")))
            }
        }
    }

    pub fn desktop(&self) -> &str {
        &self.desktop
    }

    pub async fn send(&mut self, msg: ToDesktop) -> Result<(), LinkError> {
        write_msg(&mut self.send, &msg).await
    }

    /// Nächste Nachricht vom Desktop. Darf in `tokio::select!` unterbrochen werden.
    pub async fn recv(&mut self) -> Result<ToCompanion, LinkError> {
        self.recv.next().await
    }

    pub async fn close(self) {
        self.conn.close(0u32.into(), b"tschuess");
        self.endpoint.close().await;
    }
}

fn close_rejection(conn: &Connection) -> Option<LinkError> {
    match conn.close_reason()? {
        iroh::endpoint::ConnectionError::ApplicationClosed(close)
            if close.error_code.into_inner() == 3
                && close.reason.as_ref() == b"zu viele versuche" =>
        {
            Some(LinkError::Rejected(
                "Zu viele fehlgeschlagene Versuche. Bitte kurz warten.".into(),
            ))
        }
        _ => None,
    }
}
