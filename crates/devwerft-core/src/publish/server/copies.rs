//! Einträge auf dem eigenen Server (ADR-0165): mitnehmen, täglich kopieren, auf den
//! Rechner holen und zurückholen. Die Arbeit an den Dateien macht `kopien.cjs`, das
//! `server.sh` mit dem Node.js des Produkts startet.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Seek, Write};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use tar::{Archive, Builder};

use super::super::host::PublishError;
use super::super::ssh::wait;
use super::{Link, MINUTE, ServerTarget, insist, local};
use crate::vault::{self, DATA, Migrations};

pub(super) const KEEPER: &str = include_str!("kopien.cjs");
/// Einträge mit Fotos können groß sein und langsame Leitungen haben.
const HAUL: Duration = Duration::from_secs(2 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopyKind {
    Daily,
    /// Der Stand vor einem Zurückholen.
    Before,
    /// Vom Rechner mitgebracht.
    Brought,
}

/// Eine Kopie auf dem Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerCopy {
    pub id: String,
    pub at: i64,
    pub kind: CopyKind,
    pub bytes: u64,
    /// `None`, wenn sich die Datenbank nicht lesen lässt.
    pub entries: Option<u64>,
}

/// Warum die letzte tägliche Kopie scheiterte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trouble {
    pub at: i64,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ServerCopies {
    /// Die neueste zuerst.
    pub copies: Vec<ServerCopy>,
    pub trouble: Option<Trouble>,
}

/// So steht es in `kopie.json`.
#[derive(Deserialize)]
struct Noted {
    id: String,
    at: i64,
    kind: CopyKind,
    bytes: u64,
    tables: BTreeMap<String, u64>,
    migrations: Option<Migrations>,
    #[serde(default)]
    damaged: bool,
}

#[derive(Deserialize)]
struct Answer {
    copies: Vec<Noted>,
    trouble: Option<Trouble>,
}

/// Macht aus den kurzen Fehlern von `kopien.cjs` ganze Sätze.
pub(super) fn reason(said: &str) -> String {
    let (kind, detail) = said.split_once(": ").unwrap_or((said, ""));
    match kind {
        "space" => "Auf dem Server ist zu wenig Platz für eine Kopie.".into(),
        "empty" => "In der Kopie ist nichts.".into(),
        "damaged" => format!("Die Datenbank ist beschädigt: {detail}"),
        _ => said.into(),
    }
}

fn read(text: &str) -> Result<ServerCopies, PublishError> {
    let answer: Answer = serde_json::from_str(text.trim())
        .map_err(|e| PublishError::OnServer(format!("Das Verzeichnis ist nicht lesbar: {e}")))?;
    let copies = answer.copies.into_iter().map(|c| ServerCopy {
        entries: (!c.damaged && !c.tables.is_empty())
            .then(|| vault::entries(&c.tables, &c.migrations.unwrap_or_default())),
        id: c.id,
        at: c.at,
        kind: c.kind,
        bytes: c.bytes,
    });
    Ok(ServerCopies {
        copies: copies.collect(),
        trouble: answer.trouble.map(|trouble| Trouble {
            text: reason(&trouble.text),
            ..trouble
        }),
    })
}

/// Welche Kopien es dort gibt. Ändert nichts.
pub fn copies(target: &ServerTarget, password: &str) -> Result<ServerCopies, PublishError> {
    wait(async {
        let link = Link::open(target, password).await?;
        read(&link.script("copies", &[], Vec::new(), MINUTE).await?)
    })
}

fn is_copy_id(id: &str) -> bool {
    id.len() == 15 && id.bytes().all(|b| b.is_ascii_digit())
}

/// Holt eine Kopie nach `dest`. Dort liegt danach der Ordner `data`.
pub fn download(
    target: &ServerTarget,
    password: &str,
    id: &str,
    dest: &Path,
) -> Result<(), PublishError> {
    if !is_copy_id(id) {
        return Err(PublishError::NoCopy);
    }
    let io = |e: std::io::Error| local(&e.to_string());
    let mut package = tempfile::tempfile_in(dest).map_err(io)?;
    wait(async {
        let link = Link::open(target, password).await?;
        link.fetch(id, &mut package).await
    })?;
    package.rewind().map_err(io)?;
    // Was der Server schickt, darf nur echte Dateien in `dest` anlegen.
    for entry in Archive::new(GzDecoder::new(package))
        .entries()
        .map_err(io)?
    {
        let mut entry = entry.map_err(io)?;
        let kind = entry.header().entry_type();
        if kind.is_file() || kind.is_dir() {
            entry.set_preserve_permissions(false);
            entry.unpack_in(dest).map_err(io)?;
        }
    }
    Ok(())
}

