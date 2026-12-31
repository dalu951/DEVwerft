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
    #[error(
        "Der Benutzer „{0}“ darf auf dem Server nichts einrichten. Nimm „root“ oder einen Benutzer, der „sudo“ benutzen darf."
    )]
    NoRoot(String),
    #[error(
        "Der Server verlangt zuerst ein neues Passwort. Setze es bei deinem Anbieter in der Verwaltung des Servers und verbinde dich dann damit."
    )]
    PasswordExpired,
    #[error("Die Verbindung zum Server riss ab. Versuche es noch einmal.")]
    Lost,
    #[error(
        "Auf dem Server läuft Docker noch nicht. Öffne „Zugang erneuern“ und richte es dort ein."
    )]
    Docker,
    #[error(
        "Auf diesem Server kann DEVwerft Docker nicht selbst einrichten. Das geht mit Debian, Ubuntu, Fedora und CentOS."
    )]
    DockerByHand,
    #[error(
        "Docker ist auf dem Server zu alt. Erneuere es dort, nötig ist Docker Compose ab Version 2.24."
    )]
    DockerOld,
    #[error("Docker ließ sich nicht einrichten: {0}")]
    DockerFailed(String),
    #[error(
        "Port {port} ist auf dem Server schon belegt, von: {by}. Ohne ihn ist dein Produkt nicht zu erreichen. DEVwerft fasst andere Programme dort nicht an."
    )]
    Port { port: u16, by: String },
    #[error("Auf dem Server ist zu wenig Platz. Räume dort auf oder nimm einen größeren.")]
    Space,
    #[error(
        "Die Adresse {0} gibt es noch nicht. Lege bei deinem Anbieter einen Eintrag an, der auf den Server zeigt. Bis er überall gilt, vergehen manchmal Stunden."
    )]
    Address(String),
    #[error(
        "Unter dieser Adresse liegt auf dem Server schon ein anderes Produkt: „{0}“ Es bleibt, wie es ist. Trage unter „Zugang erneuern“ für dieses hier eine andere Adresse ein."
    )]
    Taken(String),
    #[error(
        "Dein Produkt bringt eine eigene compose.yaml mit, die DEVwerft nicht übernimmt. Es geht um diese Zeile: „{0}“ Nimm es stattdessen als Ordner mit."
    )]
    OwnRecipe(String),
    #[error(
        "Auf dem Server ließ sich die neue Fassung nicht bauen. Geändert hat sich dort nichts. {0}"
    )]
    Build(String),
    #[error(
        "Die neue Fassung startet auf dem Server nicht. Deshalb bleibt dort alles, wie es war. {0}"
    )]
    Start(String),
    #[error(
        "Die neue Fassung startet auf dem Server nicht, und die vorige ließ sich nicht zurückholen. {0}"
    )]
    Stuck(String),
    #[error(
        "Für {domain} kam kein Zertifikat für https. Meist zeigt die Adresse noch nicht auf den Server, oder eine Firewall sperrt die Ports 80 und 443. Der Server sagt: {detail}"
    )]
    Certificate { domain: String, detail: String },
    #[error(
        "Auf dem Server läuft gerade schon eine Übertragung. Versuche es in ein paar Minuten noch einmal."
    )]
    ServerBusy,
    #[error(
        "Auf dem Server gibt es schon Einträge zu diesem Produkt. Sie bleiben, wie sie sind. Veröffentliche es noch einmal, ohne Einträge mitzunehmen."
    )]
    HasEntries,
    #[error("Diese Kopie gibt es auf dem Server nicht mehr.")]
    NoCopy,
    #[error(
        "Mit dieser Kopie läuft dein Produkt nicht. Deshalb gelten weiter die Einträge von vorher. {0}"
    )]
    CopyUnfit(String),
    #[error("Auf dem Server ging etwas schief: {0}")]
    OnServer(String),
    #[error(transparent)]
    Http(#[from] ForgeError),
}

impl PublishError {
    /// Der Zugang selbst taugt nicht. Von allein noch einmal versuchen hilft nicht.
    pub fn is_refusal(&self) -> bool {
        matches!(
            self,
            Self::Login | Self::HostKey | Self::PasswordExpired | Self::NoRoot(_)
        )
    }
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
    /// Der eigene Server hebt sie unter diesem Namen auf (ADR-0163).
    Release(String),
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
