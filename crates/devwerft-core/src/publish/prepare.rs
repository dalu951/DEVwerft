//! Aus einem gesicherten Stand werden fertige Dateien. Alles geschieht in einem
//! eigenen, vorübergehenden Ordner auf diesem Rechner.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::AtomicBool;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tempfile::TempDir;

use super::homescreen;
use super::host::PublishError;
use super::links::Scope;
use super::offline::{self, Offline};
use super::sharing::{self, Camera, Gaps, Picture, Preview};
use crate::care::{
    Bom, DirRunner, Licenses, LockedPackage, Shelves, bill_beside, check_licenses, git_command,
    license_texts, scan_packages, scan_secrets,
};
use crate::ecc::RunError;
use crate::journey::{has_dependencies, pack};
use crate::process::HeldOutput;
use crate::project::{Block, SERVER_FILES, package_slug};
use crate::stranger::{Report, Survey, master_key, survey, trial};
use crate::trial::{KEPT, Route, parse_kept, serve};

const MAX_FILES: usize = 10_000;
const MAX_BYTES: u64 = 500 * 1024 * 1024;
/// Größere Dateien sind Bilder, Filme oder Daten, kein lesbarer Text.
const MAX_TEXT: u64 = 5 * 1024 * 1024;
const MAX_OUTPUT: usize = 2000;
/// Lizenztexte der Pakete auf der fertigen Seite.
pub(super) const LICENSES: &str = "third-party-licenses.txt";

/// Wo gebräuchliche Werkzeuge die fertige Seite ablegen.
const BUILT: [&str; 8] = [
    "dist",
    "build",
    "out",
    "_site",
    "www",
    "dist/client",
    "build/client",
    "public",
];
/// Wo eine Seite ohne Bauschritt liegt.
const PLAIN: [&str; 8] = ["", "public", "dist", "site", "www", "web", "static", "src"];

/// Bausteine, die auf einen eigenen Server hinweisen.
const SERVER_PARTS: [&str; 17] = [
    "express",
    "fastify",
    "koa",
    "@hapi/hapi",
    "hono",
    "@nestjs/core",
    "socket.io",
    "next",
    "nuxt",
    "flask",
    "django",
    "fastapi",
    "axum",
    "actix-web",
    "rocket",
    "github.com/gin-gonic/gin",
    "github.com/labstack/echo",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteFile {
    /// Pfad mit `/`, ohne führenden Schrägstrich.
    pub path: String,
    pub sha1: String,
    pub size: u64,
}

/// Eine vorbereitete Seite. Der Ordner verschwindet mit ihr.
#[derive(Debug)]
pub struct Site {
    pub(super) _work: TempDir,
    pub(crate) root: PathBuf,
    /// Das Produkt hat einen eigenen Server (ADR-0064). Es geht nur als Paket
    /// für einen eigenen Rechner im Netz hinaus, nicht zu einem Seitenanbieter.
    pub server: bool,
    pub commit: String,
    pub files: Vec<SiteFile>,
    /// Ein Teil der Seite spricht mit einem Server, den es online nicht gibt.
    pub needs_server: bool,
    /// Lässt sich am Handy wie eine App ablegen (ADR-0109).
    pub app: bool,
    /// Öffnet sich nach dem ersten Besuch auch ohne Internet (ADR-0119). Fehlt mit
    /// eigenem Server oder eigenem Service Worker.
    pub offline: Option<Offline>,
    /// Weder Impressum noch Datenschutzhinweis gefunden.
    pub no_legal: bool,
    /// Was Fremde sehen könnten, gelesen aus demselben Stand (ADR-0053).
    pub survey: Survey,
    /// Lizenzen der verwendeten Pakete, nur als Hinweis (ADR-0131).
    pub licenses: Licenses,
    /// Was beim Teilen des Links erscheint (ADR-0158).
    pub preview: Preview,
    pub gaps: Gaps,
}

impl Site {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// Startet ein Produkt mit eigenem Server in dieser Kopie und probiert aus, was
    /// Fremde und ein zweites Konto erreichen.
    pub fn trial(&self, cancel: &AtomicBool) -> Option<Report> {
        self.server
            .then(|| trial(&self.root, &self.survey, cancel))?
    }

    /// Fassung und Prüfsumme des Schlüssels, mit dem DEVwerft Fehler abholt (ADR-0073).
    pub fn label(&self, key: impl FnOnce() -> Result<String, String>) -> Result<bool, String> {
        crate::uptime::label_package(&self.root, &self.commit, key)
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, PublishError> {
        fs::read(self.root.join(path)).map_err(|e| local(format!("{path}: {e}")))
    }

    /// Die Datei zu einer Adresse der Seite, nur wenn sie zum vorbereiteten Stand gehört.
    pub(crate) fn file(&self, address: &str) -> Option<PathBuf> {
        let shown = if self.server {
            self.root.join("public")
        } else {
            self.root.clone()
        };
        let file = serve::find(&shown, address)?;
        let path = file.strip_prefix(self.root.canonicalize().ok()?).ok()?;
        self.files
            .iter()
            .any(|f| Path::new(&f.path) == path)
            .then_some(file)
    }

    /// Titel der Startseite, woran sich die Seite später wiedererkennen lässt.
    pub fn title(&self) -> Option<String> {
        super::title(&self.start_page()?).map(str::to_string)
    }

    /// Der Text der Startseite. Mit eigenem Server liegt sie bei den Dateien für den Browser.
    pub(super) fn start_page(&self) -> Option<String> {
        self.read_text(self.index())
    }

    pub fn read_text(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.root.join(path)).ok()
    }
}

/// Warum es (noch) nicht online gehen kann.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum Obstacle {
    /// Es gibt keine Seite, etwa bei einem Programm für die Kommandozeile.
    NoPage,
    /// Das Produkt läuft nur mit einem eigenen Server.
    NeedsServer,
    /// Ein eigener Server ohne Anmeldung: Online käme jeder an die Daten.
    NeedsLogin,
    Build {
        output: String,
    },
    Secrets {
        files: Vec<String>,
    },
    TooBig,
}

