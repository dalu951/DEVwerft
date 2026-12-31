//! Funktioniert die veröffentlichte Fassung wirklich? (ADR-0136) Geprüft wird an
//! der echten Adresse, wie es ein Besucher täte, ohne dort etwas zu hinterlassen.
//! Was nach Netzstörung oder altem Zwischenspeicher aussieht, ist kein Fehler
//! der Fassung.

use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::host::title;
use super::prepare::Site;
use crate::forge::{HttpClient, HttpRequest, Method};
use crate::trial::{FailureKind, Route, Seen, look_at};

/// Mehr Bausteine der Startseite muss niemand einzeln abrufen.
const ASSETS: usize = 5;

/// Woran die Fassung online scheitert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "flaw", rename_all = "kebab-case")]
pub enum Flaw {
    /// Statt der Startseite kommt eine Fehlermeldung.
    Status { status: u16 },
    /// Eine Datei der Startseite kommt nicht an.
    Missing { file: String },
    /// Es ist nichts zu sehen.
    Blank,
    /// Ein Klickweg, der auf dem Rechner geht, klappt dort nicht.
    Route {
        feature: String,
        step: usize,
        kind: FailureKind,
        what: String,
    },
}

/// Warum sich nichts Sicheres sagen lässt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Doubt {
    /// Die Adresse antwortet nicht, oder ein anderer Server fehlt.
    Silent,
    /// Unter der Adresse erscheint etwas anderes.
    Elsewhere,
    /// Dort ist noch die vorige Fassung zu sehen.
    Old,
    /// Mal so, mal so, angehalten oder nicht zu beurteilen.
    Unsure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sight {
    Works {
        /// Diese Funktion klappte dort.
        feature: Option<String>,
        /// Ein Verweis der Startseite führt ins Leere, schon in der Fassung selbst.
        gaps: bool,
    },
    Broken(Flaw),
    Unclear(Doubt),
}

/// Was zu sehen sein soll.
#[derive(Debug, Clone, Copy)]
pub struct Wanted<'a> {
    /// Die übertragene Seite. Fehlt bei der vorigen Fassung.
    pub site: Option<&'a Site>,
    pub route: Option<&'a Route>,
    /// Die Startseite vor dem Übertragen.
    pub old: Option<&'a str>,
}

/// Sieht online nach.
pub trait Eyes {
    /// Der Text der Startseite, so wie er gerade ausgeliefert wird.
    fn page(&self, url: &str) -> Option<String>;
    fn look(&self, url: &str, wanted: &Wanted<'_>) -> Sight;
    /// Wartet vor dem nächsten Blick. `false`, wenn der Mensch anhält.
    fn rest(&self, round: u32) -> bool;
}

/// Der echte Besuch: erst die Dateien, dann ein Browser, falls es einen gibt.
pub struct Visitor<'a, H: HttpClient> {
    pub http: &'a H,
    /// Ordner eines nachgeladenen Browsers.
    pub browser: Option<&'a Path>,
    /// Sprache des Produkts (`de` oder `en`).
    pub language: &'a str,
    /// Pause nach dem ersten Blick, danach jeweils doppelt so lang.
    pub pause: Duration,
    pub cancel: &'a AtomicBool,
}

static ASSET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:src|href)\s*=\s*["']([^"':?#]+\.(?:css|m?js))["']"#).expect("gültiges Muster")
});
fn asset_url(base: &str, asset: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    if asset.starts_with("//") {
        return None;
    }
    match asset.strip_prefix('/') {
        Some(path) => {
            let (scheme, rest) = base.split_once("://")?;
            let authority = rest.split('/').next()?;
            Some(format!("{scheme}://{authority}/{path}"))
        }
        None => Some(format!("{base}/{}", asset.trim_start_matches("./"))),
    }
}

impl<H: HttpClient> Visitor<'_, H> {
    fn get(&self, url: String) -> Option<(u16, String)> {
        let answer = self.http.send(HttpRequest {
            method: Method::Get,
            url,
            headers: vec![("Cache-Control".into(), "no-cache".into())],
            body: None,
        });
        answer.ok().map(|r| (r.status, r.body))
    }

    /// Kommen die Bausteine der Startseite an? `Ok` nennt, ob ein Verweis schon in
    /// der Fassung ins Leere führt und ob alles aus der neuen Fassung stammt.
    fn assets(&self, url: &str, page: &str, site: Option<&Site>) -> Result<(bool, bool), Sight> {
        let (mut gaps, mut fresh) = (false, true);
        let assets = ASSET.captures_iter(page).map(|c| c[1].to_string());
        for (asset, address) in assets
            .filter_map(|a| asset_url(url, &a).map(|address| (a, address)))
            .take(ASSETS)
        {
            let path = asset.trim_start_matches("./").trim_start_matches('/');
            let own = site.and_then(|s| s.file(path)).map(std::fs::read);
            match self.get(address) {
                None => return Err(Sight::Unclear(Doubt::Silent)),
                Some((status, _)) if status >= 400 => {
                    // Was es in der Fassung gar nicht gibt, kann online nicht fehlen.
                    if site.is_some() && own.is_none() {
                        gaps = true;
                        continue;
                    }
                    return Err(Sight::Broken(Flaw::Missing { file: path.into() }));
                }
                Some((_, body)) => {
                    if let Some(Ok(own)) = own {
                        fresh &= String::from_utf8_lossy(&own).trim() == body.trim();
                    }
                }
            }
        }
        Ok((gaps, fresh))
    }
}

