//! Minimaler Begleiter für die Kommandozeile, zum Testen der Kopplung ohne Handy.
//!
//! ```sh
//! cargo run -p devwerft-link --example begleiter -- <schlüsseldatei> [DEVWERFT1:…]
//! ```
//! Ohne Ticket verbindet er sich mit dem zuletzt gekoppelten Desktop.

use std::time::Duration;

use devwerft_link::{
    CompanionLink, EndpointAddr, Network, SecretKey, Ticket, ToCompanion, ToDesktop,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let state_file = args.next().ok_or("Schlüsseldatei fehlt")?;
    let ticket = args.next().map(|t| Ticket::decode(&t)).transpose()?;

    // Zustand: eigener Schlüssel und Adresse des Desktops.
    let (key, addr): (SecretKey, Option<EndpointAddr>) = match std::fs::read(&state_file) {
        Ok(bytes) => {
            let (k, a): ([u8; 32], Option<EndpointAddr>) = serde_json::from_slice(&bytes)?;
            (SecretKey::from_bytes(&k), a)
        }
        Err(_) => (devwerft_link::new_secret_key(), None),
    };
    let target = ticket
        .as_ref()
        .map(|t| t.addr.clone())
        .or(addr)
        .ok_or("Ticket fehlt")?;
    let code = ticket.as_ref().map(|t| t.code.clone());
    let mut link = CompanionLink::connect(
        key.clone(),
        target.clone(),
        "Test-Begleiter",
        code,
        Network::Internet,
    )
    .await?;
    std::fs::write(
        &state_file,
        serde_json::to_vec(&(key.to_bytes(), Some(target)))?,
    )?;
    println!("verbunden mit {}", link.desktop());

    link.send(ToDesktop::Subscribe).await?;
    link.send(ToDesktop::Status).await?;
    let wait = std::env::var("BEGLEITER_SEKUNDEN")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);
    let deadline = tokio::time::sleep(Duration::from_secs(wait));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            msg = link.recv() => match msg? {
                ToCompanion::Status(s) => println!("status: {} Sitzungen", s.sessions.len()),
                ToCompanion::Event { session, event } => println!("ereignis {session}: {event}"),
                other => println!("{other:?}"),
            },
        }
    }
    link.close().await;
    Ok(())
}
