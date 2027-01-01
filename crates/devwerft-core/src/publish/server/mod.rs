//! Der eigene Server (ADR-0163): Produkte mit Konten und Datenbank gehen mit
//! einem Klick dorthin. Die Arbeit auf dem Server macht `server.sh`, das bei
//! jedem Aufruf über SSH mitgeht. Hier steht, was wann geschieht und was seine
//! Antworten bedeuten.
//!
//! Eine neue Fassung wird neben der laufenden gebaut und mit einer Kopie der
//! Einträge ausprobiert. Erst dann wird gewechselt.

mod copies;
mod guard;
mod recipe;

pub use copies::{
    CopyKind, ServerCopies, ServerCopy, Trouble, bring_back, copies, download, hand_back,
};

use std::collections::BTreeSet;
use std::net::{IpAddr, ToSocketAddrs};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};

use super::draft::Draft;
use super::host::{Before, Host, PublishError};
use super::model::{Publication, Target};
use super::prepare::{Site, git};
use super::ssh::{self, Access, Output, Ssh, wait};
use crate::url::url_host_strict;

pub use guard::{
    read as guard_read, remove as guard_off, set as guard_set, test_mail as guard_test_mail,
};

const SCRIPT: &str = include_str!("server.sh");
const MINUTE: Duration = Duration::from_secs(60);
/// Kleine Server bauen langsam und laden vorher Node.js.
const BUILD: Duration = Duration::from_secs(40 * 60);
const WORK: Duration = Duration::from_secs(20 * 60);
/// So oft wird nach einer abgerissenen Verbindung nachgefragt, wie es ausging.
const TRIES: usize = 4;
/// So viel Platz (MB) braucht mindestens, wer Docker schon hat oder noch nicht.
const SPACE: (u64, u64) = (1000, 2500);
/// Hierfür gibt es Pakete von Docker selbst.
const FAMILIES: [&str; 7] = [
    "debian",
    "ubuntu",
    "fedora",
    "centos",
    "rhel",
    "rocky",
    "almalinux",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerTarget {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Die Adresse des Produkts, immer `https://` und ohne Ordner.
    pub url: String,
    /// Vom Menschen beim ersten Mal bestätigt.
    pub fingerprint: String,
    /// Unter diesem Namen liegt das Produkt dort. Er entsteht aus der ersten
    /// Adresse und bleibt, wenn sie sich ändert, sonst wären die Einträge weg.
    #[serde(default)]
    pub place: String,
}

impl ServerTarget {
    fn access(&self) -> Access<'_> {
        Access {
            host: &self.host,
            port: self.port,
            user: &self.user,
            fingerprint: Some(&self.fingerprint),
        }
    }

    fn domain(&self) -> &str {
        self.url.trim_start_matches("https://")
    }

    /// Name des Produkts im Netz der Container. Dort sind höchstens 63 Zeichen erlaubt.
    fn alias(&self) -> String {
        let sum = Sha1::digest(&self.place);
        let hex: String = sum.iter().take(6).map(|b| format!("{b:02x}")).collect();
        format!("app-{hex}")
    }

    /// Derselbe Server? Dann bleibt, was über das Produkt dort bekannt ist.
    pub fn same_server(&self, other: &Self) -> bool {
        (&self.host, self.port) == (&other.host, other.port)
    }

    /// Bleibt auf demselben Server am bisherigen Platz.
    fn stay_at(&mut self, old: &Self) {
        if self.same_server(old) {
            self.place.clone_from(&old.place);
        }
    }
}

/// Wie weit das Übertragen ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    Checking,
    Sending,
    Building,
    /// Die Einträge vom Rechner gehen mit (ADR-0165).
    Bringing,
    Trying,
    Securing,
    Starting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Engine {
    Missing,
    Stopped,
    /// Zu alt oder ohne „compose“.
    Outdated,
    Ready,
}

/// Ein belegter Port. `by` ist leer, wenn der Server nicht sagt, von wem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Busy {
    pub port: u16,
    pub by: Option<String>,
}

/// Wohin zeigt die Adresse?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Naming {
    Here,
    /// Woandershin. Das kann stimmen, etwa hinter einem Schutzdienst.
    Elsewhere,
    Missing,
}

