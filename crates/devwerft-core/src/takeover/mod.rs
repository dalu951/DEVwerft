//! Angefangenes aus Baukästen übernehmen (ADR-0127): Ordner, ZIP oder
//! Git-Adresse werden zu einer eigenen Kopie. Das Original wird nur gelesen,
//! und die Kopie kennt keinen Weg zurück dorthin. [`survey`] sagt danach, was
//! es ist, was beim fremden Dienst bleibt und welche Angaben fehlen.

mod survey;
mod unpack;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::care::{GitAuth, git_command, scan_secrets};
use crate::git::{Repo, clone_repo};
use crate::journey::{commit_all, exclude, prepare};
use crate::project::{CreateError, validate_name};
pub use survey::{Builder, Found, Tie, survey};
pub use unpack::Limits;

/// Merkt sich im Git-Ordner der Kopie, dass sie übernommen ist. Dort gehört es
/// nicht zum Projekt und geht mit keinem Commit mit.
const MARK: &str = "devwerft-uebernommen.json";
/// Echte Angaben bleiben auf diesem Rechner, Beispiele gehören zum Projekt.
const SETTINGS: [&str; 5] = [
    ".env",
    ".env.*",
    "!.env.example",
    "!.env.sample",
    "!.env.template",
];

#[derive(Debug, Error)]
pub enum TakeoverError {
    #[error(transparent)]
    Name(#[from] CreateError),
    #[error("Diesen Ordner gibt es nicht: {0}")]
    NoFolder(String),
    #[error("Diese Datei gibt es nicht: {0}")]
    NoFile(String),
    #[error(
        "Die Kopie läge mitten im Original. Wähle unter „Weitere Einstellungen“ einen anderen Speicherort."
    )]
    Inside,
    #[error("Darin liegt kein Projekt.")]
    Empty,
    #[error(
        "Das ist zu groß zum Übernehmen. Lade den Quelltext ohne eigene Bilder und Videos herunter oder nimm die Git-Adresse."
    )]
    TooBig,
    #[error("Die ZIP-Datei ist beschädigt oder keine ZIP-Datei. Lade sie noch einmal herunter.")]
    BrokenZip,
    #[error(
        "Die ZIP-Datei ist mit einem Passwort geschützt. Entpacke sie selbst und wähle den Ordner."
    )]
    Locked,
    #[error(
        "Die ZIP-Datei will Dateien außerhalb ihres Ordners ablegen: {0}. Übernommen wurde nichts."
    )]
    Escapes(String),
    #[error(
        "Das ist die Seite des Baukastens, nicht der Quelltext. Lade dort den Quelltext als ZIP herunter oder verbinde ihn mit GitHub und nimm die Adresse von dort."
    )]
    BuilderPage,
    #[error(
        "Im Quelltext stehen Zugangsdaten: {0}. Bitte den Baukasten, sie in die Datei .env zu verschieben, und hole das Projekt dann noch einmal."
    )]
    Secrets(String),
    #[error("Das Projekt ließ sich nicht übernehmen: {0}")]
    Io(String),
    #[error("Das Repository ließ sich nicht holen: {0}")]
    Git(String),
}

impl From<std::io::Error> for TakeoverError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

/// Woher das Angefangene kommt.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "from", rename_all = "kebab-case")]
pub enum Source {
    Folder { path: PathBuf },
    Zip { path: PathBuf },
    Git { url: String },
}

/// Legt unter `parent/name` eine eigene Kopie an. Misslingt etwas, bleibt
/// davon nichts übrig.
pub fn bring(
    source: &Source,
    parent: &Path,
    name: &str,
    auth: Option<&GitAuth>,
) -> Result<PathBuf, TakeoverError> {
    bring_within(source, parent, name, auth, Limits::default())
}

