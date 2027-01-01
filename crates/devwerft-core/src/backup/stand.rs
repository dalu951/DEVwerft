//! Stände: Eine Sicherung ist ein eigenes Bare-Repository je Projekt. Jeder
//! Stand hält Branches und Tags unter `refs/devwerft/<zeit>/` fest, dazu einen
//! Commit mit allen Dateien des Arbeitsordners, auch den noch nicht
//! committeten. Gleiche Inhalte belegen nur einmal Platz. Weil jeder Stand
//! eigene Verweise hat, überlebt auch, was im Projekt später gelöscht oder
//! umgeschrieben wird.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::command::{git, run};
use super::{BackupError, outdated};
use crate::git::{Repo, slugify};
use crate::storage::{with_path_lock, write_atomic};

/// Größere Dateien außerhalb von Commits bleiben draußen und werden genannt.
const MAX_LOOSE_FILE: u64 = 100 * 1024 * 1024;
pub(super) const REFS: &str = "refs/devwerft";
const INFO_FILE: &str = "devwerft.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteEntry {
    pub name: String,
    pub url: String,
}

/// Was zu einem Stand gemerkt wird (Nachricht des Stand-Commits).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Meta {
    branch: Option<String>,
    head: Option<String>,
    summary: String,
    fingerprint: String,
    remotes: Vec<RemoteEntry>,
    skipped: Vec<String>,
    /// Einzelne Dateien waren nicht lesbar.
    partial: bool,
    /// Baum mit den Einträgen des Produkts, nur in geschützten Sicherungen.
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stand {
    /// Zeitpunkt, Sekunden seit 1970-01-01 UTC. Zugleich die Kennung.
    pub time: i64,
    pub branch: Option<String>,
    /// Betreff des letzten Commits.
    pub summary: String,
    pub skipped: Vec<String>,
    pub partial: bool,
    /// Die Einträge des Produkts sind enthalten.
    pub data: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BackupOutcome {
    /// Neuester Stand nach dem Lauf.
    pub stand: Stand,
    /// `false`, wenn sich seit dem letzten Stand nichts geändert hat.
    pub created: bool,
}

/// Ein Projekt im Sicherungsordner, auch wenn es das Projekt nicht mehr gibt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedProject {
    pub dir: PathBuf,
    pub name: String,
    pub path: PathBuf,
    pub stands: Vec<Stand>,
    pub bytes: u64,
    /// Mit einem Passwort geschützt (ADR-0132).
    pub encrypted: bool,
    /// War bei einer Probe beschädigt und wurde beiseitegelegt.
    pub damaged: bool,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Info {
    pub name: String,
    pub path: PathBuf,
}

pub(super) fn info(dir: &Path) -> Option<Info> {
    serde_json::from_str(&fs::read_to_string(dir.join(INFO_FILE)).ok()?).ok()
}

/// Was neben den Dateien des Projekts in einen Stand kommt.
#[derive(Default)]
pub(super) struct Extra<'a> {
    /// Kopie der Einträge eines Produkts.
    pub data: Option<&'a Path>,
    /// Was nicht hineinkommt und genannt werden soll.
    pub skipped: Vec<String>,
}

/// Ordner der Sicherung eines Projekts. Er hängt am Pfad, damit zwei Projekte
/// mit gleichem Namen getrennt bleiben.
pub fn project_dir(folder: &Path, project: &Path) -> PathBuf {
    let name = project
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let hash = git2::Oid::hash_object(git2::ObjectType::Blob, project.to_string_lossy().as_bytes())
        .map(|id| id.to_string())
        .unwrap_or_default();
    folder.join(format!(
        "{}-{}.git",
        slugify(&name),
        hash.get(..10).unwrap_or_default()
    ))
}

/// Sichert ein Projekt. Am Projekt wird nichts geändert.
pub fn back_up(
    project: &Path,
    name: &str,
    folder: &Path,
    now: i64,
) -> Result<BackupOutcome, BackupError> {
    let root = source(project, folder)?;
    let dir = project_dir(folder, project);
    // Gesperrt wird über einen festen Pfad, auch bevor es den Ordner gibt.
    with_path_lock(&lock_of(&dir), || {
        prepare(&dir, name, project)?;
        create(&root, &dir, now)
    })
}