/// Was auf dem Server zu finden ist, bevor sich dort etwas ändert.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checkup {
    pub system: String,
    pub docker: Engine,
    /// DEVwerft kann Docker dort selbst einrichten.
    pub can_install: bool,
    pub busy: Vec<Busy>,
    pub space_mb: u64,
    pub enough_space: bool,
    pub naming: Naming,
    /// Es kann losgehen.
    pub ready: bool,
    /// Dort liegen schon Einträge zu diesem Platz (ADR-0165).
    pub entries: bool,
    #[serde(skip)]
    running: Option<String>,
    #[serde(skip)]
    product: Option<(String, String)>,
}

/// Der Zugang samt dem, was das Produkt dort braucht.
pub struct Server<'a> {
    pub password: &'a str,
    /// Zugangsschlüssel für Dienste (ADR-0129).
    pub env: Vec<(String, String)>,
    /// Mit diesen Einträgen beginnt es dort, sonst leer: ein Ordner mit `data`. Nur beim
    /// ersten Mal, vorhandene Einträge werden nie ersetzt (ADR-0165).
    pub bring: Option<&'a Path>,
    pub report: &'a dyn Fn(Step),
}

fn local(text: &str) -> PublishError {
    PublishError::Local(text.into())
}

/// Womit sich der Server ausweist. Ein Passwort geht dabei nicht hinaus.
pub fn greet(host: &str, port: u16) -> Result<String, PublishError> {
    let (host, _) = ssh::login(host, "root")?;
    wait(ssh::greet(&host, port))
}

/// Bereinigt die Eingaben, ohne sie umzudeuten.
fn clean(mut target: ServerTarget) -> Result<ServerTarget, PublishError> {
    (target.host, target.user) = ssh::login(&target.host, &target.user)?;
    let url = target.url.trim();
    let url = match url.split_once("://") {
        Some(_) => url.to_string(),
        None => format!("https://{url}"),
    };
    let url =
        crate::url::validate_http_url(&url, true, false).map_err(|e| local(&e.to_string()))?;
    let domain = url
        .strip_prefix("https://")
        .filter(|rest| url_host_strict(&url).as_deref() == Some(&rest.to_lowercase()))
        .and_then(|rest| idna::domain_to_ascii_strict(rest).ok())
        .filter(|domain| domain == "localhost" || domain.contains('.'))
        .filter(|domain| domain.parse::<IpAddr>().is_err())
        .ok_or_else(|| {
            local("Die Adresse sieht so aus: notizen.example.de, ohne Ordner und ohne Port.")
        })?;
    if target.fingerprint.is_empty() {
        return Err(PublishError::HostKey);
    }
    target.place = format!("dw-{}", domain.replace('.', "_"));
    target.url = format!("https://{domain}");
    Ok(target)
}

/// Prüft den Zugang und sieht sich den Server an. Der Server muss sich so
/// ausweisen, wie es der Mensch bestätigt hat. `old` ist der bisherige Zugang,
/// falls das Produkt dort schon einmal lief.
pub fn connect(
    target: ServerTarget,
    password: &str,
    old: Option<&ServerTarget>,
) -> Result<(ServerTarget, Checkup), PublishError> {
    let mut target = clean(target)?;
    if let Some(old) = old {
        target.stay_at(old);
    }
    let checkup = check(&target, password)?;
    Ok((target, checkup))
}

pub fn check(target: &ServerTarget, password: &str) -> Result<Checkup, PublishError> {
    wait(async { Link::open(target, password).await?.checkup().await })
}

/// Richtet Docker ein. Nur, nachdem der Mensch zugestimmt hat.
pub fn set_up(target: &ServerTarget, password: &str) -> Result<Checkup, PublishError> {
    wait(async {
        let link = Link::open(target, password).await?;
        link.script("install", &[], Vec::new(), WORK).await?;
        link.checkup().await
    })
}

/// Der Link für das erste Konto. Er gilt 24 Stunden und für ein Konto.
pub fn invite(target: &ServerTarget, password: &str) -> Result<String, PublishError> {
    wait(async {
        let link = Link::open(target, password).await?;
        let out = link.script("invite", &[], Vec::new(), MINUTE).await?;
        out.split_whitespace()
            .find(|word| word.starts_with(&target.url) && word.contains("#invite="))
            .map(str::to_string)
            .ok_or_else(|| local("Dein Produkt hat keinen Einladungslink herausgegeben."))
    })
}

