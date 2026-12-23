//! Gemeinsames aller Ziele: Schnittstelle, Fehler und die Gegenprobe, ob die
//! Seite wirklich erreichbar ist.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use thiserror::Error;

use super::model::Publication;
use super::prepare::Site;
use crate::forge::{ForgeError, HttpClient, HttpRequest, Method};

#[derive(Debug, Error)]
pub enum PublishError {
    #[error("{0}")]
    Local(String),
    #[error("Netlify nimmt den Zugang nicht mehr an. Verbinde dich neu.")]
    NetlifyAccess,
    #[error(
        "Diese Seite gibt es bei Netlify nicht mehr. Trenne die Verbindung und veröffentliche sie neu."
    )]
    NetlifyGone,
    #[error("Netlify hat die Seite nicht angenommen: {0}")]
    Netlify(String),
    #[error("Der Server hat Benutzername oder Passwort abgelehnt.")]
    Login,
    #[error(
        "Der Server weist sich anders aus als beim ersten Mal. Zur Sicherheit wurde nichts übertragen. \
         Frag deinen Anbieter, ob er den Server gewechselt hat, und verbinde dich dann neu."
    )]
    HostKey,
    #[error("Den Ordner „{folder}“ gibt es dort nicht. Vorhanden sind: {available}")]
    Folder { folder: String, available: String },
    #[error("Dort liegen schon fremde Dateien, die ersetzt würden: {}", .0.join(", "))]
    Occupied(Vec<String>),
    #[error("Der Server meldet: {0}")]
    Server(String),
    #[error(transparent)]
    Http(#[from] ForgeError),
}

/// Ein Ziel, an dem ein Produkt online stehen kann.
pub trait Host {
    /// Fremde Dateien, die beim Veröffentlichen ersetzt würden.
    fn conflicts(
        &self,
        site: &Site,
        publication: &Publication,
    ) -> Result<Vec<String>, PublishError>;

    /// Überträgt die Seite. `saved` hält Zwischenstände fest, damit auch nach
    /// einem Abbruch bekannt ist, was schon beim Anbieter liegt.
    fn upload(
        &self,
        site: &Site,
        publication: &mut Publication,
        replace: bool,
        progress: &mut dyn FnMut(usize, usize),
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError>;

    fn take_offline(&self, publication: &mut Publication) -> Result<(), PublishError>;
}

/// Ergebnis der Gegenprobe nach dem Hochladen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reach {
    Fine,
    /// Unter der Adresse erscheint etwas anderes oder nichts.
    Elsewhere,
    /// Die Seite ist da, aber Aussehen oder Funktionen laden nicht.
    Incomplete,
}

static ASSET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:src|href)\s*=\s*["']([^"':?#]+\.(?:css|m?js))["']"#).expect("gültiges Muster")
});
static TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("gültiges Muster"));

pub(crate) fn title(html: &str) -> Option<&str> {
    TITLE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim())
        .filter(|t| !t.is_empty())
}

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

/// Ruft die Seite ab, wie es ein Besucher täte.
pub fn reach<H: HttpClient>(http: &H, url: &str, site: &Site) -> Reach {
    let get = |url: String| {
        http.send(HttpRequest {
            method: Method::Get,
            url,
            headers: vec![("Cache-Control".into(), "no-cache".into())],
            body: None,
        })
        .ok()
        .filter(|r| r.status == 200)
        .map(|r| r.body)
    };
    let own = site.read_text("index.html").unwrap_or_default();
    let shown = get(format!("{}/", url.trim_end_matches('/')));
    // Anbieter dürfen den Text der Seite leicht verändern, den Titel nicht.
    let same = shown.is_some_and(|text| match title(&own) {
        Some(expected) => title(&text) == Some(expected),
        None => text.trim() == own.trim(),
    });
    if !same {
        return Reach::Elsewhere;
    }
    let missing = ASSET
        .captures_iter(&own)
        .filter_map(|c| asset_url(url, &c[1]))
        .take(5)
        .any(|url| get(url).is_none());
    if missing {
        Reach::Incomplete
    } else {
        Reach::Fine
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
