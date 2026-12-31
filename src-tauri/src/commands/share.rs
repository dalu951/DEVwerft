//! Produkte am eigenen Handy ansehen (ADR-0109, ADR-0133). Geöffnet wird nur auf Klick, nur im
//! eigenen Netz und nur für kurze Zeit. Mit der App endet jede Freigabe.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use devwerft_core::journey::PatientRunner;
use devwerft_core::project::Block;
use devwerft_core::publish::{Obstacle, Site, prepare, prepare_local};
use devwerft_core::share::{Content, Network, Product, Share, networks};
use devwerft_core::vault;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::blocking;

const CHANGED: &str = "share-changed";
const LIMIT: Duration = Duration::from_secs(30 * 60);
const BUILD_LIMIT: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
struct Slot {
    /// Gesetzt, solange gebaut wird.
    preparing: Option<Arc<AtomicBool>>,
    share: Option<Share>,
}

#[derive(Default)]
pub struct Shares(Mutex<HashMap<PathBuf, Slot>>);

impl Shares {
    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Slot>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Ist etwas offen? Dann läuft DEVwerft ohne Fenster weiter.
    pub fn busy(&self) -> bool {
        self.lock()
            .values()
            .any(|s| s.preparing.is_some() || s.share.as_ref().is_some_and(Share::is_open))
    }

