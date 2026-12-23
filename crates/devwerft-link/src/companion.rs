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
        let (mut send, recv) = conn
            .open_bi()
            .await
            .map_err(|e| LinkError::Network(e.to_string()))?;
        let mut recv = Reader::new(recv);
        write_msg(
            &mut send,
            &ToDesktop::Hello {
                device: device.to_string(),
                code,
            },
        )
        .await?;
        match recv.next::<ToCompanion>().await? {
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
            other => Err(LinkError::Protocol(format!("{other:?}"))),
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
