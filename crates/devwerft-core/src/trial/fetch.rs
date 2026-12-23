//! Lädt auf Wunsch einen kleinen Browser ohne Fenster nach: „Chrome for
//! Testing“ von Google, die Ausgabe, die es genau für diesen Zweck gibt. Er
//! liegt im Datenordner der App und ist nach dem Löschen spurlos weg.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

const VERSIONS: &str = "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";
/// Nur von hier wird geladen, egal was in der Liste steht.
const HOST: &str = "https://storage.googleapis.com/chrome-for-testing-public/";
const PRODUCT: &str = "chrome-headless-shell";
const FOLDER: &str = "aktuell";
const MAX_ZIP: u64 = 400 * 1024 * 1024;
const MAX_LIST: u64 = 5 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("Für diesen Rechner gibt es keinen passenden Browser zum Nachladen.")]
    Unsupported,
    #[error("Der Browser ließ sich nicht laden: {0}")]
    Download(String),
    #[error("Der Browser ließ sich nicht ablegen: {0}")]
    Store(#[from] io::Error),
}

/// Woher geladen wird. Austauschbar für Tests ohne Netz.
pub trait Source {
    /// Schreibt den Inhalt einer Adresse nach `to`, höchstens `max` Byte.
    fn load(&self, url: &str, max: u64, to: &mut dyn io::Write) -> Result<(), String>;
}

pub struct WebSource;

impl Source for WebSource {
    fn load(&self, url: &str, max: u64, to: &mut dyn io::Write) -> Result<(), String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_connect(Some(Duration::from_secs(30)))
            .timeout_global(Some(Duration::from_secs(30 * 60)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        let mut answer = agent.get(url).call().map_err(|e| e.to_string())?;
        let mut body = answer.body_mut().with_config().limit(max).reader();
        io::copy(&mut body, to).map(drop).map_err(|e| e.to_string())
    }
}

fn platform() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux64",
        ("linux", "aarch64") => "linux-arm64",
        ("macos", "x86_64") => "mac-x64",
        ("macos", "aarch64") => "mac-arm64",
        ("windows", "x86_64" | "aarch64") => "win64",
        ("windows", "x86") => "win32",
        _ => return None,
    })
}

fn program(dir: &Path, platform: &str) -> PathBuf {
    let name = if cfg!(windows) {
        format!("{PRODUCT}.exe")
    } else {
        PRODUCT.to_string()
    };
    dir.join(format!("{PRODUCT}-{platform}")).join(name)
}

/// Der schon geladene Browser in `own`.
pub(super) fn fetched(own: &Path) -> Option<PathBuf> {
    Some(program(&own.join(FOLDER), platform()?)).filter(|p| p.is_file())
}

/// Lädt den Browser nach `own` und gibt sein Programm zurück. Ein älterer
/// wird erst ersetzt, wenn der neue vollständig da ist.
pub fn fetch(own: &Path, source: &dyn Source) -> Result<PathBuf, FetchError> {
    let platform = platform().ok_or(FetchError::Unsupported)?;
    let mut list = Vec::new();
    source
        .load(VERSIONS, MAX_LIST, &mut list)
        .map_err(FetchError::Download)?;
    let list: Value =
        serde_json::from_slice(&list).map_err(|e| FetchError::Download(e.to_string()))?;
    let url = list["channels"]["Stable"]["downloads"][PRODUCT]
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| d["platform"] == platform)
        .and_then(|d| d["url"].as_str())
        .ok_or(FetchError::Unsupported)?;
    if !url.starts_with(HOST) {
        return Err(FetchError::Download(format!("unerwartete Adresse {url}")));
    }

    fs::create_dir_all(own)?;
    let work = tempfile::Builder::new().prefix("neu-").tempdir_in(own)?;
    let mut zip = tempfile::tempfile_in(work.path())?;
    source
        .load(url, MAX_ZIP, &mut zip)
        .map_err(FetchError::Download)?;
    let unpacked = work.path().join("inhalt");
    unpack(zip, &unpacked).map_err(FetchError::Download)?;
    if !program(&unpacked, platform).is_file() {
        return Err(FetchError::Download("das Paket ist unvollständig".into()));
    }
    let target = own.join(FOLDER);
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    fs::rename(&unpacked, &target)?;
    Ok(program(&target, platform))
}

/// `extract` lehnt Pfade ab, die aus dem Ordner hinausführen.
fn unpack(zip: File, into: &Path) -> Result<(), String> {
    fs::create_dir_all(into).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(zip)
        .and_then(|mut archive| archive.extract(into))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    struct Shelf {
        url: String,
        zip: Vec<u8>,
    }

    impl Source for Shelf {
        fn load(&self, url: &str, _: u64, to: &mut dyn Write) -> Result<(), String> {
            let body = if url == VERSIONS {
                serde_json::json!({"channels":{"Stable":{"downloads":{PRODUCT:[
                    {"platform":"amiga","url":"https://example.org/x"},
                    {"platform":platform().unwrap(),"url":self.url}]}}}})
                .to_string()
                .into_bytes()
            } else if url == self.url {
                self.zip.clone()
            } else {
                return Err("404".into());
            };
            to.write_all(&body).map_err(|e| e.to_string())
        }
    }

    fn archive(name: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
        zip.start_file(name, options).unwrap();
        zip.write_all(b"browser").unwrap();
        zip.finish().unwrap().into_inner()
    }

    fn inside() -> String {
        let path = program(Path::new(""), platform().unwrap());
        path.to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn laedt_packt_aus_und_ersetzt_den_alten() {
        let own = tempfile::tempdir().unwrap();
        let shelf = Shelf {
            url: format!("{HOST}1/x.zip"),
            zip: archive(&inside()),
        };
        assert!(fetched(own.path()).is_none());
        let first = fetch(own.path(), &shelf).unwrap();
        fs::write(&first, "alt").unwrap();
        assert_eq!(fetch(own.path(), &shelf).unwrap(), first);
        assert_eq!(fs::read_to_string(&first).unwrap(), "browser");
        assert_eq!(fetched(own.path()), Some(first.clone()));
        assert_eq!(fs::read_dir(own.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_ne!(first.metadata().unwrap().permissions().mode() & 0o111, 0);
        }
    }

    #[test]
    fn fremde_adressen_und_kaputte_pakete_aendern_nichts() {
        let own = tempfile::tempdir().unwrap();
        let try_with = |url: String, zip: Vec<u8>| fetch(own.path(), &Shelf { url, zip });
        let elsewhere = try_with("https://example.org/x.zip".into(), archive(&inside()));
        assert!(elsewhere.unwrap_err().to_string().contains("unerwartete"));
        let url = format!("{HOST}1/x.zip");
        assert!(try_with(url.clone(), b"kein zip".to_vec()).is_err());
        assert!(try_with(url.clone(), archive("anderes")).is_err());
        let outside = own.path().parent().unwrap().join("entwischt");
        assert!(try_with(url, archive("../../../entwischt")).is_err());
        assert!(!outside.exists());
        assert!(fetched(own.path()).is_none());
    }
}