/// Gemeinsame Sperre für alles, was an einer Sicherung arbeitet.
pub(super) fn lock_of(dir: &Path) -> PathBuf {
    dir.with_extension("lock")
}

/// Der Projektordner, sofern sich von dort hierhin sichern lässt.
pub(super) fn source(project: &Path, folder: &Path) -> Result<PathBuf, BackupError> {
    if !folder.is_dir() {
        return Err(BackupError::FolderMissing(folder.display().to_string()));
    }
    let root = Repo::open(project)
        .and_then(|r| r.info())
        .map_err(|_| BackupError::NoRepository(project.display().to_string()))?
        .root;
    if let (Ok(inner), Ok(outer)) = (folder.canonicalize(), root.canonicalize())
        && inner.starts_with(outer)
    {
        return Err(BackupError::FolderInProject(folder.display().to_string()));
    }
    Ok(root)
}

/// Leeres Repository für Stände.
pub(super) fn init_bare(dir: &Path) -> Result<(), BackupError> {
    fs::create_dir_all(dir)?;
    run(
        git(dir, None, None)
            .args(["init", "--quiet", "--bare", "--template="])
            .arg(dir),
        None,
    )?
    .ok()
    .map(|_| ())
}

fn prepare(dir: &Path, name: &str, project: &Path) -> Result<(), BackupError> {
    if !dir.join("HEAD").is_file() {
        init_bare(dir)?;
    }
    // Reste eines abgebrochenen Laufs. Die Sperre hält gerade nur dieser Lauf.
    for lock in ["index.lock", "packed-refs.lock", "shallow.lock"] {
        let _ = fs::remove_file(dir.join(lock));
    }
    let info = Info {
        name: name.to_string(),
        path: project.to_path_buf(),
    };
    let json = serde_json::to_string_pretty(&info).map_err(|e| BackupError::Io(e.to_string()))?;
    write_atomic(&dir.join(INFO_FILE), json.as_bytes())?;
    Ok(())
}

fn create(root: &Path, dir: &Path, now: i64) -> Result<BackupOutcome, BackupError> {
    let existing = read_stands(dir)?;
    remove_unfinished(dir, &existing)?;
    let last = existing.last().map(|(time, meta)| (*time, meta));
    let (time, meta) = match capture(root, dir, last, now, &Extra::default())? {
        Captured::Same => {
            let (time, meta) = existing.last().ok_or(BackupError::UnknownStand)?;
            return Ok(BackupOutcome {
                stand: public(*time, meta),
                created: false,
            });
        }
        Captured::New(time, meta) => (time, *meta),
    };

    let mut times: Vec<i64> = existing.iter().map(|(t, _)| *t).collect();
    times.push(time);
    let gone = outdated(&times, now);
    if !gone.is_empty() {
        remove_refs(dir, |t| gone.contains(&t))?;
        // Aufräumen spart nur Platz. Der neue Stand ist auch ohne sicher.
        let _ = run(
            git(dir, Some(dir), None).args(["gc", "--auto", "--quiet"]),
            None,
        );
    }
    Ok(BackupOutcome {
        stand: public(time, &meta),
        created: true,
    })
}

pub(super) enum Captured {
    /// Seit dem letzten Stand hat sich nichts geändert.
    Same,
    New(i64, Box<Meta>),
}

