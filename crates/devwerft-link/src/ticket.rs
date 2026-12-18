//! Kopplungs-Ticket: Inhalt des QR-Codes.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use iroh::EndpointAddr;
use serde::{Deserialize, Serialize};

use crate::error::LinkError;

const PREFIX: &str = "DEVWERFT1:";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    /// Adresse des Desktops (öffentlicher Schlüssel plus Wege dorthin).
    pub addr: EndpointAddr,
    /// Einmal-Code, nur kurz gültig.
    pub code: String,
    /// Anzeigename des Desktops.
    pub desktop: String,
}

impl Ticket {
    pub fn encode(&self) -> String {
        let json = serde_json::to_vec(self).expect("Ticket ist serialisierbar");
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
    }

    pub fn decode(text: &str) -> Result<Self, LinkError> {
        let body = text
            .trim()
            .strip_prefix(PREFIX)
            .ok_or(LinkError::InvalidTicket)?;
        if body.len() > 8 * 1024 {
            return Err(LinkError::InvalidTicket);
        }
        let json = URL_SAFE_NO_PAD
            .decode(body)
            .map_err(|_| LinkError::InvalidTicket)?;
        serde_json::from_slice(&json).map_err(|_| LinkError::InvalidTicket)
    }
}