impl<H: HttpClient> Eyes for Visitor<'_, H> {
    fn page(&self, url: &str) -> Option<String> {
        self.get(home(url)).filter(|a| a.0 == 200).map(|a| a.1)
    }

    fn look(&self, url: &str, wanted: &Wanted<'_>) -> Sight {
        let Some((status, shown)) = self.get(home(url)) else {
            return Sight::Unclear(Doubt::Silent);
        };
        if status >= 400 {
            return Sight::Broken(Flaw::Status { status });
        }
        let own = wanted.site.and_then(|s| s.read_text("index.html"));
        if let Some(own) = &own {
            if wanted.old == Some(shown.as_str()) && shown.trim() != own.trim() {
                return Sight::Unclear(Doubt::Old);
            }
            // Anbieter dürfen den Text der Seite leicht verändern, den Titel nicht.
            let same = match title(own) {
                Some(expected) => title(&shown) == Some(expected),
                None => shown.trim() == own.trim(),
            };
            if !same {
                return Sight::Unclear(Doubt::Elsewhere);
            }
        }
        let page = own.as_deref().unwrap_or(&shown);
        let (gaps, fresh) = match self.assets(url, page, wanted.site) {
            Ok(found) => found,
            Err(sight) => return sight,
        };
        let seen = look_at(
            &home(url),
            wanted.route,
            self.language,
            self.browser,
            self.cancel,
        );
        let works = |walked: bool| Sight::Works {
            feature: wanted.route.filter(|_| walked).map(|r| r.feature.clone()),
            gaps,
        };
        let flaw = match seen {
            Seen::Works { walked } => return works(walked),
            Seen::NoBrowser => return works(false),
            Seen::Disturbed => return Sight::Unclear(Doubt::Silent),
            Seen::Unsure | Seen::Cancelled => return Sight::Unclear(Doubt::Unsure),
            Seen::Status(status) => Flaw::Status { status },
            Seen::Blank => Flaw::Blank,
            Seen::Failed(failure) => Flaw::Route {
                feature: wanted.route.map(|r| r.feature.clone()).unwrap_or_default(),
                step: failure.step,
                kind: failure.kind,
                what: failure.what,
            },
        };
        if fresh {
            Sight::Broken(flaw)
        } else {
            // Neue Seite, alte Skripte: Da liefert noch ein Zwischenspeicher aus.
            Sight::Unclear(Doubt::Old)
        }
    }

    fn rest(&self, round: u32) -> bool {
        let started = Instant::now();
        let long = self.pause * 2u32.pow(round);
        while started.elapsed() < long {
            if self.cancel.load(Ordering::Relaxed) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100).min(long));
        }
        !self.cancel.load(Ordering::Relaxed)
    }
}

fn home(url: &str) -> String {
    format!("{}/", url.trim_end_matches('/'))
}

/// Sieht bis zu `rounds` Mal nach. Einmal gut ist gut. Kaputt ist nur, was zweimal
/// hintereinander scheitert.
pub(super) fn settle(eyes: &dyn Eyes, url: &str, wanted: &Wanted<'_>, rounds: u32) -> Sight {
    let mut last = eyes.look(url, wanted);
    for round in 0..rounds.saturating_sub(1) {
        if matches!(last, Sight::Works { .. }) {
            return last;
        }
        if !eyes.rest(round) {
            return Sight::Unclear(Doubt::Unsure);
        }
        let next = eyes.look(url, wanted);
        if matches!((&last, &next), (Sight::Broken(_), Sight::Broken(_))) {
            return next;
        }
        last = next;
    }
    match last {
        Sight::Broken(_) => Sight::Unclear(Doubt::Unsure),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adressen_der_bausteine() {
        let base = "https://a.de/app/";
        assert_eq!(asset_url(base, "./x.js").unwrap(), "https://a.de/app/x.js");
        assert_eq!(asset_url(base, "/x.js").unwrap(), "https://a.de/x.js");
        assert_eq!(asset_url(base, "//cdn/x.js"), None);
    }
}
