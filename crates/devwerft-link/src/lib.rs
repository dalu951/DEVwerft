//! Kopplung zwischen DEVwerft-Desktop und dem Mobile-Begleiter (ADR-0005, ADR-0015).
//!
//! Der Desktop ist ein iroh-Endpunkt mit festem Schlüssel. Das Handy koppelt sich
//! einmal per QR-Code (Ticket mit Adresse und Einmal-Code) und ist danach als
//! vertrauenswürdiges Gerät bekannt. Verbindungen sind Ende-zu-Ende verschlüsselt
//! (QUIC/TLS mit den Geräteschlüsseln). DEVwerft betreibt keinen eigenen Server;
//! für Verbindungen über das Internet vermitteln die öffentlichen iroh-Relays, die
//! nur verschlüsselte Pakete sehen.

mod companion;
mod desktop;
mod error;
mod protocol;
mod ticket;

pub use companion::CompanionLink;
pub use desktop::{DesktopLink, DesktopState, PairedDevice};
pub use error::LinkError;
pub use iroh::{EndpointAddr, SecretKey};
pub use protocol::{DesktopStatus, SessionSummary, ToCompanion, ToDesktop};
pub use ticket::Ticket;

/// Protokollkennung (ALPN). Bei inkompatiblen Änderungen hochzählen.
pub const ALPN: &[u8] = b"devwerft/begleiter/1";

/// Wie der Endpunkt erreichbar ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Direkt und über die iroh-Relays, damit das Handy auch unterwegs den
    /// Desktop erreicht.
    Internet,
    /// Nur direkte Verbindungen ohne Relays und Adressdienst (Tests, LAN).
    LocalOnly,
}

pub(crate) async fn bind(secret: SecretKey, network: Network) -> Result<iroh::Endpoint, LinkError> {
    use iroh::endpoint::presets;
    let builder = match network {
        Network::Internet => iroh::Endpoint::builder(presets::N0),
        Network::LocalOnly => {
            iroh::Endpoint::builder(presets::Minimal).relay_mode(iroh::RelayMode::Disabled)
        }
    };
    builder
        .secret_key(secret)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .map_err(|e| LinkError::Network(e.to_string()))
}

/// Neuer zufälliger Geräteschlüssel.
pub fn new_secret_key() -> SecretKey {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("Zufallsquelle des Systems");
    SecretKey::from_bytes(&bytes)
}

/// Geräte-ID als Text (öffentlicher Schlüssel).
pub fn device_id(secret: &SecretKey) -> String {
    secret.public().to_string()
}