/// Wie [`bring`] mit eigenen Grenzen.
pub fn bring_within(
    source: &Source,
    parent: &Path,
    name: &str,
    auth: Option<&GitAuth>,
    limits: Limits,
) -> Result<PathBuf, TakeoverError> {
    let name = validate_name(name)?;
    if !parent.is_dir() {
        return Err(CreateError::MissingParent(parent.display().to_string()).into());
    }
    let target = parent.join(&name);
    if target.exists() {
        return Err(CreateError::AlreadyExists(target.display().to_string()).into());
    }
    let cloned = matches!(source, Source::Git { .. });
    let work = || {
        match source {
            Source::Git { url } => fetch(url, &target, auth)?,
            Source::Folder { path } => {
                if !path.is_dir() {
                    return Err(TakeoverError::NoFolder(path.display().to_string()));
                }
                let whole = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
                if whole(parent).starts_with(whole(path)) {
                    return Err(TakeoverError::Inside);
                }
                land(parent, &target, |to| unpack::copy(path, to, limits))?;
            }
            Source::Zip { path } => {
                if !path.is_file() {
                    return Err(TakeoverError::NoFile(path.display().to_string()));
                }
                land(parent, &target, |to| unpack::unzip(path, to, limits))?;
            }
        }
        settle_in(&target, cloned)
    };
    if let Err(err) = work() {
        // Nur der eben angelegte Ordner wird entfernt.
        let _ = fs::remove_dir_all(&target);
        return Err(err);
    }
    Ok(target)
}

/// Füllt erst einen Ordner daneben und schiebt ihn dann an seinen Platz. Viele
/// Downloads stecken das Projekt noch einmal in einen Ordner.
fn land(
    parent: &Path,
    target: &Path,
    fill: impl FnOnce(&Path) -> Result<(), TakeoverError>,
) -> Result<(), TakeoverError> {
    let draft = tempfile::Builder::new()
        .prefix(".devwerft-uebernahme-")
        .tempdir_in(parent)?;
    let mut root = draft.path().join("projekt");
    fs::create_dir(&root)?;
    fill(&root)?;
    loop {
        let mut entries = fs::read_dir(&root)?.collect::<Result<Vec<_>, _>>()?;
        match (entries.pop(), entries.is_empty()) {
            (None, _) => return Err(TakeoverError::Empty),
            (Some(only), true) if only.file_type()?.is_dir() => root = only.path(),
            _ => break,
        }
    }
    fs::rename(root, target)?;
    Ok(())
}

fn fetch(url: &str, target: &Path, auth: Option<&GitAuth>) -> Result<(), TakeoverError> {
    let url = url.trim();
    if is_builder_page(url) {
        return Err(TakeoverError::BuilderPage);
    }
    clone_repo(url, target, auth).map_err(|e| TakeoverError::Git(e.to_string()))?;
    detach(target)
}

/// Ohne Adresse des Originals kann nichts dorthin zurückgelangen. Lovable
/// etwa gleicht jeden Push sofort mit dem laufenden Produkt ab.
fn detach(target: &Path) -> Result<(), TakeoverError> {
    let git = |e: crate::git::GitError| TakeoverError::Git(e.to_string());
    let repo = Repo::open(target).map_err(git)?;
    for remote in repo.remotes().map_err(git)? {
        repo.remove_remote(&remote.name).map_err(git)?;
    }
    if repo.log(1).map_err(git)?.is_empty() {
        return Err(TakeoverError::Empty);
    }
    Ok(())
}

/// Die Adresse aus der Adresszeile des Baukastens statt der von Git.
fn is_builder_page(url: &str) -> bool {
    let host = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    [
        "lovable.dev",
        "lovable.app",
        "bolt.new",
        "bolt.host",
        "base44.com",
        "base44.app",
        "studio.firebase.google.com",
        "idx.google.com",
    ]
    .iter()
    .any(|page| host == *page || host.ends_with(&format!(".{page}")))
}