    fn begin(&self, project: &Path) -> Result<Arc<AtomicBool>, String> {
        let mut all = self.lock();
        let slot = all.entry(project.to_path_buf()).or_default();
        if slot.preparing.is_some() {
            return Err("Dein Produkt wird gerade fürs Handy vorbereitet.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        slot.preparing = Some(Arc::clone(&cancel));
        Ok(cancel)
    }

    /// Beendet Bauen und Freigabe.
    fn close(&self, project: &Path) {
        let share = self.lock().get_mut(project).and_then(|slot| {
            if let Some(cancel) = &slot.preparing {
                cancel.store(true, Ordering::Relaxed);
            }
            slot.share.take()
        });
        // Erst nach dem Sperren: Ein Produkt zu beenden dauert einen Augenblick.
        drop(share);
    }

    /// Für das Ende der App: Kopien der Einträge sollen nicht liegen bleiben.
    pub fn close_all(&self) {
        let slots = std::mem::take(&mut *self.lock());
        for cancel in slots.values().filter_map(|s| s.preparing.as_ref()) {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Der Stand einer offenen Freigabe, um sie über ein anderes Netz zu öffnen.
    fn site(&self, project: &Path) -> Option<Arc<Site>> {
        let all = self.lock();
        let share = all.get(project)?.share.as_ref()?;
        share.is_open().then(|| Arc::clone(share.site()))
    }

    fn put(&self, project: &Path, share: Share) {
        let old = self
            .lock()
            .entry(project.to_path_buf())
            .or_default()
            .share
            .replace(share);
        drop(old);
    }
}

/// In Entwicklungsbauten lässt sich die Zeit verkürzen, um den Ablauf auszuprobieren.
fn limit() -> Duration {
    std::env::var("DEVWERFT_FREIGABE_SEKUNDEN")
        .ok()
        .filter(|_| cfg!(debug_assertions))
        .and_then(|seconds| seconds.parse().ok())
        .map_or(LIMIT, Duration::from_secs)
}

/// Meldet das Projekt nach dem Bauen wieder frei, auch nach einem Fehler.
struct Shift<'a> {
    app: &'a AppHandle,
    project: &'a Path,
}

impl Drop for Shift<'_> {
    fn drop(&mut self) {
        if let Some(slot) = self.app.state::<Shares>().lock().get_mut(self.project) {
            slot.preparing = None;
        }
        let _ = self.app.emit(CHANGED, self.project);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Open {
    pub url: String,
    pub qr_svg: String,
    /// Ende in Sekunden seit 1970.
    pub until: i64,
    /// Ein Gerät hat den Code schon benutzt.
    pub visited: bool,
    /// Ein Teil des Produkts braucht einen Server und bleibt am Handy ohne Funktion.
    pub needs_server: bool,
    pub address: Ipv4Addr,
    pub networks: Vec<Network>,
    /// Das Produkt läuft mit eigener Datenbank, und nur ein Gerät darf hinein.
    pub product: Option<OpenProduct>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenProduct {
    /// Das Handy arbeitet mit einer Kopie der Einträge, sonst begann es leer.
    pub copied: bool,
    pub accounts: bool,
}

/// Was das Produkt auf diesem Rechner gespeichert hat.
#[derive(Debug, Clone, Serialize)]
pub struct Data {
    pub entries: u64,
    /// Mit Anmeldung beginnt es am Handy immer leer.
    pub accounts: bool,
}

fn data(project: &Path) -> Option<Data> {
    let block = Block::of(project)?;
    let now = vault::now(&project.join(vault::DATA));
    Some(Data {
        entries: now.and_then(|n| n.entries).unwrap_or(0),
        accounts: block == Block::Login,
    })
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ShareView {
    pub preparing: bool,
    pub open: Option<Open>,
    /// Was dem Ansehen im Weg steht.
    pub obstacle: Option<Obstacle>,
    /// Nur bei Produkten mit eigener Datenbank.
    pub data: Option<Data>,
}

/// Ein QR-Code als SVG, für die Kamera eines Handys.
pub fn qr(text: &str) -> Result<String, String> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build())
}

fn view(app: &AppHandle, project: &Path) -> Result<ShareView, String> {
    let data = data(project);
    let state = app.state::<Shares>();
    let all = state.lock();
    let Some(slot) = all.get(project) else {
        return Ok(ShareView {
            data,
            ..ShareView::default()
        });
    };
    let open = match slot.share.as_ref().filter(|s| s.is_open()) {
        Some(share) => Some(Open {
            url: share.url(),
            qr_svg: qr(&share.url())?,
            until: share.until(),
            visited: share.visited(),
            needs_server: share.site().needs_server,
            address: share.address(),
            networks: networks(),
            product: share.product().map(|p| OpenProduct {
                copied: p.copied(),
                accounts: p.accounts(),
            }),
        }),
        None => None,
    };
    Ok(ShareView {
        preparing: slot.preparing.is_some(),
        open,
        obstacle: None,
        data,
    })
}

#[tauri::command]
pub async fn share_get(app: AppHandle, project: PathBuf) -> Result<ShareView, String> {
    blocking(move || view(&app, &project)).await
}

/// Was ein Gerät ohne gültigen Code sieht. Verrät nichts über das Produkt.
fn refusal(text: &str) -> String {
    let text = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
         <meta name=\"color-scheme\" content=\"light dark\"><title>DEVwerft</title>\
         <p style=\"font:18px/1.5 system-ui;margin:20vh auto;max-width:22em;padding:0 24px\">{text}"
    )
}

/// Baut den gesicherten Stand und öffnet ihn im eigenen Netz. `text` liest, wer
/// keinen gültigen Code hat. Mit `copy` arbeitet ein Produkt mit eigener Datenbank
/// mit einer Kopie der Einträge, sonst beginnt es leer. An die echten kommt es nie.
#[tauri::command]
pub async fn share_open(
    app: AppHandle,
    project: PathBuf,
    address: Option<Ipv4Addr>,
    text: String,
    copy: bool,
) -> Result<ShareView, String> {
    blocking(move || {
        let known = networks();
        let address = match address {
            Some(wanted) => known.iter().map(|n| n.address).find(|a| *a == wanted),
            None => known.first().map(|n| n.address),
        }
        .ok_or(
            "Dein Rechner ist gerade mit keinem Heimnetz verbunden. Verbinde ihn mit demselben WLAN wie dein Handy.",
        )?;
        let blocked = |obstacle| {
            Ok(ShareView {
                obstacle: Some(obstacle),
                ..ShareView::default()
            })
        };
        let state = app.state::<Shares>();
        let cancel = state.begin(&project)?;
        let shift = Shift {
            app: &app,
            project: &project,
        };
        let _ = app.emit(CHANGED, &project);
        let site = match state.site(&project) {
            Some(site) => site,
            None => {
                let revision = super::publish::revision(&app, &project);
                let runner = PatientRunner::new(Arc::clone(&cancel), BUILD_LIMIT);
                let made = if Block::of(&project).is_some() {
                    prepare_local(&project, &revision, &runner)
                } else {
                    prepare(&project, &revision, &runner)
                };
                if cancel.load(Ordering::Relaxed) {
                    return Ok(ShareView::default());
                }
                match made.map_err(|e| e.to_string())? {
                    Ok(site) => Arc::new(site),
                    Err(obstacle) => return blocked(obstacle),
                }
            }
        };
        let teller = (app.clone(), project.clone());
        let content = if site.server {
            let entries = copy.then(|| project.join(vault::DATA));
            let env = super::keys::env(&app, &project)?;
            match Product::start(site, entries.as_deref(), &env, &cancel) {
                Ok(product) => Content::Product(Box::new(product)),
                Err(_) if cancel.load(Ordering::Relaxed) => return Ok(ShareView::default()),
                Err(err) => return Err(err.to_string()),
            }
        } else {
            Content::Page(site)
        };
        let share = Share::open(content, address, limit(), refusal(&text), move || {
            let _ = teller.0.emit(CHANGED, &teller.1);
        })
        .map_err(|e| format!("Dein Produkt ließ sich im Heimnetz nicht öffnen: {e}"))?;
        if !cancel.load(Ordering::Relaxed) {
            state.put(&project, share);
        }
        drop(shift);
        view(&app, &project)
    })
    .await
}

/// Neuer Code für dasselbe laufende Produkt. Das bisherige Gerät ist damit ausgesperrt.
#[tauri::command]
pub async fn share_renew(app: AppHandle, project: PathBuf) -> Result<ShareView, String> {
    blocking(move || {
        if let Some(share) = app
            .state::<Shares>()
            .lock()
            .get(&project)
            .and_then(|slot| slot.share.as_ref())
        {
            share.renew().map_err(|e| e.to_string())?;
        }
        view(&app, &project)
    })
    .await
}

/// Hält das Bauen an oder beendet die Freigabe.
#[tauri::command]
pub async fn share_close(app: AppHandle, project: PathBuf) -> Result<(), String> {
    blocking(move || {
        app.state::<Shares>().close(&project);
        let _ = app.emit(CHANGED, &project);
        Ok::<_, String>(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beenden_haelt_auch_das_bauen_an() {
        let shares = Shares::default();
        let project = Path::new("/p");
        assert!(!shares.busy());
        let cancel = shares.begin(project).unwrap();
        assert!(shares.busy());
        assert!(shares.begin(project).is_err());
        assert!(shares.begin(Path::new("/q")).is_ok());
        shares.close(project);
        assert!(cancel.load(Ordering::Relaxed));
        assert!(shares.site(project).is_none());
        let other = shares.begin(Path::new("/r")).unwrap();
        shares.close_all();
        assert!(other.load(Ordering::Relaxed) && !shares.busy());
    }

    #[test]
    fn hinweis_ohne_code_ist_nur_text() {
        assert!(refusal("a <b> & c").ends_with("a &lt;b&gt; &amp; c"));
    }

    #[test]
    fn code_ist_ein_bild() {
        assert!(qr("http://192.168.1.5:1/x").unwrap().contains("<svg"));
    }
}