fn local(text: impl Into<String>) -> PublishError {
    PublishError::Local(text.into())
}

pub(super) fn git(dir: &Path, args: &[&str]) -> Result<String, PublishError> {
    let out = git_command(dir, None)
        .args(args)
        .held_output()
        .map_err(|e| local(crate::toolbox::ToolboxError::not_started("git", &e)))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(local(String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Der Commit hinter einem Namen, falls es ihn gibt.
pub(super) fn commit_of(project: &Path, revision: &str) -> Option<String> {
    if revision.starts_with('-') {
        return None;
    }
    let name = format!("{revision}^{{commit}}");
    git(project, &["rev-parse", "--verify", "--quiet", &name]).ok()
}

/// Hat sich am Produkt seit `released` etwas geändert? Der Plan zählt nicht.
pub fn changed_since(project: &Path, released: &str, revision: &str) -> bool {
    let (Some(old), Some(new)) = (commit_of(project, released), commit_of(project, revision))
    else {
        return false;
    };
    old != new
        && git(
            project,
            &[
                "diff",
                "--quiet",
                &old,
                &new,
                "--",
                ":/",
                ":(top,exclude).devwerft",
            ],
        )
        .is_err()
}

/// Der gesicherte Stand als Wegwerfkopie: Ordner, Arbeitskopie und Commit.
pub(super) fn checkout(
    project: &Path,
    revision: &str,
) -> Result<(TempDir, PathBuf, String), PublishError> {
    let commit = commit_of(project, revision)
        .ok_or_else(|| local("Hier gibt es noch keinen gesicherten Stand zum Veröffentlichen."))?;
    let work = tempfile::Builder::new()
        .prefix("devwerft-online-")
        .tempdir()
        .map_err(|e| local(e.to_string()))?;
    let copy = work.path().join("stand");
    let source = git(project, &["rev-parse", "--show-toplevel"])?;
    git(
        work.path(),
        &[
            "clone",
            "--quiet",
            "--shared",
            "--no-checkout",
            "--",
            &source,
            "stand",
        ],
    )?;
    git(&copy, &["checkout", "--quiet", "--detach", &commit])?;
    Ok((work, copy, commit))
}

/// Stückliste des Stands `revision` (ADR-0092). Offene Änderungen bleiben außen
/// vor, sonst ließe sich später nicht sagen, wozu die Liste gehört.
pub fn bill_of_commit(
    project: &Path,
    revision: &str,
    made: DateTime<Utc>,
) -> Result<Bom, PublishError> {
    if commit_of(project, revision).is_none() {
        return Err(local(
            "Hier gibt es noch keinen gesicherten Stand für eine Stückliste.",
        ));
    }
    let (_work, copy, commit) = checkout(project, revision)?;
    let name = project.file_name().unwrap_or_default().to_string_lossy();
    Ok(bill_beside(&copy, project, &name, &commit, made))
}

/// Die Klickwege des Stands `revision` (ADR-0125), ohne lesbare Datei keine.
pub(super) fn routes_at(dir: &Path, revision: &str) -> Vec<Route> {
    git(dir, &["show", &format!("{revision}:{KEPT}")])
        .ok()
        .and_then(|text| parse_kept(&text).ok())
        .unwrap_or_default()
}

/// Die fremden Bausteine des Stands `revision`. `None`, wenn es ihn nicht mehr gibt.
pub(crate) fn packages_at(project: &Path, revision: &str) -> Option<Vec<LockedPackage>> {
    let (_work, copy, _) = checkout(project, revision).ok()?;
    Some(scan_packages(&copy).packages)
}

fn tracked(copy: &Path) -> Result<Vec<String>, PublishError> {
    let list = git(copy, &["ls-files", "-z"])?;
    Ok(list
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect())
}

/// Lesbare Texte aus `paths`. Verlinkungen könnten aus dem Projekt hinausführen.
pub(super) fn readable(dir: &Path, path: &str) -> Option<String> {
    let file = dir.join(path);
    fs::symlink_metadata(&file)
        .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_TEXT)
        .then(|| fs::read_to_string(&file).ok())?
}

/// Was der eigene Server nicht braucht.
pub(super) fn only_for_work(path: &str) -> bool {
    let top = path.split('/').next().unwrap_or_default();
    [
        ".devwerft",
        ".github",
        "test",
        "tests",
        "docs",
        "AGENTS.md",
        "CLAUDE.md",
        "GEMINI.md",
        ".gitignore",
    ]
    .contains(&top)
}

/// Ein Produkt mit eigenem Server geht als Quelltext hinaus, nicht als Seite.
fn prepare_server(
    slug: &str,
    (work, copy, commit): (TempDir, PathBuf, String),
    runner: &impl DirRunner,
    online: bool,
) -> Result<Result<Site, Obstacle>, PublishError> {
    let done = if has_build(&copy) {
        build(&copy, runner)
    } else {
        install(&copy, runner)
    };
    if let Err(output) = done {
        return Ok(Err(Obstacle::Build { output }));
    }
    let tracked = tracked(&copy)?;
    let names: Vec<&str> = tracked.iter().map(String::as_str).collect();
    let texts: Vec<(&str, String)> = names
        .iter()
        .filter_map(|path| Some((*path, readable(&copy, path)?)))
        .collect();
    let leaks: Vec<String> = texts
        .iter()
        .filter(|(path, text)| leaky(path, text))
        .map(|(path, _)| path.to_string())
        .collect();
    if !leaks.is_empty() {
        return Ok(Err(Obstacle::Secrets { files: leaks }));
    }
    let page: Vec<(&str, String)> = texts
        .into_iter()
        .filter(|(path, _)| path.starts_with("public/"))
        .collect();
    let survey = survey(&copy, &names, &page, true);
    if online && !survey.has_accounts() {
        return Ok(Err(Obstacle::NeedsLogin));
    }
    let mut paths: Vec<String> = Vec::new();
    for path in names.iter().filter(|p| !only_for_work(p)) {
        let name = path.rsplit('/').next().unwrap_or_default();
        let real = fs::symlink_metadata(copy.join(path)).is_ok_and(|m| m.is_file());
        if real && !private(name) {
            paths.push(path.to_string());
        }
    }
    paths.extend(add_server_files(&copy, slug)?);
    paths.extend(pack(&copy).map_err(|e| local(e.to_string()))?);
    let no_legal = !legal(&page);
    let inside: Vec<(&str, &str)> = page
        .iter()
        .filter_map(|(path, text)| Some((path.strip_prefix("public/")?, text.as_str())))
        .collect();
    let public: Vec<&str> = paths
        .iter()
        .filter_map(|p| p.strip_prefix("public/"))
        .collect();
    let gaps = Gaps {
        // Unbekannte Adressen beantwortet der Server des Produkts.
        no_not_found: false,
        ..sharing::gaps(&public, &inside, None, Scope::Files)
    };
    let (_, preview) = sharing::add(&copy.join("public"), slug, None)?;
    let (added, app) = homescreen::add(&copy.join("public"), &copy, slug)?;
    paths.extend(added.into_iter().map(|path| format!("public/{path}")));
    let files = digests(&copy, paths)?;
    if files.len() > MAX_FILES || files.iter().map(|f| f.size).sum::<u64>() > MAX_BYTES {
        return Ok(Err(Obstacle::TooBig));
    }
    let licenses = check_licenses(&copy, &Shelves::here());
    Ok(Ok(Site {
        _work: work,
        root: copy,
        server: true,
        commit,
        files,
        needs_server: false,
        app,
        offline: None,
        no_legal,
        survey,
        licenses,
        preview,
        gaps,
    }))
}

/// Stehen Impressum und Datenschutzhinweis irgendwo?
fn legal(texts: &[(&str, String)]) -> bool {
    let mentions = |pattern: &Regex| {
        texts
            .iter()
            .any(|(path, text)| pattern.is_match(path) || pattern.is_match(text))
    };
    mentions(&IMPRINT) && mentions(&PRIVACY)
}

pub(super) fn digests(root: &Path, paths: Vec<String>) -> Result<Vec<SiteFile>, PublishError> {
    paths
        .into_iter()
        .map(|path| {
            let failed = |e: std::io::Error| local(format!("{path}: {e}"));
            let file = root.join(&path);
            Ok(SiteFile {
                size: fs::metadata(&file).map_err(failed)?.len(),
                sha1: digest(&file).map_err(failed)?,
                path,
            })
        })
        .collect()
}

/// Kommen im Stand `revision` Fremde oder andere Konten an Daten? Nur für
/// Produkte aus einem Baustein, sonst `None`.
pub fn inspect_access(
    project: &Path,
    revision: &str,
    runner: &impl DirRunner,
    cancel: &AtomicBool,
) -> Option<Report> {
    Block::of(project)?;
    let (_work, copy, _) = checkout(project, revision).ok()?;
    install(&copy, runner).ok()?;
    let tracked = tracked(&copy).ok()?;
    let names: Vec<&str> = tracked.iter().map(String::as_str).collect();
    let page: Vec<(&str, String)> = names
        .iter()
        .filter(|path| path.starts_with("public/"))
        .filter_map(|path| Some((*path, readable(&copy, path)?)))
        .collect();
    trial(&copy, &survey(&copy, &names, &page, true), cancel)
}

/// Baut den Stand `revision` und prüft das Ergebnis. Offene Änderungen und
/// unversionierte Dateien bleiben außen vor.
pub fn prepare(
    project: &Path,
    revision: &str,
    runner: &impl DirRunner,
) -> Result<Result<Site, Obstacle>, PublishError> {
    prepare_for(project, revision, runner, true, None)
}

/// Wie [`prepare`], dazu ein Bild der Startseite für die Vorschau beim Teilen.
pub fn prepare_pictured(
    project: &Path,
    revision: &str,
    runner: &impl DirRunner,
    camera: &Camera<'_>,
) -> Result<Result<Site, Obstacle>, PublishError> {
    prepare_for(project, revision, runner, true, Some(camera))
}

/// Wie [`prepare`], aber nur für diesen Rechner: Ein Produkt mit Datenbank braucht
/// dann keine Anmeldung (ADR-0133). Das Ergebnis darf nie ins Internet.
pub fn prepare_local(
    project: &Path,
    revision: &str,
    runner: &impl DirRunner,
) -> Result<Result<Site, Obstacle>, PublishError> {
    prepare_for(project, revision, runner, false, None)
}

fn prepare_for(
    project: &Path,
    revision: &str,
    runner: &impl DirRunner,
    online: bool,
    camera: Option<&Camera<'_>>,
) -> Result<Result<Site, Obstacle>, PublishError> {
    let (work, copy, commit) = checkout(project, revision)?;
    if Block::of(&copy).is_some() {
        let folder = project.file_name().unwrap_or_default().to_string_lossy();
        return prepare_server(&package_slug(&folder), (work, copy, commit), runner, online);
    }

    let built = has_build(&copy);
    if built && let Err(output) = build(&copy, runner) {
        return Ok(Err(Obstacle::Build { output }));
    }
    let Some(folder) = find_page(&copy, built) else {
        return Ok(Err(if uses_server(&copy) {
            Obstacle::NeedsServer
        } else {
            Obstacle::NoPage
        }));
    };
    let root = if folder.is_empty() {
        copy.clone()
    } else {
        copy.join(&folder)
    };
    let mut paths = Vec::new();
    collect(&root, "", folder.is_empty(), &mut paths)?;
    if paths.len() > MAX_FILES || paths.iter().map(|(_, size)| size).sum::<u64>() > MAX_BYTES {
        return Ok(Err(Obstacle::TooBig));
    }
    paths.sort();

    let mut leaks = BTreeSet::new();
    let mut texts = Vec::new();
    for (path, size) in &paths {
        if *size <= MAX_TEXT
            && let Ok(text) = fs::read_to_string(root.join(path))
        {
            if leaky(path, &text) {
                leaks.insert(path.clone());
            }
            texts.push((path.as_str(), text));
        }
    }
    let tracked = tracked(&copy)?;
    let tracked: Vec<&str> = tracked.iter().map(String::as_str).collect();
    if built {
        // Im fertigen Paket stehen Zugangsdaten oft in einer einzigen langen
        // Zeile, im Quelltext sind sie zuverlässig zu finden.
        for path in &tracked {
            if readable(&copy, path).is_some_and(|text| leaky(path, &text)) {
                leaks.insert(path.to_string());
            }
        }
    }
    if !leaks.is_empty() {
        return Ok(Err(Obstacle::Secrets {
            files: leaks.into_iter().collect(),
        }));
    }

    let known: BTreeSet<&str> = paths.iter().map(|(path, _)| path.as_str()).collect();
    let needs_server = texts.iter().any(|(path, text)| {
        [".js", ".mjs", ".html"].iter().any(|e| path.ends_with(e)) && calls_server(text, &known)
    });
    let no_legal = !legal(&texts);
    let survey = survey(&copy, &tracked, &texts, needs_server);
    let habits = offline::habits(&texts);
    let drawn = camera.and_then(|camera| camera.take(&root));
    let gaps = {
        let paths: Vec<&str> = paths.iter().map(|(path, _)| path.as_str()).collect();
        let texts: Vec<(&str, &str)> = texts.iter().map(|(p, t)| (*p, t.as_str())).collect();
        let html = drawn.as_ref().map(|d| d.html.as_str());
        sharing::gaps(&paths, &texts, html, Scope::All)
    };
    drop(texts);

    let folder = project.file_name().unwrap_or_default().to_string_lossy();
    let (pictures, mut preview) = sharing::add(&root, &folder, drawn.as_ref())?;
    let (added, app) = homescreen::add(&root, &copy, &folder)?;
    if preview.picture == Picture::None && added.iter().any(|f| f == homescreen::LARGE.0) {
        preview.picture = Picture::Icon;
    }
    let mut paths: Vec<String> = paths.into_iter().map(|(path, _)| path).collect();
    paths.extend(pictures);
    paths.extend(added);
    // Ohne Bauschritt liegt nur Eigenes auf der Seite.
    let licenses = if built {
        paths.extend(add_licenses(&copy, &root)?);
        check_licenses(&copy, &Shelves::here())
    } else {
        Licenses::default()
    };
    paths.sort();
    let (files, offline) = offline::add(&root, paths, habits)?;
    Ok(Ok(Site {
        _work: work,
        root,
        server: false,
        commit,
        files,
        needs_server,
        app,
        offline,
        no_legal,
        survey,
        licenses,
        preview,
        gaps,
    }))
}

/// Legt die Lizenztexte der Pakete zur gebauten Seite: Lizenzen wie MIT verlangen
/// das, sobald man etwas weitergibt (ADR-0131). Eine eigene Datei gilt.
fn add_licenses(copy: &Path, root: &Path) -> Result<Option<String>, PublishError> {
    let file = root.join(LICENSES);
    if fs::symlink_metadata(&file).is_ok() {
        return Ok(None);
    }
    let texts = license_texts(copy, &Shelves::here());
    if texts.found() == 0 {
        return Ok(None);
    }
    fs::write(&file, texts.text()).map_err(|e| local(format!("{LICENSES}: {e}")))?;
    Ok(Some(LICENSES.into()))
}

/// Zugangsdaten, auch ein Schlüssel, der alle Regeln einer Datenbank umgeht.
fn leaky(path: &str, text: &str) -> bool {
    master_key(text) || !scan_secrets(path, text).is_empty()
}

static CALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\b(?:fetch|EventSource|axios(?:\.\w+)?)\(\s*["'`]/([^"'`$?#]*)"#)
        .expect("gültiges Muster")
});
static IMPRINT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)impressum|imprint|legal[ -]notice").expect("Muster"));
static PRIVACY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)datenschutz|privacy").expect("Muster"));