fn settle_in(root: &Path, cloned: bool) -> Result<(), TakeoverError> {
    let io = TakeoverError::Io;
    // npm genügt überall. Mit dieser Sperrdatei verlangte der Start nach Bun.
    for lock in ["bun.lock", "bun.lockb"] {
        match fs::remove_file(root.join(lock)) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
    }
    let files = survey::texts(root);
    for file in &files {
        mark_public_keys(&root.join(&file.path), &file.text)?;
    }
    // Was mit Git kommt, steht dort schon im Verlauf. Die Endkontrolle meldet
    // es und nimmt es heraus.
    if !cloned {
        guard(&survey::texts(root))?;
        Repo::init(root).map_err(|e| io(e.to_string()))?;
    }
    exclude(root, &SETTINGS.map(String::from)).map_err(|t| io(t.to_string()))?;
    let marker = git_folder(root)?.join(MARK);
    let builder = survey(root).builder;
    let text = serde_json::to_string(&Mark { builder }).map_err(|e| io(e.to_string()))?;
    crate::storage::write_atomic(&marker, text.as_bytes())?;
    prepare(root).map_err(io)?;
    let repo = Repo::open(root).map_err(|e| io(e.to_string()))?;
    if cloned {
        forget_settings(&repo, root)?;
    }
    commit_all(&repo, "chore: Projekt übernommen").map_err(|t| io(t.to_string()))?;
    Ok(())
}

/// Nimmt mitgesicherte Einstellungen aus Git. Die Dateien bleiben liegen.
fn forget_settings(repo: &Repo, root: &Path) -> Result<(), TakeoverError> {
    let git = |e: crate::git::GitError| TakeoverError::Git(e.to_string());
    let tracked = repo.tracked_files().map_err(git)?;
    let settings: Vec<String> = tracked.into_iter().filter(|f| is_settings(f)).collect();
    if settings.is_empty() {
        return Ok(());
    }
    let out = git_command(root, None)
        .args(["rm", "--cached", "--quiet", "--"])
        .args(settings)
        .output()?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(TakeoverError::Git(text));
    }
    repo.commit("chore: Einstellungen nur noch auf diesem Rechner")
        .map_err(git)?;
    Ok(())
}

/// `.env` und Verwandte, aber keine Beispiele.
fn is_settings(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    (name == ".env" || name.starts_with(".env."))
        && ![".example", ".sample", ".template"]
            .iter()
            .any(|end| name.ends_with(end))
}

/// Die Web-Angaben von Firebase stehen in jeder ausgelieferten Seite und sind
/// kein Geheimnis, sehen aber aus wie eines.
fn mark_public_keys(file: &Path, text: &str) -> Result<(), TakeoverError> {
    let script = file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e, "js" | "jsx" | "mjs" | "ts" | "tsx"));
    if !script || !text.contains("authDomain") || !text.contains("projectId") {
        return Ok(());
    }
    let marked: String = text
        .split_inclusive('\n')
        .map(|line| {
            let end = line.trim_end_matches(['\r', '\n']);
            let public = end.contains("apiKey") && end.contains("AIza") && !end.contains("//");
            // Nur Zeilen, nach denen nichts mehr folgt, was der Kommentar verschluckte.
            if public && end.trim_end().ends_with([',', '"', '\'']) {
                format!(
                    "{end} // öffentliche Angabe, devwerft:ignore{}",
                    &line[end.len()..]
                )
            } else {
                line.to_string()
            }
        })
        .collect();
    if marked != text {
        crate::storage::write_atomic(file, marked.as_bytes())?;
    }
    Ok(())
}

fn guard(files: &[survey::Text]) -> Result<(), TakeoverError> {
    let mut found: Vec<&str> = files
        .iter()
        .filter(|f| !is_settings(&f.path) && !scan_secrets(&f.path, &f.text).is_empty())
        .map(|f| f.path.as_str())
        .collect();
    found.truncate(5);
    if found.is_empty() {
        Ok(())
    } else {
        Err(TakeoverError::Secrets(found.join(", ")))
    }
}

#[derive(Serialize, Deserialize)]
struct Mark {
    builder: Option<Builder>,
}

