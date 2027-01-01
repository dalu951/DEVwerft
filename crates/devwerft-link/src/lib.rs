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
pub use desktop::{DesktopLink, DesktopState, News, PairedDevice};
pub use error::LinkError;
pub use iroh::{EndpointAddr, SecretKey};
pub use protocol::{
    Ability, Ask, DesktopStatus, MAX_LINE, OnlineBrief, PausedWork, PinsBrief, ProductStep,
    ProjectBrief, RemoteStartKind, SessionSummary, ToCompanion, ToDesktop,
};
pub use ticket::Ticket;

/// Protokollkennung (ALPN). Bei inkompatiblen Änderungen hochzählen.
pub const ALPN: &[u8] = b"devwerft/begleiter/1";

/// Wie der Endpunkt erreichbar ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Network {
    /// Direkt und über die iroh-Relays, damit das Handy auch unterwegs den
    /// Desktop erreicht.
    Internet,
    /// Direkt und über ein eigenes iroh-Relay (`https://…` oder lokal).
    CustomRelay(String),
    /// Nur direkte Verbindungen ohne Relays und Adressdienst (Tests, LAN).
    LocalOnly,
}

/// Prüft eine eigene Relay-URL: erlaubt sind `https://…` sowie lokales
/// `http://localhost`, `http://127.0.0.1` und `http://[::1]` ohne Zugangsdaten.
pub fn validate_relay_url(raw: &str) -> Result<iroh::RelayUrl, LinkError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(LinkError::Protocol("Die Relay-URL ist leer.".into()));
    }
    let url: iroh::RelayUrl = trimmed
        .parse()
        .map_err(|e| LinkError::Protocol(format!("Ungültige Relay-URL: {e}")))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(LinkError::Protocol(
            "Die Relay-URL darf keine Zugangsdaten enthalten.".into(),
        ));
    }
    let host = url.host_str().unwrap_or_default();
    let allowed = match url.scheme() {
        "https" => !host.is_empty(),
        "http" => matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1"),
        _ => false,
    };
    if !allowed {
        return Err(LinkError::Protocol(
            "Nur https://-Relays oder lokales http://localhost/127.0.0.1/[::1] sind erlaubt."
                .into(),
        ));
    }
    Ok(url)
}

pub(crate) async fn bind(secret: SecretKey, network: Network) -> Result<iroh::Endpoint, LinkError> {
    use iroh::endpoint::presets;
    let builder = match network {
        Network::Internet => iroh::Endpoint::builder(presets::N0),
        Network::CustomRelay(raw) => {
            let relay_url = validate_relay_url(&raw)?;
            iroh::Endpoint::builder(presets::N0)
                .relay_mode(iroh::RelayMode::Custom(iroh::RelayMap::from(relay_url)))
        }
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