/// Ruft die Seite eine Adresse auf, hinter der keine ihrer Dateien liegt?
fn calls_server(text: &str, known: &BTreeSet<&str>) -> bool {
    CALL.captures_iter(text).any(|c| {
        let path = c[1].trim_end_matches('/');
        // Zweiter Schrägstrich: fremde Adresse. Mit Endung: eine Datei.
        !path.is_empty()
            && !path.starts_with('/')
            && !path.rsplit('/').next().unwrap_or_default().contains('.')
            && !known.contains(path)
            && !known.contains(format!("{path}/index.html").as_str())
    })
}

fn manifest(dir: &Path) -> serde_json::Value {
    fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn has_build(dir: &Path) -> bool {
    manifest(dir)["scripts"]["build"].is_string()
}

fn uses_server(dir: &Path) -> bool {
    let json = manifest(dir);
    let node = SERVER_PARTS
        .iter()
        .any(|part| json["dependencies"].get(part).is_some());
    let other = ["requirements.txt", "pyproject.toml", "Cargo.toml", "go.mod"]
        .iter()
        .filter_map(|file| fs::read_to_string(dir.join(file)).ok())
        .any(|text| {
            let text = text.to_lowercase();
            text.split(|c: char| !(c.is_alphanumeric() || "-_./".contains(c)))
                .any(|word| SERVER_PARTS.contains(&word))
        });
    node || other
}

/// Läuft das Produkt ganz im Browser, soweit sich das ohne Bauen sagen lässt?
pub(crate) fn only_a_page(project: &Path) -> bool {
    Block::of(project).is_none()
        && !uses_server(project)
        && (page_folder(project).is_some() || project.join("index.html").is_file())
}

/// Führt das Paketwerkzeug des Projekts aus.
fn package_tool(
    dir: &Path,
    runner: &impl DirRunner,
    tool: &str,
    args: &[&str],
) -> Result<(), String> {
    match runner.run_in(dir, tool, args) {
        Ok(out) if out.success => Ok(()),
        Ok(out) => Err(tail(&format!("{}\n{}", out.stdout, out.stderr))),
        Err(RunError::NotFound(tool)) => Err(format!("{tool} ist nicht installiert.")),
        Err(RunError::Io(err) | RunError::TimedOut(err)) => Err(err),
    }
}

fn install_command(dir: &Path) -> (&'static str, &'static [&'static str]) {
    let has = |file: &str| dir.join(file).is_file();
    if has("pnpm-lock.yaml") {
        ("pnpm", &["install", "--frozen-lockfile"])
    } else if has("yarn.lock") {
        ("yarn", &["install"])
    } else if has("package-lock.json") {
        ("npm", &["ci"])
    } else {
        ("npm", &["install"])
    }
}

fn install(dir: &Path, runner: &impl DirRunner) -> Result<(), String> {
    if !has_dependencies(dir) {
        return Ok(());
    }
    let (tool, args) = install_command(dir);
    package_tool(dir, runner, tool, args)
}

fn build(dir: &Path, runner: &impl DirRunner) -> Result<(), String> {
    install(dir, runner)?;
    package_tool(dir, runner, install_command(dir).0, &["run", "build"])
}

/// Das Ende einer Ausgabe, dort steht der Fehler.
pub(super) fn tail(text: &str) -> String {
    let text = text.trim();
    let skip = text.chars().count().saturating_sub(MAX_OUTPUT);
    text.chars().skip(skip).collect()
}

static RAW_SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)src\s*=\s*["'][^"']+\.(?:tsx?|jsx|vue|svelte)["']|%PUBLIC_URL%"#)
        .expect("gültiges Muster")
});