fn git_folder(root: &Path) -> Result<PathBuf, TakeoverError> {
    let out = git_command(root, None)
        .args(["rev-parse", "--git-common-dir"])
        .output()?;
    if !out.status.success() {
        return Err(TakeoverError::Io(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(root.join(String::from_utf8_lossy(&out.stdout).trim()))
}

/// Was von einem übernommenen Projekt zu wissen ist, frisch nachgesehen.
/// `None`, wenn es hier entstanden ist.
pub fn taken(root: &Path) -> Option<Found> {
    let text = fs::read_to_string(git_folder(root).ok()?.join(MARK)).ok()?;
    let mark: Mark = serde_json::from_str(&text).ok()?;
    let mut found = survey(root);
    // Umbauten können die Spuren des Baukastens verwischen.
    found.builder = mark.builder.or(found.builder);
    Some(found)
}

/// Merkt für eine Kopie, dass schon das Original übernommen war. Sonst gälten für
/// sie die Regeln für selbst Gebautes, auch beim Ausprobieren.
pub(crate) fn pass_on(from: &Path, to: &Path) -> Result<(), TakeoverError> {
    let mark = match fs::read(git_folder(from)?.join(MARK)) {
        Ok(mark) => mark,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    exclude(to, &SETTINGS.map(String::from)).map_err(|t| TakeoverError::Io(t.to_string()))?;
    crate::storage::write_atomic(&git_folder(to)?.join(MARK), &mark)?;
    Ok(())
}

/// Einstellungen im Wurzelordner, die nur auf diesem Rechner liegen.
pub(crate) fn settings(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| is_settings(n))
        .collect();
    names.sort();
    names
}

/// Ist das Projekt übernommen? Billiger als [`taken`].
pub(crate) fn is_taken(root: &Path) -> bool {
    git_folder(root).is_ok_and(|dir| dir.join(MARK).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_seiten_der_baukaesten() {
        for page in [
            "https://lovable.dev/projects/abc",
            "https://mein-buch.lovable.app",
            "bolt.new/~/sb1-x",
            "https://app.base44.com/apps/1",
            "https://studio.firebase.google.com/studio-1",
        ] {
            assert!(is_builder_page(page), "{page}");
        }
        assert!(!is_builder_page("https://github.com/mia/lovable.dev"));
        assert!(!is_builder_page("https://notlovable.dev/x.git"));
    }

    #[test]
    fn beispiele_sind_keine_einstellungen() {
        assert!(is_settings(".env") && is_settings("web/.env.local"));
        assert!(!is_settings(".env.example") && !is_settings("src/env.ts"));
    }

    #[test]
    fn eine_geklonte_kopie_kennt_das_original_nicht_mehr() {
        let dir = tempfile::tempdir().unwrap();
        let origin = dir.path().join("original");
        fs::create_dir(&origin).unwrap();
        fs::write(origin.join("package.json"), "{}").unwrap();
        fs::write(origin.join(".env"), "VITE_SUPABASE_URL=https://x\n").unwrap();
        prepare(&origin).unwrap();
        let before = Repo::open(&origin).unwrap().log(9).unwrap().len();
        let url = format!(
            "file://{}{}",
            if cfg!(windows) { "/" } else { "" },
            origin.to_string_lossy().replace('\\', "/")
        );
        let copy = dir.path().join("kopie");
        crate::git::clone_local_for_test(&url, &copy).unwrap();
        detach(&copy).unwrap();
        settle_in(&copy, true).unwrap();
        let repo = Repo::open(&copy).unwrap();
        assert!(repo.remotes().unwrap().is_empty());
        assert!(!repo.tracked_files().unwrap().contains(&".env".into()));
        assert!(copy.join(".env").is_file());
        assert!(repo.status().unwrap().is_empty());
        // Der Verlauf bleibt, das Original auch.
        assert!(repo.log(9).unwrap().len() > before);
        let origin = Repo::open(&origin).unwrap();
        assert_eq!(origin.log(9).unwrap().len(), before);
        assert!(origin.tracked_files().unwrap().contains(&".env".into()));
        assert_eq!(settings(&copy), [".env"]);
    }
}
