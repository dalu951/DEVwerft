//! Aus einem fertigen Produkt ein zweites machen (ADR-0145): aus der Liste für
//! den Sportverein eine für den Chor. Mit geht, was in Git steht. Einträge,
//! Zugangsschlüssel, Veröffentlichung und Verlauf bleiben beim Original, das
//! dabei nur gelesen wird.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use git2::{Repository, RepositoryInitOptions};
use thiserror::Error;

use super::model::{Journey, LogKind, NewJourney, Stage};
use super::naming::rename;
use super::open_for_ideas;
use super::store::{JourneyStore, StoreError};
use super::trouble::Trouble;
use super::workshop::{git, guard_secrets, prepare};
use crate::attachments::{AttachmentError, AttachmentStore, set_for_project};
use crate::care::git_command;
use crate::diagnostics;
use crate::git::Repo;
use crate::process::HeldOutput;
use crate::project::{
    Block, CreateError, ProjectEntry, ProjectRegistry, RegistryError, validate_name,
};
use crate::publish::{PublishError, PublishStore};
use crate::roadmap::{DRAFT_FILE, store as plan};
use crate::storage::move_folder;
use crate::takeover::pass_on;
use crate::trial::follow;
use crate::trust;
use crate::vault::{DATA, Vault};

/// Verbindungen zu dem Ort, an dem das Original online steht.
const ONLINE: [&str; 2] = [".netlify", ".vercel"];
const SQLITE: &[u8] = b"SQLite format 3\0";
/// So erkennt Git ein eingebundenes Repository.
const EMBEDDED: &str = "160000 ";

#[derive(Debug, Error)]
pub enum CopyError {
    #[error("Kopieren geht, sobald dein Produkt fertig ist und gerade nichts daran gebaut wird.")]
    NotReady,
    #[error(
        "Unter diesem Namen gab es hier schon ein Produkt, von dem noch etwas aufgehoben ist. Wähle einen anderen Namen."
    )]
    Known,
    #[error(
        "Dein Produkt bindet andere Repositories ein. So eines kann DEVwerft noch nicht kopieren."
    )]
    Embedded,
    #[error(
        "Im Produkt stehen Zugangsdaten, die nicht in die Kopie sollen: {0}. Nimm sie zuerst heraus."
    )]
    Secrets(String),
    #[error("Die Kopie ist nicht gelungen: {0}")]
    Failed(String),
    #[error(transparent)]
    Create(#[from] CreateError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
    #[error(transparent)]
    Attachments(#[from] AttachmentError),
    #[error(transparent)]
    Publish(#[from] PublishError),
}

impl From<io::Error> for CopyError {
    fn from(err: io::Error) -> Self {
        Self::Failed(err.to_string())
    }
}

impl From<Trouble> for CopyError {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::Secrets(files) => Self::Secrets(files.join(", ")),
            other => Self::Failed(other.to_string()),
        }
    }
}

type Result<T> = std::result::Result<T, CopyError>;

/// Wo Produkte und das Drumherum abgelegt sind.
pub struct Copying<'a> {
    pub projects: &'a ProjectRegistry,
    pub journeys: &'a JourneyStore,
    pub attachments: &'a AttachmentStore,
    pub publications: &'a PublishStore,
    /// Gemeinsamer Ordner der Datenkopien aller Produkte.
    pub vaults: &'a Path,
}