/// Sucht den Ordner mit der fertigen Startseite.
fn find_page(root: &Path, built: bool) -> Option<String> {
    let ready = |folder: &str| {
        let dir = root.join(folder);
        // Ein verlinkter Ordner könnte aus dem Projekt hinausführen.
        let real = folder.is_empty()
            || folder
                .split('/')
                .scan(root.to_path_buf(), |dir, part| {
                    dir.push(part);
                    Some(dir.clone())
                })
                .all(|dir| fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()));
        let page = dir.join("index.html");
        real && fs::symlink_metadata(&page).is_ok_and(|m| m.is_file())
            && fs::read_to_string(page).is_ok_and(|html| !RAW_SOURCE.is_match(&html))
    };
    let mut candidates: Vec<String> = Vec::new();
    if built {
        candidates.extend(BUILT.map(String::from));
        // Angular legt die Seite unter `dist/<name>/browser` ab.
        let nested = fs::read_dir(root.join("dist"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .flat_map(|name| [format!("dist/{name}/browser"), format!("dist/{name}")]);
        candidates.extend(nested);
    }
    candidates.extend(PLAIN.map(String::from));
    candidates.into_iter().find(|folder| ready(folder))
}

/// Der Ordner mit der fertigen Startseite, so wie er gerade im Projekt liegt.
pub(crate) fn page_folder(project: &Path) -> Option<PathBuf> {
    find_page(project, has_build(project)).map(|folder| match folder.as_str() {
        "" => project.to_path_buf(),
        folder => project.join(folder),
    })
}

/// Dateien, die zum Projekt gehören, aber nicht zur Seite.
fn belongs_to_project(name: &str, folder: bool) -> bool {
    if folder {
        return [
            "node_modules",
            "test",
            "tests",
            "__tests__",
            "e2e",
            "coverage",
            "supabase",
        ]
        .contains(&name);
    }
    let lower = name.to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or_default();
    let shouting = lower.ends_with(".md") && !stem.chars().any(char::is_lowercase);
    shouting
        || [
            "package.json",
            "package-lock.json",
            "pnpm-lock.yaml",
            "yarn.lock",
            "dockerfile",
            "makefile",
            "justfile",
            "taskfile.yml",
        ]
        .contains(&lower.as_str())
        || lower.starts_with("tsconfig")
        || [".test.", ".spec.", ".config."]
            .iter()
            .any(|p| lower.contains(p))
        || [".py", ".sh", ".sql", ".toml", ".lock"]
            .iter()
            .any(|e| lower.ends_with(e))
}

/// Was nie auf eine öffentliche Seite gehört, auch nicht aus einem Bauordner.
fn private(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".sqlite", ".sqlite3", ".db", ".pem", ".key", ".p12", ".pfx"]
        .iter()
        .any(|e| lower.ends_with(e))
}