/// Legt im Repository `dir` einen neuen Stand des Projekts an.
pub(super) fn capture(
    root: &Path,
    dir: &Path,
    last: Option<(i64, &Meta)>,
    now: i64,
    extra: &Extra,
) -> Result<Captured, BackupError> {
    let (mut skipped, partial) = add_files(root, dir)?;
    skipped.extend(extra.skipped.iter().cloned());
    let data = extra.data.map(|data| add_data(data, dir)).transpose()?;
    let tree = run(git(root, Some(dir), None).arg("write-tree"), None)?.ok()?;
    let tree = tree.trim();
    let mut meta = describe(root)?;
    meta.skipped = skipped;
    meta.partial = partial;
    meta.data = data;
    let refs = run(
        git(root, None, None).args([
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads",
            "refs/tags",
        ]),
        None,
    )?
    .ok()?;
    let mut state = format!(
        "{tree}\n{:?}\n{:?}\n{:?}\n{:?}\n{refs}",
        meta.branch, meta.head, meta.remotes, meta.skipped
    );
    if let Some(data) = &meta.data {
        state.push_str(data);
    }
    meta.fingerprint = git2::Oid::hash_object(git2::ObjectType::Blob, state.as_bytes())
        .map_err(|e| BackupError::Git(e.message().to_string()))?
        .to_string();

    if last.is_some_and(|(_, last)| last.fingerprint == meta.fingerprint) {
        return Ok(Captured::Same);
    }

    let time = last.map_or(now, |(last, _)| now.max(last + 1));
    let prefix = format!("{REFS}/{time}");
    let mut fetch = git(root, Some(dir), None);
    fetch
        .args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--update-shallow",
            "--no-recurse-submodules",
            "--",
        ])
        .arg(root)
        .arg(format!("+refs/heads/*:{prefix}/heads/*"))
        .arg(format!("+refs/tags/*:{prefix}/tags/*"));
    if meta.head.is_some() {
        // Auch ein losgelöster HEAD, der in keinem Branch steckt.
        fetch.arg(format!("+HEAD:{prefix}/head"));
    }
    run(&mut fetch, None)?.ok()?;

    let message = serde_json::to_string(&meta).map_err(|e| BackupError::Io(e.to_string()))?;
    let mut commit = git(root, Some(dir), None);
    commit.args(["commit-tree", tree]);
    for role in ["AUTHOR", "COMMITTER"] {
        commit
            .env(format!("GIT_{role}_NAME"), "DEVwerft")
            .env(format!("GIT_{role}_EMAIL"), "sicherung@devwerft.invalid")
            .env(format!("GIT_{role}_DATE"), format!("@{time} +0000"));
    }
    let id = run(&mut commit, Some(message.as_bytes()))?.ok()?;
    if let Some(data) = &meta.data {
        run(
            git(root, Some(dir), None).args(["update-ref", &format!("{prefix}/daten"), data]),
            None,
        )?
        .ok()?;
    }
    // Dieser Verweis kommt zuletzt: Erst mit ihm gilt der Stand als vollständig.
    run(
        git(root, Some(dir), None).args(["update-ref", &format!("{prefix}/stand"), id.trim()]),
        None,
    )?
    .ok()?;
    Ok(Captured::New(time, Box::new(meta)))
}

/// Nimmt die Kopie der Einträge als eigenen Baum auf.
fn add_data(data: &Path, dir: &Path) -> Result<String, BackupError> {
    let index = dir.join("daten.index");
    let call = |args: &[&str]| {
        run(
            git(data, Some(dir), None)
                .env("GIT_WORK_TREE", data)
                .env("GIT_INDEX_FILE", &index)
                .args(["-c", "core.autocrlf=false", "-c", "core.safecrlf=false"])
                .args(args),
            None,
        )?
        .ok()
    };
    call(&["add", "-A", "-f", "--", "."])?;
    Ok(call(&["write-tree"])?.trim().to_string())
}

/// Nimmt alle Dateien des Arbeitsordners in den Index der Sicherung auf. Der
/// Index des Projekts bleibt unberührt. Ignoriertes bleibt draußen, außer es
/// ist im Projekt versioniert.
pub(crate) fn add_files(root: &Path, dir: &Path) -> Result<(Vec<String>, bool), BackupError> {
    copy_excludes(root, dir)?;
    let list = |args: &[&str]| -> Result<Vec<String>, BackupError> {
        let out = run(
            git(root, None, None).args(["ls-files", "-z"]).args(args),
            None,
        )?
        .ok()?;
        Ok(out
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect())
    };
    let too_big =
        |p: &str| fs::symlink_metadata(root.join(p)).is_ok_and(|m| m.len() > MAX_LOOSE_FILE);

    let mut skipped: Vec<String> = list(&["-o", "-m", "--exclude-standard"])?
        .into_iter()
        // Endet auf „/“: fremdes Repository im Projekt, das git nicht aufnimmt.
        .filter(|p| p.ends_with('/') || too_big(p))
        .collect();
    // Bei Git LFS steckt der Inhalt nicht im Commit, auch wenn nichts geändert ist.
    let lfs = list(&["-c", "--", ":(top,attr:filter=lfs)"])?;
    skipped.extend(lfs.into_iter().filter(|p| too_big(p)));
    skipped.sort();
    skipped.dedup();

    let mut specs = String::from(":/\0");
    for path in &skipped {
        specs.push_str(&format!(
            ":(top,exclude,literal){}\0",
            path.trim_end_matches('/')
        ));
    }
    let mut partial = add(root, dir, &["-A"], &specs)?;

    let forced: String = list(&["-c", "-i", "--exclude-standard"])?
        .into_iter()
        .filter(|p| fs::symlink_metadata(root.join(p)).is_ok() && !skipped.contains(p))
        .map(|p| format!(":(top,literal){p}\0"))
        .collect();
    if !forced.is_empty() {
        partial |= add(root, dir, &["-f"], &forced)?;
    }
    Ok((skipped, partial))
}