impl Copying<'_> {
    /// Kopiert das Produkt in `source` neben das Original und öffnet die Kopie.
    /// `wish` sagt, was dort anders sein soll, und darf leer sein.
    pub fn make(&self, source: &Path, name: &str, wish: &str, now: i64) -> Result<ProjectEntry> {
        let journey = self.journeys.get(source)?.ok_or(StoreError::Missing)?;
        self.make_from(&journey, name, wish, now)
    }

    /// Wie [`Self::make`], mit schon gelesenem Weg des Originals.
    pub fn make_from(
        &self,
        from: &Journey,
        name: &str,
        wish: &str,
        now: i64,
    ) -> Result<ProjectEntry> {
        let quiet = from.wishes.is_empty() && from.inbox.is_empty();
        if !open_for_ideas(from) || !quiet {
            return Err(CopyError::NotReady);
        }
        let name = validate_name(name)?;
        let parent = from.project.parent().unwrap_or(&from.project);
        let path = parent.join(&name);
        self.vacant(&path)?;

        // Erst fertig bauen, dann hinstellen: Bricht der Rechner mittendrin ab,
        // steht unter dem Namen kein halbes Produkt.
        let site = tempfile::Builder::new()
            .prefix(".devwerft-kopie-")
            .tempdir_in(parent)?;
        let draft = site.path().join("produkt");
        clone(from, &draft)?;
        strip(&draft)?;
        let commit = found(from, &draft, &name)?;
        settle(from, &draft, &path)?;
        self.enter(from, &path, &name, wish, &commit, now)
            .inspect_err(|_| {
                if let Err(err) = fs::remove_dir_all(&path) {
                    diagnostics::fault("Angefangene Kopie nicht entfernt", err);
                }
            })
    }

    /// Ist der Platz frei? Was unter demselben Pfad von früher aufgehoben ist,
    /// gälte sonst für die Kopie, auch die Adresse im Netz.
    fn vacant(&self, path: &Path) -> Result<()> {
        if path.symlink_metadata().is_ok() {
            return Err(CreateError::AlreadyExists(path.display().to_string()).into());
        }
        let known = self.journeys.get(path)?.is_some()
            || self.publications.get(path)?.is_some()
            || !Vault::new(self.vaults, path).list().is_empty()
            || !Vault::of_server(self.vaults, path).list().is_empty();
        if known {
            return Err(CopyError::Known);
        }
        Ok(())
    }

    /// Trägt die fertige Kopie überall ein. Bei einem Fehler ist nichts davon da.
    fn enter(
        &self,
        from: &Journey,
        path: &Path,
        name: &str,
        wish: &str,
        commit: &str,
        now: i64,
    ) -> Result<ProjectEntry> {
        let entry = self.projects.include(path, name, now)?;
        let set = set_for_project(&entry.path);
        let work = || -> Result<ProjectEntry> {
            // Die Idee nennt ihre Anhänge beim Namen.
            self.attachments
                .copy(&set_for_project(&from.project), &set, |file| {
                    from.idea.contains(file)
                })?;
            let journey = successor(from, entry.path.clone(), name, wish, commit, now);
            self.journeys.put(&journey)?;
            Ok(self.projects.activate(&entry.id, now)?)
        };
        work().inspect_err(|_| {
            let undone = [
                self.journeys.remove(&entry.path).map_err(|e| e.to_string()),
                self.attachments.delete(&set).map_err(|e| e.to_string()),
                self.projects.remove(&entry.id).map_err(|e| e.to_string()),
            ];
            for err in undone.into_iter().filter_map(std::result::Result::err) {
                diagnostics::fault("Angefangene Kopie nicht ausgetragen", err);
            }
        })
    }
}

/// Holt den geprüften Stand. Ein Klon statt einzelner Dateien: So kommen auch
/// große Dateien aus Git LFS richtig an, und Offenes bleibt draußen.
fn clone(from: &Journey, draft: &Path) -> Result<()> {
    let tree = format!("refs/heads/{}", from.base);
    let files = git(&from.project, &["ls-tree", "-r", "--full-tree", &tree])?;
    if files.lines().any(|line| line.starts_with(EMBEDDED)) {
        return Err(CopyError::Embedded);
    }
    let out = git_command(&from.project, None)
        .args([
            "clone",
            "--quiet",
            // Leiht die Objekte nur, statt sie anzulegen und gleich wieder zu löschen.
            "--shared",
            "--single-branch",
            "--no-tags",
            "--branch",
        ])
        .arg(&from.base)
        .arg("--")
        .args([&from.project, &draft.to_path_buf()])
        .held_output()
        .map_err(|e| {
            CopyError::Failed(crate::toolbox::ToolboxError::not_started("git", &e).to_string())
        })?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(CopyError::Failed(text));
    }
    Ok(())
}

/// Nimmt heraus, was nur zum Original gehört, auch wenn es versehentlich in Git steht.
fn strip(draft: &Path) -> Result<()> {
    remove(&draft.join(".git"))?;
    for file in [plan::FILE, plan::VERSIONS, DRAFT_FILE] {
        remove(&draft.join(plan::DIR).join(file))?;
    }
    for name in ONLINE {
        remove(&draft.join(name))?;
    }
    if Block::of(draft).is_some() {
        remove(&draft.join(DATA))?;
    }
    let mut open = vec![draft.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let (kind, path) = (entry.file_type()?, entry.path());
            if kind.is_dir() {
                open.push(path);
            } else if is_env(&entry.file_name().to_string_lossy())
                || (kind.is_file() && is_database(&path)?)
            {
                fs::remove_file(path)?;
            }
        }
    }
    Ok(())
}

