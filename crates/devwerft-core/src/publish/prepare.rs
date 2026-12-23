//! Aus einem gesicherten Stand werden fertige Dateien. Alles geschieht in einem
//! eigenen, vorübergehenden Ordner auf diesem Rechner.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use sha1::{Digest, Sha1};
use tempfile::TempDir;

use super::host::PublishError;
use crate::care::{DirRunner, git_command, scan_secrets};
use crate::ecc::RunError;
use crate::journey::has_dependencies;
use crate::stranger::{Survey, master_key, survey};

const MAX_FILES: usize = 10_000;
const MAX_BYTES: u64 = 500 * 1024 * 1024;
/// Größere Dateien sind Bilder, Filme oder Daten, kein lesbarer Text.
const MAX_TEXT: u64 = 5 * 1024 * 1024;
const MAX_OUTPUT: usize = 2000;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteFile {
    /// Pfad mit `/`, ohne führenden Schrägstrich.
    pub path: String,
    pub sha1: String,
    pub size: u64,
}

/// Eine vorbereitete Seite. Der Ordner verschwindet mit ihr.
#[derive(Debug)]
pub struct Site {
    _work: TempDir,
    root: PathBuf,
    pub commit: String,
    pub files: Vec<SiteFile>,
    /// Ein Teil der Seite spricht mit einem Server, den es online nicht gibt.
    pub needs_server: bool,
    /// Weder Impressum noch Datenschutzhinweis gefunden.
    pub no_legal: bool,
    /// Was Fremde sehen könnten, gelesen aus demselben Stand (ADR-0053).
    pub survey: Survey,
}

impl Site {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, PublishError> {
        fs::read(self.root.join(path)).map_err(|e| local(format!("{path}: {e}")))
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

fn git(dir: &Path, args: &[&str]) -> Result<String, PublishError> {
    let out = git_command(dir, None)
        .args(args)
        .output()
        .map_err(|e| local(format!("git: {e}")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(local(String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Der Commit hinter einem Namen, falls es ihn gibt.
fn commit_of(project: &Path, revision: &str) -> Option<String> {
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

/// Baut den Stand `revision` und prüft das Ergebnis. Offene Änderungen und
/// unversionierte Dateien bleiben außen vor.
pub fn prepare(
    project: &Path,
    revision: &str,
    runner: &impl DirRunner,
) -> Result<Result<Site, Obstacle>, PublishError> {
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
    let tracked = git(&copy, &["ls-files", "-z"])?;
    let tracked: Vec<&str> = tracked.split('\0').filter(|p| !p.is_empty()).collect();
    if built {
        // Im fertigen Paket stehen Zugangsdaten oft in einer einzigen langen
        // Zeile, im Quelltext sind sie zuverlässig zu finden.
        for path in &tracked {
            let file = copy.join(path);
            let readable = fs::symlink_metadata(&file)
                .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_TEXT);
            if readable && fs::read_to_string(&file).is_ok_and(|text| leaky(path, &text)) {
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
    let mentions = |pattern: &Regex| {
        texts
            .iter()
            .any(|(path, text)| pattern.is_match(path) || pattern.is_match(text))
    };
    let no_legal = !(mentions(&IMPRINT) && mentions(&PRIVACY));
    let survey = survey(&copy, &tracked, &texts, needs_server);
    drop(texts);

    let files = paths
        .into_iter()
        .map(|(path, size)| {
            Ok(SiteFile {
                sha1: digest(&root.join(&path)).map_err(|e| local(format!("{path}: {e}")))?,
                path,
                size,
            })
        })
        .collect::<Result<Vec<_>, PublishError>>()?;
    Ok(Ok(Site {
        _work: work,
        root,
        commit,
        files,
        needs_server,
        no_legal,
        survey,
    }))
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

fn has_build(dir: &Path) -> bool {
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

fn build(dir: &Path, runner: &impl DirRunner) -> Result<(), String> {
    let has = |file: &str| dir.join(file).is_file();
    let (tool, install): (&str, &[&str]) = if has("pnpm-lock.yaml") {
        ("pnpm", &["install", "--frozen-lockfile"])
    } else if has("yarn.lock") {
        ("yarn", &["install"])
    } else if has("package-lock.json") {
        ("npm", &["ci"])
    } else {
        ("npm", &["install"])
    };
    let run = |args: &[&str]| match runner.run_in(dir, tool, args) {
        Ok(out) if out.success => Ok(()),
        Ok(out) => Err(tail(&format!("{}\n{}", out.stdout, out.stderr))),
        Err(RunError::NotFound(tool)) => Err(format!("{tool} ist nicht installiert.")),
        Err(RunError::Io(err) | RunError::TimedOut(err)) => Err(err),
    };
    if has_dependencies(dir) {
        run(install)?;
    }
    run(&["run", "build"])
}

/// Das Ende einer Ausgabe, dort steht der Fehler.
fn tail(text: &str) -> String {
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