/// Woran sich ein Produkt wiedererkennen lässt, auch von einem anderen Rechner
/// aus: am ersten Commit.
fn identity(project: &Path) -> String {
    git(project, &["rev-list", "--max-parents=0", "HEAD"])
        .ok()
        .and_then(|all| all.lines().last().map(str::to_string))
        .unwrap_or_default()
}

fn addresses(host: &str) -> BTreeSet<IpAddr> {
    (host, 443)
        .to_socket_addrs()
        .map(|all| all.map(|a| a.ip().to_canonical()).collect())
        .unwrap_or_default()
}

fn naming(domain: &BTreeSet<IpAddr>, server: &BTreeSet<IpAddr>) -> Naming {
    if domain.is_empty() {
        Naming::Missing
    } else if domain.is_disjoint(server) {
        Naming::Elsewhere
    } else {
        Naming::Here
    }
}

fn read_checkup(text: &str, naming: Naming) -> Checkup {
    let value = |key: &str| {
        text.lines()
            .filter_map(|line| line.split_once('='))
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let docker = match value("docker").as_deref() {
        Some("ready") => Engine::Ready,
        Some("stopped") => Engine::Stopped,
        Some("outdated") => Engine::Outdated,
        _ => Engine::Missing,
    };
    let busy: Vec<Busy> = [80, 443]
        .into_iter()
        .filter_map(|port| {
            let by = value(&format!("port{port}"))?;
            Some(Busy {
                port,
                by: Some(by).filter(|by| by != "?"),
            })
        })
        .collect();
    let space_mb = value("space").and_then(|v| v.parse().ok()).unwrap_or(0);
    let needed = if docker == Engine::Missing {
        SPACE.1
    } else {
        SPACE.0
    };
    let enough_space = space_mb >= needed;
    let known = value("family").is_some_and(|f| FAMILIES.contains(&f.as_str()));
    let release = value("release");
    Checkup {
        system: value("system").unwrap_or_default(),
        docker,
        can_install: docker == Engine::Stopped || (docker == Engine::Missing && known),
        ready: docker == Engine::Ready
            && busy.is_empty()
            && enough_space
            && naming != Naming::Missing,
        busy,
        space_mb,
        enough_space,
        naming,
        entries: value("entries").is_some(),
        running: release.clone().filter(|_| value("running").is_some()),
        product: release.map(|_| {
            (
                value("product").unwrap_or_default(),
                value("title").unwrap_or_default(),
            )
        }),
    }
}

impl Checkup {
    /// Was dem Übertragen im Weg steht.
    fn obstacle(&self, domain: &str) -> Option<PublishError> {
        if self.docker != Engine::Ready {
            return Some(PublishError::Docker);
        }
        if let Some(busy) = self.busy.first() {
            let by = busy.by.clone().unwrap_or_else(|| "?".into());
            return Some(PublishError::Port {
                port: busy.port,
                by,
            });
        }
        if !self.enough_space {
            return Some(PublishError::Space);
        }
        (self.naming == Naming::Missing).then(|| PublishError::Address(domain.into()))
    }

    /// Ist der Weg frei? An dieser Stelle darf auch kein anderes Produkt liegen.
    fn clear(&self, target: &ServerTarget, project: &Path) -> Result<(), PublishError> {
        if let Some(obstacle) = self.obstacle(target.domain()) {
            return Err(obstacle);
        }
        match &self.product {
            Some((product, title)) if *product != identity(project) => {
                Err(PublishError::Taken(title.clone()))
            }
            _ => Ok(()),
        }
    }
}

/// Mit welchen Rechten die Arbeit auf dem Server läuft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rights {
    Root,
    /// `sudo` ohne Passwort.
    Free,
    /// `sudo` mit dem Passwort der Anmeldung.
    Password,
}

struct Link<'a> {
    ssh: Ssh,
    rights: Rights,
    target: &'a ServerTarget,
    password: &'a str,
}

/// Ein Wort für die Shell auf dem Server.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Verlangt der Server zuerst ein neues Passwort? Manche Anbieter schicken das
/// erste nur zum Wegwerfen.
fn expired(out: &Output) -> bool {
    let text = format!("{} {}", out.out, out.err).to_lowercase();
    text.contains("password")
        && ["expired", "change required", "must change", "aged"]
            .iter()
            .any(|word| text.contains(word))
}

