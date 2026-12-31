//! Ein Produkt mit eigener Datenbank, gestartet nur für diese Freigabe (ADR-0133).
//! Es läuft abgeschottet aus dem vorbereiteten Stand und nie mit den echten Daten.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tempfile::TempDir;
use thiserror::Error;

use crate::publish::Site;
use crate::stranger::run::{Running, Start, start};
use crate::vault::{self, VaultError};

#[derive(Debug, Error)]
pub enum ProductError {
    #[error("Dein Produkt ließ sich fürs Handy nicht starten.")]
    Start,
    #[error("Mit der Kopie deiner Einträge startet dein Produkt nicht. Fang am Handy leer an.")]
    StartWithCopy,
    #[error(transparent)]
    Copy(#[from] VaultError),
    #[error("Für die Freigabe war kein Platz: {0}")]
    Io(#[from] std::io::Error),
}

/// Läuft bis [`Product::stop`] oder bis zum Ende dieses Werts.
pub struct Product {
    site: Arc<Site>,
    port: u16,
    copied: bool,
    /// Die Reihenfolge zählt: Erst endet das Programm, dann verschwinden seine Daten.
    running: Mutex<Option<(Running, TempDir)>>,
}

impl Product {
    /// `entries` ist der Datenordner, dessen Kopie das Handy sieht, sonst beginnt es leer.
    /// Produkte mit Konten beginnen immer leer: Sonst ginge ein echtes Passwort
    /// unverschlüsselt durchs Netz. `env` sind die Zugangsschlüssel des Produkts (ADR-0129).
    pub fn start(
        site: Arc<Site>,
        entries: Option<&Path>,
        env: &[(String, String)],
        cancel: &AtomicBool,
    ) -> Result<Self, ProductError> {
        // Im Ordner des Produkts, denn nur dort darf es schreiben.
        let place = tempfile::Builder::new()
            .prefix(".devwerft-handy-")
            .tempdir_in(&site.root)?;
        let data = place.path().join(vault::DATA);
        let copied = match entries.filter(|_| !site.survey.has_accounts()) {
            Some(entries) => vault::copy_to(entries, &data)?,
            None => false,
        };
        let failed = || {
            if copied {
                ProductError::StartWithCopy
            } else {
                ProductError::Start
            }
        };
        let Start::Running(running) = start(&site.root, &data, "127.0.0.1", false, env, cancel)
        else {
            return Err(failed());
        };
        let port = running.url.rsplit(':').next().and_then(|p| p.parse().ok());
        Ok(Self {
            port: port.ok_or_else(failed)?,
            site,
            copied,
            running: Mutex::new(Some((running, place))),
        })
    }

    /// Beendet das Produkt und löscht, was am Handy eingegeben wurde.
    ///
    /// Das Schließen und der Zeitwächter rufen das gleichzeitig auf. Die Sperre bleibt
    /// deshalb bis zum Schluss: Wer zurückkommt, findet die Kopie gelöscht vor, sonst
    /// könnte sich die App beenden, während der andere noch löscht.
    pub fn stop(&self) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((program, data)) = running.take() {
            drop(program);
            drop(data);
        }
    }

    pub fn site(&self) -> &Arc<Site> {
        &self.site
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Arbeitet das Handy mit einer Kopie der Einträge?
    pub fn copied(&self) -> bool {
        self.copied
    }

    /// Hat das Produkt eine Anmeldung?
    pub fn accounts(&self) -> bool {
        self.site.survey.has_accounts()
    }

    /// Wo die Daten dieser Freigabe liegen, solange sie läuft.
    pub fn data(&self) -> Option<PathBuf> {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        running
            .as_ref()
            .map(|(_, dir)| dir.path().join(vault::DATA))
    }

    pub(super) fn address(&self) -> SocketAddr {
        (std::net::Ipv4Addr::LOCALHOST, self.port).into()
    }
}