fn collect(
    dir: &Path,
    prefix: &str,
    whole_project: bool,
    out: &mut Vec<(String, u64)>,
) -> Result<(), PublishError> {
    let entries = fs::read_dir(dir).map_err(|e| local(e.to_string()))?;
    for entry in entries {
        let entry = entry.map_err(|e| local(e.to_string()))?;
        let name = entry.file_name().into_string().map_err(|name| {
            local(format!(
                "Dieser Dateiname funktioniert online nicht: {}",
                name.to_string_lossy()
            ))
        })?;
        // `metadata` eines Verzeichniseintrags folgt Verlinkungen nicht.
        let meta = entry.metadata().map_err(|e| local(e.to_string()))?;
        let path = format!("{prefix}{name}");
        if (name.starts_with('.') && path != ".well-known")
            || private(&name)
            || (whole_project && belongs_to_project(&name, meta.is_dir()))
        {
            continue;
        }
        if meta.is_dir() {
            collect(&entry.path(), &format!("{path}/"), whole_project, out)?;
        } else if meta.is_file() {
            if name.contains(['#', '?', '\\']) || name.chars().any(char::is_control) {
                return Err(local(format!(
                    "Dieser Dateiname funktioniert online nicht: {path}"
                )));
            }
            out.push((path, meta.len()));
        }
        if out.len() > MAX_FILES {
            return Ok(());
        }
    }
    Ok(())
}