impl<'a> Link<'a> {
    async fn open(target: &'a ServerTarget, password: &'a str) -> Result<Self, PublishError> {
        let ssh = ssh::open(target.access(), password).await?;
        let mut link = Self {
            ssh,
            rights: Rights::Root,
            target,
            password,
        };
        let who = "id -u; sudo -n true 2>/dev/null && echo free";
        let out = link.ssh.run(who, Vec::new(), MINUTE).await?;
        if expired(&out) {
            return Err(PublishError::PasswordExpired);
        }
        let mut lines = out.out.lines().map(str::trim);
        link.rights = match (lines.next(), lines.next()) {
            (Some("0"), _) => Rights::Root,
            (_, Some("free")) => Rights::Free,
            _ => Rights::Password,
        };
        if link.rights == Rights::Password {
            let out = link.shell("true", Vec::new(), MINUTE).await?;
            if out.code != Some(0) {
                return Err(PublishError::NoRoot(target.user.clone()));
            }
        }
        Ok(link)
    }

    /// `command` mit vollen Rechten. Das Passwort steht nie in der Befehlszeile,
    /// dort könnten es andere auf dem Server lesen.
    async fn shell(
        &self,
        command: &str,
        input: Vec<u8>,
        limit: Duration,
    ) -> Result<Output, PublishError> {
        let (command, input) = self.with_rights(command, input);
        self.ssh.run(&command, input, limit).await
    }

    fn with_rights(&self, command: &str, input: Vec<u8>) -> (String, Vec<u8>) {
        match self.rights {
            Rights::Root => (command.to_string(), input),
            Rights::Free => (format!("sudo -n {command}"), input),
            Rights::Password => {
                let mut all = format!("{}\n", self.password).into_bytes();
                all.extend(input);
                (format!("sudo -k -S -p '' {command}"), all)
            }
        }
    }

    /// Der Aufruf von `server.sh` samt dem Hilfsprogramm für die Kopien.
    fn command(&self, name: &str, args: &[&str]) -> String {
        let script = format!("KEEPER={}\n{SCRIPT}", quoted(copies::KEEPER));
        self.call(&script, name, args)
    }

    fn call(&self, script: &str, name: &str, args: &[&str]) -> String {
        let words: Vec<String> = [name, &self.target.place]
            .iter()
            .chain(args)
            .map(|word| quoted(word))
            .collect();
        format!("sh -c {} devwerft {}", quoted(script), words.join(" "))
    }

    async fn script(
        &self,
        name: &str,
        args: &[&str],
        input: Vec<u8>,
        limit: Duration,
    ) -> Result<String, PublishError> {
        self.answer(&self.command(name, args), input, limit).await
    }

    async fn send(
        &self,
        script: &str,
        name: &str,
        args: &[&str],
        input: Vec<u8>,
        limit: Duration,
    ) -> Result<String, PublishError> {
        self.answer(&self.call(script, name, args), input, limit)
            .await
    }

    async fn answer(
        &self,
        command: &str,
        input: Vec<u8>,
        limit: Duration,
    ) -> Result<String, PublishError> {
        let out = self.shell(command, input, limit).await?;
        match out.code {
            Some(0) => Ok(out.out),
            Some(code) => Err(self.failure(code, &out)),
            None => Err(PublishError::Lost),
        }
    }

    fn failure(&self, code: u32, out: &Output) -> PublishError {
        let said = super::prepare::tail(&format!("{}\n{}", out.out, out.err));
        match code {
            20 => PublishError::Build(said),
            21 => PublishError::Start(said),
            22 => PublishError::Space,
            24 => PublishError::Stuck(said),
            25 => PublishError::CopyUnfit(said),
            26 => PublishError::HasEntries,
            27 => PublishError::NoCopy,
            30 => PublishError::Certificate {
                domain: self.target.domain().into(),
                detail: if said.is_empty() { "–".into() } else { said },
            },
            40 => PublishError::DockerByHand,
            41 => PublishError::DockerOld,
            42 => PublishError::DockerFailed(said),
            50 => PublishError::ServerBusy,
            _ => PublishError::OnServer(copies::reason(&said)),
        }
    }

    async fn checkup(&self) -> Result<Checkup, PublishError> {
        let text = self.script("inspect", &[], Vec::new(), MINUTE).await?;
        let naming = naming(
            &addresses(self.target.domain()),
            &addresses(&self.target.host),
        );
        Ok(read_checkup(&text, naming))
    }
}