/// `true`, wenn einzelne Dateien nicht lesbar waren.
pub(crate) fn add(
    root: &Path,
    dir: &Path,
    flags: &[&str],
    specs: &str,
) -> Result<bool, BackupError> {
    let mut cmd = git(root, Some(dir), None);
    cmd.env("GIT_WORK_TREE", root)
        .args([
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.safecrlf=false",
            "-c",
            "advice.addEmbeddedRepo=false",
            "add",
            "--ignore-errors",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ])
        .args(flags);
    let out = run(&mut cmd, Some(specs.as_bytes()))?;
    match out.code {
        // 1 heißt: der Rest ist aufgenommen, einzelne Dateien fehlen.
        Some(1) => Ok(true),
        _ => out.ok().map(|_| false),
    }
}

/// Persönliche Ignorierliste des Projekts (`.git/info/exclude`) übernehmen.
fn copy_excludes(root: &Path, dir: &Path) -> Result<(), BackupError> {
    let path = run(
        git(root, None, None).args(["rev-parse", "--git-path", "info/exclude"]),
        None,
    )?
    .ok()?;
    let text = fs::read(root.join(path.trim_end_matches(['\r', '\n']))).unwrap_or_default();
    write_atomic(&dir.join("info/exclude"), &text)?;
    Ok(())
}

fn describe(root: &Path) -> Result<Meta, BackupError> {
    let ask = |args: &[&str]| -> Result<Option<String>, BackupError> {
        let out = run(git(root, None, None).args(args), None)?;
        Ok((out.code == Some(0))
            .then(|| out.stdout.trim().to_string())
            .filter(|t| !t.is_empty()))
    };
    let remotes = Repo::open(root)
        .and_then(|r| r.remotes())
        .map_err(|e| BackupError::Git(e.to_string()))?
        .into_iter()
        .map(|r| RemoteEntry {
            url: without_credentials(&r.url),
            name: r.name,
        })
        .collect();
    Ok(Meta {
        branch: ask(&["symbolic-ref", "--quiet", "--short", "HEAD"])?,
        head: ask(&["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?,
        summary: ask(&["log", "-1", "--format=%s"])?.unwrap_or_default(),
        remotes,
        ..Meta::default()
    })
}

/// Entfernt Name und Passwort aus `scheme://name:passwort@host/…`.
fn without_credentials(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest))
            if !scheme.is_empty()
                && scheme
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_alphabetic())
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) =>
        {
            let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let (authority, suffix) = rest.split_at(split);
            match authority.rsplit_once('@') {
                Some((_, host)) => format!("{scheme}://{host}{suffix}"),
                None => url.to_string(),
            }
        }
        _ => url.to_string(),
    }
}

pub(super) fn public(time: i64, meta: &Meta) -> Stand {
    Stand {
        time,
        branch: meta.branch.clone(),
        summary: meta.summary.clone(),
        skipped: meta.skipped.clone(),
        partial: meta.partial,
        data: meta.data.is_some(),
    }
}

/// Zeit aus `refs/devwerft/<zeit>/…`.
fn time_of(name: &str) -> Option<i64> {
    name.strip_prefix(REFS)?
        .strip_prefix('/')?
        .split('/')
        .next()?
        .parse()
        .ok()
}