fn digest(file: &Path) -> std::io::Result<String> {
    let mut reader = fs::File::open(file)?;
    let mut hash = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Legt die fertigen Dateien in einen neuen Unterordner von `into`, für alle,
/// die sie selbst hochladen. Vorhandenes bleibt unberührt.
pub fn export(site: &Site, into: &Path, name: &str) -> Result<PathBuf, PublishError> {
    let target = (1..1000)
        .map(|n| {
            into.join(if n == 1 {
                name.to_string()
            } else {
                format!("{name}-{n}")
            })
        })
        .find(|dir| !dir.exists())
        .ok_or_else(|| local("In diesem Ordner ist kein Platz mehr."))?;
    for file in &site.files {
        let to = target.join(&file.path);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(|e| local(e.to_string()))?;
        }
        fs::copy(site.root.join(&file.path), to).map_err(|e| local(e.to_string()))?;
    }
    Ok(target)
}

fn add_server_files(copy: &Path, slug: &str) -> Result<Vec<String>, PublishError> {
    let mut added = Vec::new();
    for (path, text) in SERVER_FILES {
        let file = copy.join(path);
        if fs::symlink_metadata(&file).is_err() {
            fs::write(&file, text.replace("{{slug}}", slug)).map_err(|e| local(e.to_string()))?;
            added.push(path.to_string());
        }
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legt_server_dateien_nur_an_wenn_sie_fehlen() {
        let dir = tempfile::tempdir().unwrap();
        let first = add_server_files(dir.path(), "beispiel").unwrap();
        assert_eq!(first.len(), SERVER_FILES.len());
        let second = add_server_files(dir.path(), "beispiel").unwrap();
        assert!(second.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn toter_verweis_bei_server_dateien_wird_nicht_beschrieben() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let target = elsewhere.path().join("ziel");
        let name = SERVER_FILES[0].0;
        let link = dir.path().join(name);
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let added = add_server_files(dir.path(), "beispiel").unwrap();
        assert!(!added.iter().any(|p| p == name));
        assert!(!target.exists());
    }
}
