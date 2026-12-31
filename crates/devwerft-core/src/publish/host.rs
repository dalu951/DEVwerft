//! Gemeinsames aller Ziele: Schnittstelle und Fehler.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use tempfile::TempDir;
use thiserror::Error;

use super::draft::Draft;
use super::model::Publication;
use super::prepare::Site;
use crate::forge::ForgeError;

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
    #[error(
        "Dein Produkt ist gerade offline. Bei Netlify lässt sich ein Entwurf erst wieder zeigen, wenn es online ist."
    )]
    DraftOffline,
    #[error(
        "Der Entwurf ist noch zu sehen. Versuche in ein paar Minuten noch einmal, ihn zu verwerfen."
    )]
    DraftVisible,
    #[error(
        "Die Dateien des Entwurfs fehlen oder haben sich verändert. Verwirf ihn und zeige die Fassung neu."
    )]
    DraftLost,
    #[error("Den Ordner „{folder}“ gibt es dort nicht. Vorhanden sind: {available}")]
    Folder { folder: String, available: String },
    #[error("Dort liegen schon fremde Dateien, die ersetzt würden: {}", .0.join(", "))]
    Occupied(Vec<String>),
    #[error("Der Server meldet: {0}")]
    Server(String),
    #[error(transparent)]
    Http(#[from] ForgeError),
}

/// Was es braucht, um die Fassung zurückzuholen, die vor dem Übertragen online war.
#[derive(Debug)]
pub enum Before {
    /// Netlify hebt sie selbst auf und kennt sie unter dieser Nummer.
    Deploy(String),
    /// Dateien vom Webspace, die ersetzt oder gelöscht würden.
    Files {
        dir: TempDir,
        paths: Vec<String>,
        /// Was DEVwerft dort liegen hatte, mit Prüfsummen.
        uploaded: BTreeMap<String, String>,
    },
}

/// Ein Ziel, an dem ein Produkt online stehen kann.
pub trait Host {
    /// Fremde Dateien, die beim Veröffentlichen ersetzt würden.
    fn conflicts(
        &self,
        site: &Site,
        publication: &Publication,
    ) -> Result<Vec<String>, PublishError>;

    /// Die Adresse, unter der die Seite erscheinen wird, bevor etwas übertragen ist.
    fn address(
        &self,
        publication: &mut Publication,
        _saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<Option<String>, PublishError> {
        Ok(publication.url.clone())
    }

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

    /// Hebt vor dem Übertragen von `site` auf, was gerade online ist. `None`, wenn
    /// es nichts gibt, zu dem es zurückgehen könnte.
    fn before(
        &self,
        site: &Site,
        publication: &Publication,
    ) -> Result<Option<Before>, PublishError>;

    /// Stellt die aufgehobene Fassung wieder her. Lässt sich wiederholen.
    fn restore(
        &self,
        before: &Before,
        publication: &mut Publication,
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError>;

    /// Legt `site` unter einer eigenen Adresse ab und trägt sie als
    /// [`Publication::draft`] ein, spätestens bevor die erste Datei dort liegt. Was
    /// alle sehen, bleibt, wie es ist.
    fn show(
        &self,
        site: &Site,
        publication: &mut Publication,
        progress: &mut dyn FnMut(usize, usize),
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError>;

    /// Löscht einen Entwurf beim Anbieter. Lässt sich wiederholen.
    fn withdraw(&self, draft: &Draft, publication: &Publication) -> Result<(), PublishError>;

    fn take_offline(&self, publication: &mut Publication) -> Result<(), PublishError>;
}

static TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<title[^>]*>(.*?)</title>").expect("gültiges Muster"));

pub(crate) fn title(html: &str) -> Option<&str> {
    TITLE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim())
        .filter(|t| !t.is_empty())
}