/// Prüft auf eine vollständige Git-Objektkennung (SHA-1 oder SHA-256).
pub(super) fn is_oid(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn check_oid(id: &str, what: &str) -> Result<(), BackupError> {
    if is_oid(id) {
        Ok(())
    } else {
        Err(BackupError::Damaged(format!("ungültige {what}-Kennung")))
    }
}

pub(super) fn validate_meta(meta: &Meta) -> Result<(), BackupError> {
    if let Some(head) = &meta.head {
        check_oid(head, "HEAD")?;
    }
    if let Some(data) = &meta.data {
        check_oid(data, "Daten")?;
    }
    Ok(())
}

/// Vollständige Stände, ältester zuerst.
pub(super) fn read_stands(dir: &Path) -> Result<Vec<(i64, Meta)>, BackupError> {
    let out = run(
        git(dir, Some(dir), None).args([
            "for-each-ref",
            "--format=%(refname) %(contents:subject)",
            &format!("{REFS}/*/stand"),
        ]),
        None,
    )?
    .ok()?;
    let mut list: Vec<(i64, Meta)> = out
        .lines()
        .filter_map(|line| {
            let (name, meta) = line.split_once(' ')?;
            let meta: Meta = serde_json::from_str(meta).ok()?;
            validate_meta(&meta).ok()?;
            Some((time_of(name)?, meta))
        })
        .collect();
    list.sort_by_key(|(time, _)| *time);
    Ok(list)
}

/// Wie viele Stände es gibt, auch solche mit unlesbarer Beschreibung.
pub(super) fn count_stands(dir: &Path) -> Result<usize, BackupError> {
    let pattern = format!("{REFS}/*/stand");
    let out = run(
        git(dir, Some(dir), None).args(["for-each-ref", "--format=%(refname)", &pattern]),
        None,
    )?
    .ok()?;
    Ok(out.lines().filter(|l| !l.is_empty()).count())
}

fn remove_unfinished(dir: &Path, complete: &[(i64, Meta)]) -> Result<(), BackupError> {
    // Einen Stand, dessen Beschreibung nicht lesbar ist, nicht anfassen.
    let out = run(
        git(dir, Some(dir), None).args([
            "for-each-ref",
            "--format=%(refname)",
            &format!("{REFS}/*/stand"),
        ]),
        None,
    )?
    .ok()?;
    let unreadable: Vec<i64> = out.lines().filter_map(time_of).collect();
    remove_refs(dir, |t| {
        !unreadable.contains(&t) && complete.iter().all(|(c, _)| *c != t)
    })
}

fn remove_refs(dir: &Path, gone: impl Fn(i64) -> bool) -> Result<(), BackupError> {
    let out = run(
        git(dir, Some(dir), None).args(["for-each-ref", "--format=%(refname)", REFS]),
        None,
    )?
    .ok()?;
    let lines: String = out
        .lines()
        .filter(|name| time_of(name).is_some_and(&gone))
        .map(|name| format!("delete {name}\n"))
        .collect();
    if lines.is_empty() {
        return Ok(());
    }
    run(
        git(dir, Some(dir), None).args(["update-ref", "--stdin"]),
        Some(lines.as_bytes()),
    )?
    .ok()
    .map(|_| ())
}

/// Stände einer Sicherung, neuester zuerst.
pub fn stands(dir: &Path) -> Result<Vec<Stand>, BackupError> {
    let mut list: Vec<Stand> = read_stands(dir)?
        .iter()
        .map(|(time, meta)| public(*time, meta))
        .collect();
    list.reverse();
    Ok(list)
}

fn read_info(dir: &Path) -> Result<Option<Info>, BackupError> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let text = match fs::read_to_string(dir.join(INFO_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(BackupError::Io(format!("{INFO_FILE}: {e}"))),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|_| BackupError::Damaged(INFO_FILE.into()))
}

/// Lädt genau eine offene Sicherung. `None`, wenn dort kein Ordner liegt.
pub fn saved_project(dir: &Path) -> Result<Option<SavedProject>, BackupError> {
    let folder = dir.parent().unwrap_or(dir);
    if !folder.is_dir() {
        return Err(BackupError::FolderMissing(folder.display().to_string()));
    }
    if !dir.is_dir() {
        return Ok(None);
    }
    let text = fs::read_to_string(dir.join(INFO_FILE))
        .map_err(|e| BackupError::Io(format!("{INFO_FILE}: {e}")))?;
    let info: Info =
        serde_json::from_str(&text).map_err(|_| BackupError::Damaged(INFO_FILE.into()))?;
    let stands = stands(dir)?;
    Ok(Some(SavedProject {
        stands,
        bytes: size_of(dir),
        name: info.name,
        path: info.path,
        encrypted: false,
        damaged: set_aside_name(dir),
        dir: dir.to_path_buf(),
    }))
}

/// Alles, was im Sicherungsordner liegt. Beschädigtes wird übergangen, andere
/// Lesefehler werden gemeldet.
pub fn saved_projects(folder: &Path) -> Result<Vec<SavedProject>, BackupError> {
    let entries = fs::read_dir(folder)
        .map_err(|_| BackupError::FolderMissing(folder.display().to_string()))?;
    let mut list = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let info = match read_info(&dir) {
            Ok(Some(info)) => info,
            Ok(None) => continue,
            Err(BackupError::Damaged(_)) => continue,
            Err(err) => return Err(err),
        };
        let stands = match stands(&dir) {
            Ok(stands) => stands,
            Err(BackupError::Damaged(_)) => continue,
            Err(err) => return Err(err),
        };
        list.push(SavedProject {
            stands,
            bytes: size_of(&dir),
            name: info.name,
            path: info.path,
            encrypted: false,
            damaged: set_aside_name(&dir),
            dir,
        });
    }
    list.sort_by_key(|p| p.name.to_lowercase());
    Ok(list)
}

