//! Der kleine Wächter auf dem eigenen Server (ADR-0164): einrichten, auslesen,
//! entfernen. Er sieht auch dann nach dem Produkt, wenn dieser Rechner aus ist.

use std::time::Duration;

use flate2::{Compression, write::GzEncoder};
use tar::{Builder, Header};

use super::super::host::PublishError;
use super::super::ssh::wait;
use super::{Link, MINUTE, ServerTarget, local};
use crate::uptime::{Guard, GuardOrder, MailTest, is_address, parse_guard};

const SCRIPT: &str = include_str!("guard/guard.sh");
/// Der Versand aus dem Baustein „Anmeldung“, immer in der Fassung von DEVwerft.
const MAIL: &str = include_str!("../../project/starters/login/server/mail.js");
/// Beim ersten Mal lädt der Server Node.js, falls es noch fehlt.
const SET_UP: Duration = Duration::from_secs(10 * 60);
/// Eine Probe wartet auf den Mailserver.
const TEST: Duration = Duration::from_secs(4 * 60);

fn pack(order: &GuardOrder) -> Result<Vec<u8>, PublishError> {
    let order = serde_json::to_string(order).map_err(|e| local(&e.to_string()))?;
    let mut archive = Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    for (path, text) in [
        ("wache.mjs", include_str!("guard/wache.mjs")),
        ("compose.yaml", include_str!("guard/compose.yaml")),
        ("mail.mjs", MAIL),
        ("produkt.json", &order),
    ] {
        let mut header = Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o600);
        archive
            .append_data(&mut header, path, text.as_bytes())
            .map_err(|e| local(&e.to_string()))?;
    }
    archive
        .into_inner()
        .and_then(GzEncoder::finish)
        .map_err(|e| local(&e.to_string()))
}

fn run(
    target: &ServerTarget,
    password: &str,
    name: &str,
    input: Vec<u8>,
    limit: Duration,
) -> Result<String, PublishError> {
    wait(async {
        let link = Link::open(target, password).await?;
        link.send(SCRIPT, name, &[], input, limit).await
    })
}

/// Richtet ihn ein oder bringt ihn auf den Stand dieser Fassung von DEVwerft. Nur,
/// nachdem der Mensch zugestimmt hat.
pub fn set(
    target: &ServerTarget,
    password: &str,
    order: &GuardOrder,
) -> Result<Guard, PublishError> {
    if order.to.as_deref().is_some_and(|to| !is_address(to)) {
        return Err(local("Das ist keine E-Mail-Adresse."));
    }
    let order = GuardOrder {
        url: target.url.clone(),
        ..order.clone()
    };
    let text = run(target, password, "guard-set", pack(&order)?, SET_UP)?;
    parse_guard(&text).ok_or_else(|| local("Der Wächter auf dem Server antwortet nicht."))
}

/// Was er gesehen hat. `None`, wenn dort niemand auf das Produkt aufpasst.
pub fn read(target: &ServerTarget, password: &str) -> Result<Option<Guard>, PublishError> {
    run(target, password, "guard-read", Vec::new(), MINUTE).map(|text| parse_guard(&text))
}

/// Entfernt ihn. Passt er noch auf andere Produkte auf, bleibt er für die.
pub fn remove(target: &ServerTarget, password: &str) -> Result<(), PublishError> {
    run(target, password, "guard-off", Vec::new(), SET_UP).map(|_| ())
}

/// Schickt eine Probe an den eingetragenen Empfänger.
pub fn test_mail(target: &ServerTarget, password: &str) -> Result<MailTest, PublishError> {
    let text = run(target, password, "guard-probe", Vec::new(), TEST)?;
    text.lines()
        .find_map(|line| serde_json::from_str(line).ok())
        .ok_or_else(|| local("Der Wächter auf dem Server antwortet nicht."))
}