/// Kennzeichnet einen Auftrag, damit der Server ihn nach einer abgerissenen
/// Verbindung wiedererkennt.
fn job() -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_millis()).to_string()
}

/// Holt eine Kopie zurück. Der Server probiert sie erst aus und hebt den jetzigen
/// Stand auf. Läuft das Produkt damit nicht, gilt der wieder.
pub fn bring_back(target: &ServerTarget, password: &str, id: &str) -> Result<(), PublishError> {
    if !is_copy_id(id) {
        return Err(PublishError::NoCopy);
    }
    let args = [id, target.domain(), &job()];
    wait(insist(target, password, "restore", &args))
}

/// Dasselbe mit einer Kopie von diesem Rechner. `entries` enthält den Ordner `data`.
pub fn hand_back(
    target: &ServerTarget,
    password: &str,
    entries: &Path,
) -> Result<(), PublishError> {
    let id = wait(async {
        let link = Link::open(target, password).await?;
        link.accept(entries, None).await
    })?;
    bring_back(target, password, &id)
}

/// Packt den Ordner `data` in `folder`, ohne Verweise.
fn pack(folder: &Path) -> std::io::Result<Vec<u8>> {
    let mut archive = Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
    archive.follow_symlinks(false);
    let mut todo = vec![Path::new(DATA).to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(folder.join(&dir))? {
            let entry = entry?;
            let (path, kind) = (dir.join(entry.file_name()), entry.file_type()?);
            if kind.is_dir() {
                todo.push(path);
            } else if kind.is_file() {
                archive.append_file(&path, &mut File::open(entry.path())?)?;
            }
        }
    }
    archive.into_inner()?.finish()
}

impl Link<'_> {
    /// Überträgt eine Kopie vom Rechner und gibt ihre Kennung dort zurück. `release`
    /// fehlt, wenn das Produkt dort schon läuft.
    pub(super) async fn accept(
        &self,
        entries: &Path,
        release: Option<&str>,
    ) -> Result<String, PublishError> {
        let package = pack(entries).map_err(|e| local(&e.to_string()))?;
        let args = [release.unwrap_or_default()];
        let out = self.script("accept", &args, package, HAUL).await?;
        let id = out.trim();
        if !is_copy_id(id) {
            return Err(PublishError::OnServer(out));
        }
        Ok(id.to_string())
    }

    async fn fetch(&self, id: &str, into: &mut File) -> Result<(), PublishError> {
        if !is_copy_id(id) {
            return Err(PublishError::NoCopy);
        }
        let (command, input) = self.with_rights(&self.command("send", &[id]), Vec::new());
        let done = self
            .ssh
            .pour(&command, input, HAUL, &mut |data| into.write_all(data))
            .await?;
        match done.code {
            Some(0) => Ok(()),
            Some(code) => Err(self.failure(code, &done)),
            None => Err(PublishError::Lost),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verzeichnis_vom_server() {
        let list = read(
            r#"{"copies":[
              {"id":"001798700000000","at":1798700000,"kind":"before","bytes":9,"tables":{},"migrations":null,"damaged":true},
              {"id":"001798600000000","at":1798600000,"kind":"daily","bytes":7,"tables":{"entries":2,"users":1,"_migrations":3},"migrations":{"0001_accounts.sql":"x"}}
            ],"trouble":{"at":5,"text":"space"}}"#,
        )
        .unwrap();
        assert_eq!(list.copies[0].entries, None);
        assert_eq!(list.copies[1].entries, Some(2));
        assert_eq!(
            list.trouble.unwrap().text,
            "Auf dem Server ist zu wenig Platz für eine Kopie."
        );
        assert_eq!(
            reason("damaged: x: y"),
            "Die Datenbank ist beschädigt: x: y"
        );
        assert_eq!(reason("empty"), "In der Kopie ist nichts.");
        assert_eq!(reason("SQLITE_BUSY"), "SQLITE_BUSY");
        assert!(read("kaputt").is_err());
    }

    #[test]
    fn kopien_kennung_wird_vor_ssh_geprueft() {
        assert!(is_copy_id("001798700000000"));
        for bad in [
            "",
            "123",
            "0017987000000001",
            "00179870000000a",
            "../001798700000",
        ] {
            assert!(!is_copy_id(bad), "{bad}");
        }
        let target = ServerTarget {
            host: "127.0.0.1".into(),
            port: 22,
            user: "root".into(),
            url: "https://a.de".into(),
            fingerprint: "SHA256:x".into(),
            place: "dw-a_de".into(),
        };
        assert!(matches!(
            bring_back(&target, "", "../bad"),
            Err(PublishError::NoCopy)
        ));
        assert!(matches!(
            download(&target, "", "123", Path::new(".")),
            Err(PublishError::NoCopy)
        ));
    }
}