/// Zusatz im Namen einer beiseitegelegten Sicherung.
const DAMAGED: &str = "-beschaedigt-";

pub(super) fn set_aside_name(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|n| n.to_string_lossy().contains(DAMAGED))
}

/// Legt eine beschädigte Sicherung beiseite, damit eine neue beginnen kann. Was
/// darin noch lesbar ist, bleibt so erhalten.
pub fn set_aside(dir: &Path, now: i64) -> Result<PathBuf, BackupError> {
    with_path_lock(&lock_of(dir), || {
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        let kept = dir.with_file_name(format!("{name}{DAMAGED}{now}"));
        fs::rename(dir, &kept)?;
        Ok(kept)
    })
}

pub(super) fn size_of(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => size_of(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        })
        .unwrap_or(0)
}

/// Stellt einen Stand in einem neuen Ordner her: Branches, Tags, Remotes und
/// die Dateien so, wie sie damals im Arbeitsordner lagen. Nichts Vorhandenes
/// wird überschrieben.
pub fn restore(dir: &Path, time: i64, dest: &Path) -> Result<(), BackupError> {
    with_path_lock(&lock_of(dir), || {
        let (_, meta) = read_stands(dir)?
            .into_iter()
            .find(|(t, _)| *t == time)
            .ok_or(BackupError::UnknownStand)?;
        settle(dest, |_, root| rebuild(dir, time, &meta, root))
    })
}

/// Baut ein Projekt neben `dest` auf und gibt ihm erst am Ende seinen Namen.
/// `build` bekommt einen Arbeitsordner und darin den Projektordner.
pub(super) fn settle(
    dest: &Path,
    build: impl FnOnce(&Path, &Path) -> Result<(), BackupError>,
) -> Result<(), BackupError> {
    if fs::symlink_metadata(dest).is_ok() {
        return Err(BackupError::Occupied(dest.display().to_string()));
    }
    let parent = dest
        .parent()
        .ok_or_else(|| BackupError::Occupied(dest.display().to_string()))?;
    fs::create_dir_all(parent)?;
    // Erst daneben aufbauen, dann umbenennen: Ein Abbruch hinterlässt nie ein
    // halbes Projekt unter dem richtigen Namen.
    let work = tempfile::Builder::new()
        .prefix(".devwerft-wiederherstellung-")
        .tempdir_in(parent)?;
    let root = work.path().join("projekt");
    fs::create_dir(&root)?;
    build(work.path(), &root)?;
    fs::rename(&root, dest)?;
    Ok(())
}