/// Reißt die Verbindung ab, arbeitet der Server weiter. Dann wird derselbe Befehl
/// noch einmal geschickt: Er wartet auf den ersten und meldet, wie es ausging.
async fn insist(
    target: &ServerTarget,
    password: &str,
    name: &str,
    args: &[&str],
) -> Result<(), PublishError> {
    let mut last = PublishError::Lost;
    for round in 0..TRIES {
        if round > 0 {
            tokio::time::sleep(Duration::from_secs(2 << round)).await;
        }
        let done = async {
            let link = Link::open(target, password).await?;
            link.script(name, args, Vec::new(), WORK).await
        };
        match done.await {
            Ok(_) => return Ok(()),
            // Nicht erreicht oder abgerissen.
            Err(err @ (PublishError::Lost | PublishError::Server(_))) => last = err,
            Err(err) => return Err(err),
        }
    }
    Err(last)
}

fn space(publication: &Publication) -> Result<&ServerTarget, PublishError> {
    match &publication.target {
        Target::Server(target) => Ok(target),
        _ => Err(local("Falsches Ziel.")),
    }
}

fn no_draft() -> PublishError {
    local("Auf dem eigenen Server gibt es keinen Entwurf.")
}

/// Jede Übertragung bekommt einen eigenen Namen, auch wenn sich nur ein
/// Zugangsschlüssel geändert hat.
fn release_name(commit: &str) -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("{}-{seconds}", commit.chars().take(12).collect::<String>())
}

