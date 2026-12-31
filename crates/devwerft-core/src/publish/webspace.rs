//! Eigener Webspace oder Server über SFTP. Gelöscht wird nur, was DEVwerft
//! selbst hochgeladen hat; Fremdes wird nur nach Bestätigung ersetzt.

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::HashAlg;
use russh_sftp::client::SftpSession;
use russh_sftp::client::error::Error as SftpError;
use russh_sftp::protocol::StatusCode;
use sha1::{Digest, Sha1};

use super::draft::{Draft, draft_name, draft_url, is_draft_name};
use super::host::{Before, Host, PublishError};
use super::model::{Publication, Target, WebspaceTarget};
use super::offline::WORKER;
use super::prepare::Site;

const CONNECT: Duration = Duration::from_secs(20);
const REPLY_SECS: u64 = 60;
/// Dateien entstehen unter diesem Zusatz und werden dann ausgetauscht. So
/// sehen Besucher nie eine halbe Datei.
const PART: &str = ".devwerft-neu";

pub struct Webspace<'a> {
    password: &'a str,
}

impl<'a> Webspace<'a> {
    pub fn new(password: &'a str) -> Self {
        Self { password }
    }
}

/// Lässt nur den bekannten Server durch und merkt sich, wer geantwortet hat.
struct Doorman {
    expected: Option<String>,
    seen: Arc<Mutex<Option<String>>>,
}

impl client::Handler for Doorman {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false);
        };
        let print = key.fingerprint(HashAlg::Sha256).to_string();
        let fits = self.expected.as_ref().is_none_or(|e| *e == print);
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(print);
        }
        Ok(fits)
    }
}

struct Connection {
    // Mit dem Griff endet die Verbindung.
    _ssh: Handle<Doorman>,
    sftp: SftpSession,
    fingerprint: String,
}

fn server(err: impl std::fmt::Display) -> PublishError {
    PublishError::Server(err.to_string())
}

/// Führt die Übertragung auf einem eigenen, kurzlebigen Ablauf aus.
fn wait<T>(work: impl Future<Output = Result<T, PublishError>>) -> Result<T, PublishError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(server)?
        .block_on(work)
}

async fn open(target: &WebspaceTarget, password: &str) -> Result<Connection, PublishError> {
    let seen = Arc::new(Mutex::new(None));
    let doorman = Doorman {
        expected: target.fingerprint.clone(),
        seen: Arc::clone(&seen),
    };
    let mut config = client::Config::default();
    config.keepalive_interval = Some(Duration::from_secs(15));
    config.nodelay = true;
    let work = async {
        let mut ssh = client::connect(
            Arc::new(config),
            (target.host.as_str(), target.port),
            doorman,
        )
        .await
        .map_err(|err| match err {
            russh::Error::UnknownKey => PublishError::HostKey,
            err => PublishError::Server(format!("Keine Verbindung zu {}: {err}", target.host)),
        })?;
        let login = ssh
            .authenticate_password(&target.user, password)
            .await
            .map_err(server)?;
        if !login.success() {
            return Err(PublishError::Login);
        }
        let channel = ssh.channel_open_session().await.map_err(server)?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(server)?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .map_err(server)?;
        sftp.set_timeout(REPLY_SECS);
        Ok((ssh, sftp))
    };
    let (ssh, sftp) = tokio::time::timeout(CONNECT, work)
        .await
        .map_err(|_| PublishError::Server(format!("{} antwortet nicht.", target.host)))??;
    let fingerprint = seen
        .lock()
        .ok()
        .and_then(|mut s| s.take())
        .unwrap_or_default();
    Ok(Connection {
        _ssh: ssh,
        sftp,
        fingerprint,
    })
}