pub(super) fn rebuild(dir: &Path, time: i64, meta: &Meta, root: &Path) -> Result<(), BackupError> {
    validate_meta(meta)?;
    let call = |args: &[&str]| run(git(root, None, None).args(args), None)?.ok();
    call(&["init", "--quiet"])?;
    if let Some(branch) = &meta.branch {
        call(&["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")])?;
    }
    let prefix = format!("{REFS}/{time}");
    let stand = "refs/devwerft/stand";
    let mut fetch = git(root, None, None);
    fetch
        .args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-write-fetch-head",
            "--update-shallow",
            "--update-head-ok",
            "--",
        ])
        .arg(dir)
        .arg(format!("+{prefix}/heads/*:refs/heads/*"))
        .arg(format!("+{prefix}/tags/*:refs/tags/*"))
        .arg(format!("+{prefix}/stand:{stand}"));
    if meta.head.is_some() {
        fetch.arg(format!("+{prefix}/head:refs/devwerft/head"));
    }
    run(&mut fetch, None)?.ok()?;

    if let Some(head) = &meta.head {
        match &meta.branch {
            Some(_) => call(&["reset", "--quiet", "--hard"])?,
            None => call(&["checkout", "--quiet", "--detach", "--end-of-options", head])?,
        };
    }
    if !run(git(root, None, None).args(["ls-tree", stand]), None)?
        .ok()?
        .is_empty()
    {
        if meta.head.is_some() {
            // Der Index hält die eben ausgecheckten Dateien für aktuell, auch wenn
            // git dabei Zeilenenden umgewandelt hat. Ohne seine Zeiten sieht git nach.
            call(&["read-tree", "HEAD"])?;
        }
        // Der Stand enthält die Dateien Byte für Byte, so kommen sie zurück.
        call(&[
            "-c",
            "core.autocrlf=false",
            "restore",
            "--quiet",
            "--overlay",
            "--worktree",
            &format!("--source={stand}"),
            "--",
            ":/",
        ])?;
    }
    // Was damals schon gelöscht, aber noch nicht committet war.
    if meta.head.is_some() && !meta.partial {
        let deleted = call(&[
            "diff",
            "--name-only",
            "--no-renames",
            "--diff-filter=D",
            "-z",
            "HEAD",
            stand,
        ])?;
        for path in deleted.split('\0').filter(|p| !p.is_empty()) {
            if !meta.skipped.iter().any(|s| s == path) {
                let _ = fs::remove_file(root.join(path));
            }
        }
    }
    if meta.head.is_some() {
        // Der Index merkt sich noch Größen von vor dem Byte-für-Byte-Schreiben.
        // Wo git Zeilenenden umwandelt, gälte sonst Unverändertes als geändert.
        call(&["read-tree", "HEAD"])?;
        // Meldet echte Änderungen über den Rückgabewert, die sind hier erwünscht.
        run(
            git(root, None, None).args(["update-index", "-q", "--refresh"]),
            None,
        )?;
    }
    for name in [stand, "refs/devwerft/head"] {
        call(&["update-ref", "-d", name])?;
    }
    if let Some(tree) = &meta.data {
        // `data` steht in der Ignorierliste. Liegt dort doch etwas, bleibt es.
        let dest = root.join(crate::vault::DATA);
        if fs::symlink_metadata(&dest).is_err() {
            lay_out_data(dir, tree, &dest)?;
        }
    }
    let repo = Repo::open(root).map_err(|e| BackupError::Git(e.to_string()))?;
    for remote in &meta.remotes {
        // Eine Adresse, die DEVwerft nicht annimmt (z. B. ein Ordner), entfällt.
        let _ = repo.add_remote(&remote.name, &remote.url);
    }
    Ok(())
}

/// Holt die Einträge aus dem Repository `dir` in einen neuen Ordner.
fn lay_out_data(dir: &Path, tree: &str, dest: &Path) -> Result<(), BackupError> {
    check_oid(tree, "Daten")?;
    crate::vault::private_dir(dest)?;
    let index = dir.join("daten.index");
    let _ = fs::remove_file(&index);
    for args in [
        ["read-tree", "--end-of-options", tree].as_slice(),
        ["checkout-index", "--all", "--quiet"].as_slice(),
    ] {
        run(
            git(dest, Some(dir), None)
                .env("GIT_WORK_TREE", dest)
                .env("GIT_INDEX_FILE", &index)
                .args(["-c", "core.autocrlf=false"])
                .args(args),
            None,
        )?
        .ok()?;
    }
    Ok(())
}