impl Host for Server<'_> {
    /// Ersetzt wird dort nie etwas. Was im Weg steht, kommt vor der Frage nach dem Okay.
    fn conflicts(&self, _: &Site, publication: &Publication) -> Result<Vec<String>, PublishError> {
        let target = space(publication)?;
        check(target, self.password)?.clear(target, &publication.project)?;
        Ok(Vec::new())
    }

    fn upload(
        &self,
        site: &Site,
        publication: &mut Publication,
        _: bool,
        _: &mut dyn FnMut(usize, usize),
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let target = space(publication)?.clone();
        let release = release_name(&site.commit);
        let title = site.title().unwrap_or_default();
        let label = format!(
            "product={}\ntitle={}\n",
            identity(&publication.project),
            title.lines().map(str::trim).collect::<Vec<_>>().join(" ")
        );
        let domain = target.domain();
        let package = recipe::pack(site, &target, &release, &self.env, &label)?;
        wait(async {
            (self.report)(Step::Checking);
            let link = Link::open(&target, self.password).await?;
            let found = link.checkup().await?;
            found.clear(&target, &publication.project)?;
            if self.bring.is_some() && found.entries {
                return Err(PublishError::HasEntries);
            }
            (self.report)(Step::Sending);
            link.script("receive", &[&release], package, WORK).await?;
            (self.report)(Step::Building);
            link.script("build", &[&release], Vec::new(), BUILD).await?;
            let mut args = vec![release.clone(), domain.to_string()];
            if let Some(entries) = self.bring {
                (self.report)(Step::Bringing);
                args.push(link.accept(entries, Some(&release)).await?);
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            (self.report)(Step::Trying);
            link.script("try", &args, Vec::new(), WORK).await?;
            (self.report)(Step::Securing);
            link.script("open", &[domain, &target.alias()], Vec::new(), WORK)
                .await?;
            (self.report)(Step::Starting);
            insist(&target, self.password, "switch", &args).await
        })?;
        saved(publication)
    }

    /// Die laufende Fassung bleibt auf dem Server liegen, samt Kopie der Einträge.
    fn before(&self, _: &Site, publication: &Publication) -> Result<Option<Before>, PublishError> {
        let found = check(space(publication)?, self.password)?;
        Ok(found.running.map(Before::Release))
    }

    fn restore(
        &self,
        before: &Before,
        publication: &mut Publication,
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let Before::Release(release) = before else {
            return Err(local("Falsches Ziel."));
        };
        let target = space(publication)?;
        let args = [release.as_str(), target.domain()];
        wait(insist(target, self.password, "back", &args))?;
        saved(publication)
    }

    fn show(
        &self,
        _: &Site,
        _: &mut Publication,
        _: &mut dyn FnMut(usize, usize),
        _: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        Err(no_draft())
    }

    fn withdraw(&self, _: &Draft, _: &Publication) -> Result<(), PublishError> {
        Err(no_draft())
    }

    fn take_offline(&self, publication: &mut Publication) -> Result<(), PublishError> {
        wait(insist(space(publication)?, self.password, "stop", &[]))?;
        publication.online = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(url: &str) -> ServerTarget {
        ServerTarget {
            host: " ssh://203.0.113.7 ".into(),
            port: 22,
            user: " root ".into(),
            url: url.into(),
            fingerprint: "SHA256:x".into(),
            place: String::new(),
        }
    }

    #[test]
    fn eingaben_werden_bereinigt_und_geprueft() {
        let ok = clean(target("Notizen.Example.de/")).unwrap();
        assert_eq!(
            [&ok.host, &ok.user, &ok.url, &ok.place],
            [
                "203.0.113.7",
                "root",
                "https://notizen.example.de",
                "dw-notizen_example_de"
            ]
        );
        assert_eq!(
            clean(target("https://bücher.de")).unwrap().url,
            "https://xn--bcher-kva.de"
        );
        for bad in [
            "http://a.de",
            "https://a.de/app",
            "https://a.de:8443",
            "https://1.2.3.4",
            "server",
            "a b.de",
            "a.de;reboot",
            "a_b.de",
            "",
        ] {
            assert!(clean(target(bad)).is_err(), "{bad}");
        }
        let unknown = ServerTarget {
            fingerprint: String::new(),
            ..target("a.de")
        };
        assert!(matches!(clean(unknown), Err(PublishError::HostKey)));
    }

    #[test]
    fn neue_adresse_behaelt_den_platz_nur_auf_demselben_server() {
        let old = clean(target("alt.de")).unwrap();
        let mut new = clean(target("neu.de")).unwrap();
        new.stay_at(&old);
        assert_eq!(new.place, "dw-alt_de");
        let mut moved = clean(ServerTarget {
            host: "203.0.113.8".into(),
            ..target("neu.de")
        })
        .unwrap();
        moved.stay_at(&old);
        assert_eq!(moved.place, "dw-neu_de");
    }

    #[test]
    fn befund_vom_server() {
        let empty = read_checkup(
            "system=Debian GNU/Linux 13 (trixie)\nfamily=debian\ndocker=missing\nport80=\nport443=\nspace=9000\n",
            Naming::Here,
        );
        assert_eq!(empty.system, "Debian GNU/Linux 13 (trixie)");
        assert!(empty.can_install && !empty.ready && empty.enough_space);
        assert!(matches!(empty.obstacle("a.de"), Some(PublishError::Docker)));

        let taken = read_checkup(
            "family=alpine\ndocker=ready\nport80=nginx\nport443=?\nspace=1500\n",
            Naming::Here,
        );
        assert_eq!(
            taken.busy,
            [
                Busy {
                    port: 80,
                    by: Some("nginx".into())
                },
                Busy {
                    port: 443,
                    by: None
                }
            ]
        );
        assert!(!taken.ready && !taken.can_install);
        assert!(
            taken
                .obstacle("a.de")
                .unwrap()
                .to_string()
                .contains("nginx")
        );

        let full = read_checkup("docker=ready\nspace=200\n", Naming::Here);
        assert!(matches!(full.obstacle("a.de"), Some(PublishError::Space)));
        let good = "docker=ready\nspace=5000\nrelease=abc-1\nproduct=p\ntitle=A=B\n";
        let nowhere = read_checkup(good, Naming::Missing);
        assert!(matches!(
            nowhere.obstacle("a.de"),
            Some(PublishError::Address(_))
        ));
        let ready = read_checkup(good, Naming::Elsewhere);
        assert!(ready.ready && ready.obstacle("a.de").is_none());
        assert_eq!(ready.running, None);
        assert_eq!(ready.product, Some(("p".into(), "A=B".into())));
        let runs = read_checkup(&format!("{good}running=yes\n"), Naming::Here);
        assert_eq!(runs.running.as_deref(), Some("abc-1"));
    }

    #[test]
    fn wohin_die_adresse_zeigt() {
        let ips = |all: &[&str]| all.iter().map(|ip| ip.parse().unwrap()).collect();
        let server = ips(&["203.0.113.7", "2001:db8::7"]);
        assert_eq!(naming(&ips(&["2001:db8::7"]), &server), Naming::Here);
        assert_eq!(naming(&ips(&["198.51.100.1"]), &server), Naming::Elsewhere);
        assert_eq!(naming(&BTreeSet::new(), &server), Naming::Missing);
    }

    #[test]
    fn woerter_fuer_die_shell() {
        assert_eq!(quoted("a'b $(x)"), r"'a'\''b $(x)'");
    }
}