/// Bereinigt die Eingaben, ohne sie umzudeuten.
fn clean(mut target: WebspaceTarget) -> Result<WebspaceTarget, PublishError> {
    let invalid = |text: &str| Err(PublishError::Local(text.into()));
    target.host = target.host.trim().trim_start_matches("sftp://").to_string();
    target.user = target.user.trim().to_string();
    let host_ok = !target.host.is_empty()
        && target
            .host
            .chars()
            .all(|c| c.is_alphanumeric() || ".-:".contains(c));
    if !host_ok {
        return invalid("Der Server heißt meist so ähnlich wie „ssh.anbieter.de“.");
    }
    if target.user.is_empty() {
        return invalid("Der Benutzername fehlt.");
    }
    let folder = target.folder.trim();
    let absolute = folder.starts_with('/');
    let folder = folder.trim_matches('/');
    if folder.split('/').any(|part| part == "..") || folder.chars().any(char::is_control) {
        return invalid("Dieser Ordner ist nicht erlaubt.");
    }
    target.folder = match (absolute, folder) {
        (_, "") => ".".into(),
        (true, folder) => format!("/{folder}"),
        (false, folder) => folder.into(),
    };
    target.url = crate::url::validate_http_url(&target.url, true, false)
        .map_err(|e| PublishError::Local(e.to_string()))?;
    Ok(target)
}