/// Vergleicht ein zurückgespieltes Projekt Datei für Datei mit seinem Stand.
pub(super) fn compare(
    dir: &Path,
    time: i64,
    meta: &Meta,
    root: &Path,
    index: &Path,
) -> Result<(), BackupError> {
    if let Some(data) = &meta.data {
        check_oid(data, "Daten")?;
    }
    let trees = [
        (Some(format!("{REFS}/{time}/stand")), root.to_path_buf()),
        (meta.data.clone(), root.join(crate::vault::DATA)),
    ];
    for (tree, place) in trees {
        let Some(tree) = tree else { continue };
        let _ = fs::remove_file(index);
        let call = |args: &[&str]| {
            run(
                git(&place, Some(dir), None)
                    .env("GIT_WORK_TREE", &place)
                    .env("GIT_INDEX_FILE", index)
                    .args(["-c", "core.autocrlf=false"])
                    .args(args),
                None,
            )
        };
        call(&["read-tree", "--end-of-options", &tree])?.ok()?;
        // Meldet Abweichungen über den Rückgabewert, geprüft wird danach.
        call(&["update-index", "-q", "--refresh"])?;
        let differs = call(&["diff-files", "--name-only"])?.ok()?;
        if let Some(name) = differs.lines().next() {
            return Err(BackupError::Damaged(name.to_string()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwoerter_in_adressen_werden_nicht_gesichert() {
        assert_eq!(
            without_credentials("https://ada:geheim@git.example/a/b.git"),
            "https://git.example/a/b.git"
        );
        assert_eq!(
            without_credentials("HTTPS://ada:geheim@git.example/a/b.git"),
            "HTTPS://git.example/a/b.git"
        );
        assert_eq!(
            without_credentials("HTTP://ada:p@ss@git.example:8080/a/b.git"),
            "HTTP://git.example:8080/a/b.git"
        );
        assert_eq!(
            without_credentials("ssh://git:geheim@git.example:2222/a/b.git"),
            "ssh://git.example:2222/a/b.git"
        );
        assert_eq!(
            without_credentials("git://ada:geheim@git.example/a/b.git"),
            "git://git.example/a/b.git"
        );
        assert_eq!(
            without_credentials("https://ada:geheim@git.example?x=1"),
            "https://git.example?x=1"
        );
        assert_eq!(
            without_credentials("https://git.example/a/@b.git"),
            "https://git.example/a/@b.git"
        );
        assert_eq!(
            without_credentials("git@github.com:a/b.git"),
            "git@github.com:a/b.git"
        );
    }

    #[test]
    fn gleicher_name_anderer_ort_ergibt_eigene_sicherung() {
        let a = project_dir(Path::new("/s"), Path::new("/eins/app"));
        let b = project_dir(Path::new("/s"), Path::new("/zwei/app"));
        assert_ne!(a, b);
        assert!(a.file_name().unwrap().to_string_lossy().starts_with("app-"));
        assert_eq!(a, project_dir(Path::new("/s"), Path::new("/eins/app")));
    }

    #[test]
    fn prueft_git_kennungen_strikt() {
        let sha1 = "a".repeat(40);
        let sha256 = "0123456789abcdef".repeat(4);
        assert!(is_oid(&sha1));
        assert!(is_oid(&sha256));
        for bad in [
            "",
            "--help",
            "-n",
            "refs/heads/main",
            &"a".repeat(39),
            &"a".repeat(41),
            &"g".repeat(40),
        ] {
            assert!(!is_oid(bad), "{bad}");
            let meta = Meta {
                head: Some(bad.into()),
                ..Meta::default()
            };
            assert!(matches!(validate_meta(&meta), Err(BackupError::Damaged(_))));
            let meta = Meta {
                data: Some(bad.into()),
                ..Meta::default()
            };
            assert!(matches!(validate_meta(&meta), Err(BackupError::Damaged(_))));
        }
    }
}