fn remove(path: &Path) -> io::Result<()> {
    let removed = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(err) => Err(err),
    };
    match removed {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// `.env` und Verwandte tragen Werte, Vorlagen wie `.env.example` nur Namen.
fn is_env(name: &str) -> bool {
    let template = [".example", ".sample", ".template", ".dist"];
    (name == ".env" || name.starts_with(".env.")) && !template.iter().any(|t| name.ends_with(t))
}

fn is_database(file: &Path) -> io::Result<bool> {
    let mut head = Vec::new();
    fs::File::open(file)?
        .take(SQLITE.len() as u64)
        .read_to_end(&mut head)?;
    Ok(head == SQLITE)
}

/// Gibt der Kopie ihren Namen und ein eigenes Repository. Ergebnis: ihr erster Stand.
fn found(from: &Journey, draft: &Path, name: &str) -> Result<String> {
    let text = |e: git2::Error| CopyError::Failed(e.message().to_string());
    let mut options = RepositoryInitOptions::new();
    options
        .initial_head(&from.base)
        .map_err(text)?
        .no_reinit(true);
    let repo = Repository::init_opts(draft, &options).map_err(text)?;
    // Mit `--force`, denn manches steht trotz `.gitignore` in Git (ADR-0096).
    let stage = || git(draft, &["add", "--all", "--force"]);
    stage()?;
    let files = git(draft, &["ls-files", "-z"])?;
    let title = from.picture.as_ref().map(|p| p.title.trim());
    let mut old = vec![from.name.trim()];
    old.extend(title.filter(|t| *t != old[0]));
    old.retain(|name| !name.is_empty());
    let files = files.split('\0').filter(|f| !f.is_empty());
    rename(draft, files, &old, name)?;
    for old in &old {
        // Unlesbare Klickwege meldet gleich die Endkontrolle.
        let _ = follow(draft, old, name, &from.language);
    }
    stage()?;
    guard_secrets(&Repo::from(repo), draft)?;
    pass_on(&from.project, draft).map_err(|e| CopyError::Failed(e.to_string()))?;
    prepare(draft).map_err(CopyError::Failed)?;
    Ok(git(draft, &["rev-parse", "HEAD"])?)
}

/// Stellt die fertige Kopie an ihren Platz. Was der Mensch im Original schon
/// freigegeben hat (ADR-0051), muss er hier nicht noch einmal ansehen.
fn settle(from: &Journey, draft: &Path, path: &Path) -> Result<()> {
    // Offene Änderungen stehen nicht in der Kopie, die Freigabe könnte sie meinen.
    let same = || {
        Repo::open(&from.project)
            .and_then(|repo| repo.status())
            .is_ok_and(|open| open.is_empty())
    };
    let trusted = trust::check(&from.project).is_ok() && same();
    // Belegt den Namen. Gibt es ihn inzwischen, scheitert das hier.
    fs::create_dir(path)?;
    let place = || {
        fs::remove_dir(path)?;
        move_folder(draft, path)
    };
    let placed = place();
    if placed.is_ok() && trusted {
        trust::carry_over(&from.project, path);
    }
    if placed.is_err() {
        let _ = fs::remove_dir(path);
    }
    Ok(placed?)
}

/// So beginnt der Absatz, der dem Agenten die Herkunft einer Kopie nennt.
const ORIGIN: [&str; 2] = [
    "Dieses Produkt ist eine Kopie von „",
    "This product is a copy of “",
];

/// Entstand dieses Produkt als Kopie eines anderen?
pub(super) fn is_copy(journey: &Journey) -> bool {
    let mut parts = journey.idea.split("\n\n");
    parts.any(|part| ORIGIN.iter().any(|start| part.starts_with(start)))
}

/// Die Idee des Originals und woher die Kopie stammt. Ist schon das Original
/// eine Kopie, gilt nur noch die letzte Herkunft, sonst stünden zwei Namen da.
fn idea(from: &Journey, name: &str) -> String {
    let old = &from.name;
    let origin = if from.language == "en" {
        format!(
            "{}{old}”. Its name is now “{name}”. Replace the old name where it still means this product.",
            ORIGIN[1]
        )
    } else {
        format!(
            "{}{old}“. Es heißt jetzt „{name}“. Ersetze den alten Namen, wo er noch dieses Produkt meint.",
            ORIGIN[0]
        )
    };
    let own = from.idea.split("\n\n");
    own.filter(|part| !ORIGIN.iter().any(|start| part.starts_with(start)))
        .chain([origin.as_str()])
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Der Weg der Kopie: dasselbe Produkt, aber mit eigenem Namen und Verlauf.
fn successor(
    from: &Journey,
    project: PathBuf,
    name: &str,
    wish: &str,
    commit: &str,
    now: i64,
) -> Journey {
    let label = if from.language == "en" {
        format!("Copy of “{}”", from.name)
    } else {
        format!("Kopie von „{}“", from.name)
    };
    let new = NewJourney {
        project,
        name: name.to_string(),
        idea: idea(from, name),
        harness: from.harness,
        language: from.language.clone(),
        trust: from.trust,
        hooks: from.hooks,
        helper: from.helper,
    };
    let mut journey = Journey::new(new, &from.base, now);
    // Wie gespart wird, hat der Mensch für dieses Produkt schon gewählt (ADR-0137).
    journey.thrift = from.thrift;
    // Was der Mensch für das Original gelten ließ, gilt auch hier (ADR-0146).
    journey.taste.clone_from(&from.taste);
    // Woanders Begonnenes bleibt es auch als Kopie (ADR-0127).
    journey.taken.clone_from(&from.taken);
    journey.log.clear();
    journey.note(now, LogKind::Copied, from.name.clone());
    journey.picture.clone_from(&from.picture);
    if let Some(picture) = &mut journey.picture {
        picture.title = name.to_string();
    }
    let wish = wish.trim();
    if !wish.is_empty() {
        journey.wishes.push(wish.to_string());
    }
    journey.savepoint(now, commit, &label);
    // Gebaut ist schon alles. Einmal geprüft wird trotzdem, dann beginnt die Pflege.
    journey.stage = Stage::Check;
    journey.released = true;
    journey.polished = true;
    journey.last_care = now;
    // Aus einer Kopie lernt die Schätzung nichts über das Bauen (ADR-0111).
    journey.tally = None;
    journey
}