/// Prüft Zugang und Ordner. Zurück kommt das Ziel samt Serverschlüssel.
pub fn connect(target: WebspaceTarget, password: &str) -> Result<WebspaceTarget, PublishError> {
    let mut target = clean(target)?;
    wait(async {
        let link = open(&target, password).await?;
        let found = link.sftp.metadata(target.folder.as_str()).await;
        if !found.is_ok_and(|meta| meta.is_dir()) {
            let mut names: Vec<String> = link
                .sftp
                .read_dir(".")
                .await
                .map(|dir| {
                    dir.filter(|e| e.metadata().is_dir())
                        .map(|e| e.file_name().to_string())
                        .filter(|name| !name.starts_with('.'))
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            names.truncate(10);
            return Err(PublishError::Folder {
                folder: target.folder.clone(),
                available: if names.is_empty() {
                    "keine Ordner".into()
                } else {
                    names.join(", ")
                },
            });
        }
        target.fingerprint = Some(link.fingerprint);
        Ok(target)
    })
}

fn space(publication: &Publication) -> Result<&WebspaceTarget, PublishError> {
    match &publication.target {
        Target::Webspace(space) => Ok(space),
        Target::Netlify { .. } => Err(PublishError::Local("Falsches Ziel.".into())),
    }
}

impl Connection {
    /// Größe einer Datei, `None`, wenn dort nichts liegt.
    async fn size(&self, path: &str) -> Result<Option<u64>, PublishError> {
        match self.sftp.metadata(path).await {
            Ok(meta) => Ok(Some(meta.size.unwrap_or_default())),
            Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(None),
            Err(err) => Err(server(err)),
        }
    }

    async fn conflicts(
        &self,
        folder: &str,
        site: &Site,
        uploaded: &BTreeMap<String, String>,
    ) -> Result<Vec<String>, PublishError> {
        // Je Ordner eine Abfrage statt einer je Datei.
        let mut listed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut found = Vec::new();
        for file in &site.files {
            if uploaded.contains_key(&file.path) {
                continue;
            }
            let (dir, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
            if !listed.contains_key(dir) {
                let names = match self.sftp.read_dir(format!("{folder}/{dir}")).await {
                    Ok(entries) => entries.map(|e| e.file_name().to_string()).collect(),
                    Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => {
                        BTreeSet::new()
                    }
                    Err(err) => return Err(server(err)),
                };
                listed.insert(dir.to_string(), names);
            }
            if listed[dir].contains(name) {
                found.push(file.path.clone());
            }
        }
        Ok(found)
    }

    async fn make_folders(
        &self,
        folder: &str,
        path: &str,
        known: &mut BTreeSet<String>,
    ) -> Result<(), PublishError> {
        for (at, _) in path.match_indices('/') {
            let dir = format!("{folder}/{}", &path[..at]);
            if known.contains(&dir) {
                continue;
            }
            if self.size(&dir).await?.is_none() {
                self.sftp.create_dir(dir.as_str()).await.map_err(server)?;
            }
            known.insert(dir);
        }
        Ok(())
    }

    async fn put(&self, path: &str, content: &[u8]) -> Result<(), PublishError> {
        let part = format!("{path}{PART}");
        self.sftp
            .write(part.as_str(), content)
            .await
            .map_err(server)?;
        let swapped = self
            .sftp
            .posix_rename(part.as_str(), path)
            .await
            .map_err(server)?;
        if !swapped {
            // Manche Server können vorhandene Dateien nicht direkt austauschen.
            if self.size(path).await?.is_some() {
                self.sftp.remove_file(path).await.map_err(server)?;
            }
            self.sftp
                .rename(part.as_str(), path)
                .await
                .map_err(server)?;
        }
        Ok(())
    }

    /// Löscht einen Ordner samt Inhalt. Verknüpfungen werden entfernt, nicht verfolgt.
    async fn remove_tree(&self, folder: &str) -> Result<(), PublishError> {
        let mut dirs = vec![folder.to_string()];
        let mut at = 0;
        while let Some(dir) = dirs.get(at).cloned() {
            at += 1;
            let entries = match self.sftp.read_dir(dir.as_str()).await {
                Ok(entries) => entries,
                Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => {
                    return Ok(());
                }
                Err(err) => return Err(server(err)),
            };
            for entry in entries {
                let name = entry.file_name();
                if name == "." || name == ".." {
                    continue;
                }
                let path = format!("{dir}/{name}");
                if entry.file_type().is_dir() {
                    dirs.push(path);
                } else {
                    self.sftp.remove_file(path).await.map_err(server)?;
                }
            }
        }
        for dir in dirs.iter().rev() {
            self.sftp.remove_dir(dir.as_str()).await.map_err(server)?;
        }
        Ok(())
    }

    /// Löscht Dateien und danach leer gewordene Ordner.
    async fn remove(&self, folder: &str, paths: &[String]) -> Result<(), PublishError> {
        let mut dirs = BTreeSet::new();
        for path in paths {
            match self.sftp.remove_file(format!("{folder}/{path}")).await {
                Ok(()) => {}
                Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => {}
                Err(err) => return Err(server(err)),
            }
            dirs.extend(
                path.match_indices('/')
                    .map(|(at, _)| path[..at].to_string()),
            );
        }
        // Unterordner zuerst. Nicht leere lehnt der Server von selbst ab.
        for dir in dirs.iter().rev() {
            let _ = self.sftp.remove_dir(format!("{folder}/{dir}")).await;
        }
        Ok(())
    }
}

/// Seiten kommen zuletzt, die Startseite nach allen anderen: Bis dahin zeigt sie auf
/// die alten Bausteine. Der Vorrat für unterwegs (ADR-0119) schließt ab, sonst legten
/// Besucher während der Übertragung halb Altes zurück.
fn rank(path: &str) -> u8 {
    match path {
        WORKER => 3,
        "index.html" => 2,
        p if p.ends_with(".html") => 1,
        _ => 0,
    }
}

fn kept(err: std::io::Error) -> PublishError {
    PublishError::Local(format!(
        "Die vorige Fassung ließ sich nicht aufheben: {err}"
    ))
}

fn hex(content: &[u8]) -> String {
    Sha1::digest(content)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Host for Webspace<'_> {
    fn conflicts(
        &self,
        site: &Site,
        publication: &Publication,
    ) -> Result<Vec<String>, PublishError> {
        let target = space(publication)?;
        wait(async {
            let link = open(target, self.password).await?;
            link.conflicts(&target.folder, site, &publication.uploaded)
                .await
        })
    }

    fn upload(
        &self,
        site: &Site,
        publication: &mut Publication,
        replace: bool,
        progress: &mut dyn FnMut(usize, usize),
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let target = space(publication)?.clone();
        let folder = target.folder.as_str();
        let result = wait(async {
            let link = open(&target, self.password).await?;
            if !replace {
                let taken = link.conflicts(folder, site, &publication.uploaded).await?;
                if !taken.is_empty() {
                    return Err(PublishError::Occupied(taken));
                }
            }
            let mut files: Vec<_> = site.files.iter().collect();
            files.sort_by_key(|f| (rank(&f.path), &f.path));
            let mut known = BTreeSet::new();
            progress(0, files.len());
            for (done, file) in files.iter().enumerate() {
                let path = format!("{folder}/{}", file.path);
                let unchanged = publication.uploaded.get(&file.path) == Some(&file.sha1)
                    && link.size(&path).await? == Some(file.size);
                if !unchanged {
                    link.make_folders(folder, &file.path, &mut known).await?;
                    link.put(&path, &site.read(&file.path)?).await?;
                    publication
                        .uploaded
                        .insert(file.path.clone(), file.sha1.clone());
                }
                progress(done + 1, files.len());
            }
            let current: BTreeSet<&str> = site.files.iter().map(|f| f.path.as_str()).collect();
            let old: Vec<String> = publication
                .uploaded
                .keys()
                .filter(|p| !current.contains(p.as_str()))
                .cloned()
                .collect();
            link.remove(folder, &old).await?;
            publication
                .uploaded
                .retain(|path, _| current.contains(path.as_str()));
            Ok(())
        });
        // Auch nach einem Abbruch muss bekannt sein, was schon dort liegt.
        saved(publication)?;
        result
    }

    /// Holt, was sich ändern würde, in einen Ordner auf diesem Rechner. Auf dem
    /// Webspace läge es sonst für jeden lesbar herum.
    fn before(
        &self,
        site: &Site,
        publication: &Publication,
    ) -> Result<Option<Before>, PublishError> {
        let target = space(publication)?;
        let next: BTreeMap<&str, &str> = site
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.sha1.as_str()))
            .collect();
        let dir = tempfile::Builder::new()
            .prefix("devwerft-vorher-")
            .tempdir()
            .map_err(kept)?;
        let mut uploaded = publication.uploaded.clone();
        let mut paths = Vec::new();
        wait(async {
            let link = open(target, self.password).await?;
            let folder = target.folder.as_str();
            let foreign = link.conflicts(folder, site, &publication.uploaded).await?;
            let own = publication
                .uploaded
                .iter()
                .filter(|(path, sha1)| next.get(path.as_str()) != Some(&sha1.as_str()))
                .map(|(path, _)| path.clone());
            for path in own.chain(foreign) {
                let content = match link.sftp.read(format!("{folder}/{path}")).await {
                    Ok(content) => content,
                    Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => {
                        uploaded.remove(&path);
                        continue;
                    }
                    Err(err) => return Err(server(err)),
                };
                if let Some(sha1) = uploaded.get_mut(&path) {
                    *sha1 = hex(&content);
                }
                let file = dir.path().join(&path);
                if let Some(parent) = file.parent() {
                    std::fs::create_dir_all(parent).map_err(kept)?;
                }
                std::fs::write(&file, &content).map_err(kept)?;
                paths.push(path);
            }
            Ok(())
        })?;
        paths.sort_by_key(|p| (rank(p), p.clone()));
        Ok(Some(Before::Files {
            dir,
            paths,
            uploaded,
        }))
    }

    fn restore(
        &self,
        before: &Before,
        publication: &mut Publication,
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let Before::Files {
            dir,
            paths,
            uploaded,
        } = before
        else {
            return Err(PublishError::Local("Falsches Ziel.".into()));
        };
        let target = space(publication)?.clone();
        let folder = target.folder.as_str();
        let result = wait(async {
            let link = open(&target, self.password).await?;
            let mut known = BTreeSet::new();
            for path in paths {
                let content = std::fs::read(dir.path().join(path)).map_err(kept)?;
                link.make_folders(folder, path, &mut known).await?;
                link.put(&format!("{folder}/{path}"), &content).await?;
                match uploaded.get(path) {
                    Some(sha1) => publication.uploaded.insert(path.clone(), sha1.clone()),
                    // Gehörte schon vorher jemand anderem.
                    None => publication.uploaded.remove(path),
                };
            }
            let added: Vec<String> = publication
                .uploaded
                .keys()
                .filter(|path| !uploaded.contains_key(*path))
                .cloned()
                .collect();
            link.remove(folder, &added).await?;
            publication.uploaded.clone_from(uploaded);
            Ok(())
        });
        saved(publication)?;
        result
    }

    /// Ein Unterordner mit einem Namen, den niemand errät.
    fn show(
        &self,
        site: &Site,
        publication: &mut Publication,
        progress: &mut dyn FnMut(usize, usize),
        saved: &mut dyn FnMut(&Publication) -> Result<(), PublishError>,
    ) -> Result<(), PublishError> {
        let target = space(publication)?.clone();
        let name = draft_name()?;
        let url = draft_url(&target, &name);
        publication.draft = Some(Draft::new(&site.commit, name.clone(), Some(url)));
        saved(publication)?;
        wait(async {
            let link = open(&target, self.password).await?;
            let folder = format!("{}/{name}", target.folder);
            link.sftp
                .create_dir(folder.as_str())
                .await
                .map_err(server)?;
            let mut files: Vec<_> = site.files.iter().collect();
            files.sort_by_key(|f| (rank(&f.path), &f.path));
            let mut known = BTreeSet::new();
            progress(0, files.len());
            for (done, file) in files.iter().enumerate() {
                link.make_folders(&folder, &file.path, &mut known).await?;
                let path = format!("{folder}/{}", file.path);
                link.put(&path, &site.read(&file.path)?).await?;
                progress(done + 1, files.len());
            }
            Ok(())
        })
    }

    /// Der ganze Ordner gehört DEVwerft, auch nach einer abgebrochenen Übertragung.
    fn withdraw(&self, draft: &Draft, publication: &Publication) -> Result<(), PublishError> {
        let target = space(publication)?;
        if !is_draft_name(&draft.place) {
            return Err(PublishError::Local(
                "Dieser Ordner ist nicht erlaubt.".into(),
            ));
        }
        wait(async {
            let link = open(target, self.password).await?;
            link.remove_tree(&format!("{}/{}", target.folder, draft.place))
                .await
        })
    }

    fn take_offline(&self, publication: &mut Publication) -> Result<(), PublishError> {
        let target = space(publication)?.clone();
        let mut paths: Vec<String> = publication.uploaded.keys().cloned().collect();
        paths.sort_by_key(|p| std::cmp::Reverse(rank(p)));
        wait(async {
            let link = open(&target, self.password).await?;
            link.remove(&target.folder, &paths).await
        })?;
        publication.uploaded.clear();
        publication.online = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(host: &str, folder: &str, url: &str) -> WebspaceTarget {
        WebspaceTarget {
            host: host.into(),
            port: 22,
            user: " ich ".into(),
            folder: folder.into(),
            url: url.into(),
            fingerprint: None,
        }
    }

    #[test]
    fn eingaben_werden_bereinigt_und_geprueft() {
        let ok = clean(target("sftp://a.de", "/htdocs/", "https://a.de/")).unwrap();
        assert_eq!(
            (ok.host.as_str(), ok.user.as_str(), ok.folder.as_str()),
            ("a.de", "ich", "/htdocs")
        );
        assert_eq!(ok.url, "https://a.de");
        assert_eq!(
            clean(target("a.de", "/", "https://a.de")).unwrap().folder,
            "."
        );
        assert!(clean(target("a.de", "../b", "https://a.de")).is_err());
        assert!(clean(target("a b", "", "https://a.de")).is_err());
        assert!(clean(target("a.de", "", "http://a.de")).is_err());
    }

    #[test]
    fn startseite_kommt_zuletzt() {
        let mut files = [WORKER, "index.html", "b.html", "a.js"];
        files.sort_by_key(|f| rank(f));
        assert_eq!(files, ["a.js", "b.html", "index.html", WORKER]);
    }
}
