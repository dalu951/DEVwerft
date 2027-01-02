//! Geschützte Sicherungen (ADR-0132): dieselben Stände wie in [`super::stand`],
//! aber als verschlüsselte Dateien. Je Projekt gibt es einen Ordner mit
//!
//! - `verzeichnis.age`: Name, Ort und alle Stände, dazu eine Kopie,
//! - `<nummer>.pack.age`: ein Git-Pack mit allem, was seit dem vorigen neu ist,
//! - `<nummer>.liste.age`: welche Objekte darin stecken.
//!
//! Auch die Ordnernamen verraten nichts über das Projekt. Zusammengesetzt und
//! gelesen wird nur in einem Arbeitsordner auf diesem Rechner.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};

use super::appdata::{DAILY_FOLDER, seal_daily};
use super::command::{git, run};
use super::key::{Key, is_id};
use super::stand::{
    BackupOutcome, Captured, Extra, Meta, REFS, SavedProject, capture, count_stands, info,
    init_bare, lock_of, public, read_stands, rebuild, set_aside_name, settle, size_of, source,
};
use super::{BackupError, outdated};
use crate::project::Block;
use crate::storage::{with_path_lock, write_atomic};
use crate::vault;

const VERSION: u32 = 1;
const INDEX: [&str; 2] = ["verzeichnis.age", "verzeichnis-kopie.age"];
/// So viele Teile oder entfernte Stände, bis alles neu zusammengefasst wird.
const MAX_PARTS: usize = 50;
const MAX_DROPPED: u32 = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    time: i64,
    meta: Meta,
    /// Verweise des Stands ohne `refs/devwerft/<zeit>/`.
    refs: BTreeMap<String, String>,
    /// Commits ohne Vorgänger, bei Klonen mit gekürztem Verlauf.
    #[serde(default)]
    shallow: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Index {
    version: u32,
    name: String,
    path: PathBuf,
    /// Nummer des nächsten Teils.
    next: u32,
    parts: Vec<u32>,
    /// Entfernte Stände, deren Inhalte noch Platz belegen.
    dropped: u32,
    /// Ältester zuerst.
    stands: Vec<Entry>,
}

impl Index {
    fn new(name: &str, path: &Path) -> Self {
        Self {
            version: VERSION,
            name: name.into(),
            path: path.into(),
            next: 1,
            parts: Vec::new(),
            dropped: 0,
            stands: Vec::new(),
        }
    }
}

/// Ordner der geschützten Sicherung eines Projekts.
pub fn sealed_dir(folder: &Path, project: &Path, key: &Key) -> PathBuf {
    let alias = key.alias(&project.to_string_lossy());
    folder.join(format!("{}-{alias}", key.id()))
}

/// Sichert ein Projekt verschlüsselt. In `work` entsteht währenddessen ein
/// Arbeitsordner. Hat das Projekt eine eigene Datenbank, kommen ihre Einträge mit.
pub fn back_up_sealed(
    project: &Path,
    name: &str,
    folder: &Path,
    now: i64,
    key: &Key,
    work: &Path,
) -> Result<BackupOutcome, BackupError> {
    let root = source(project, folder)?;
    let dir = sealed_dir(folder, project, key);
    with_path_lock(&lock_of(&dir), || {
        let mut index = match holds_index(&dir) {
            true => read_index(&dir, key)?,
            false => Index::new(name, project),
        };
        index.name = name.into();
        let work = work_dir(work)?;
        let bare = work.path().join("stand.git");
        init_bare(&bare)?;
        borrow_objects(&root, &bare)?;

        let copy = work.path().join("daten");
        let mut extra = Extra::default();
        if Block::of(&root).is_some() {
            match vault::copy_to(&root.join(vault::DATA), &copy) {
                Ok(true) => extra.data = Some(&copy),
                Ok(false) => {}
                // Eine gesperrte Datenbank soll nicht die ganze Sicherung aufhalten.
                Err(_) => extra.skipped.push(format!("{}/", vault::DATA)),
            }
        }
        let last = index.stands.last().map(|e| (e.time, &e.meta));
        let (time, meta) = match capture(&root, &bare, last, now, &extra)? {
            Captured::Same => {
                let last = index.stands.last().ok_or(BackupError::UnknownStand)?;
                return Ok(BackupOutcome {
                    stand: public(last.time, &last.meta),
                    created: false,
                });
            }
            Captured::New(time, meta) => (time, *meta),
        };
        let stand = public(time, &meta);
        fs::create_dir_all(&dir)?;
        take_over(&bare, vec![(time, meta)], &dir, &mut index, key)?;

        let times: Vec<i64> = index.stands.iter().map(|e| e.time).collect();
        let gone = outdated(&times, now);
        if !gone.is_empty() {
            index.stands.retain(|e| !gone.contains(&e.time));
            index.dropped += gone.len() as u32;
            write_index(&dir, &index, key)?;
        }
        if index.parts.len() > MAX_PARTS || index.dropped >= MAX_DROPPED {
            // Spart nur Platz. Der neue Stand ist auch ohne sicher.
            let _ = condense(&dir, index, key, work.path());
        }
        Ok(BackupOutcome {
            stand,
            created: true,
        })
    })
}

/// Arbeitsordner, in den nur der eigene Benutzer sehen darf und der am Ende
/// verschwindet.
pub(super) fn work_dir(work: &Path) -> Result<tempfile::TempDir, BackupError> {
    vault::private_dir(work)?;
    Ok(tempfile::Builder::new()
        .prefix("sicherung-")
        .tempdir_in(work)?)
}

/// Liest die Objekte des Projekts mit, statt sie zu kopieren. Hat das Projekt
/// einen gekürzten Verlauf, muss git das auch hier wissen.
fn borrow_objects(root: &Path, bare: &Path) -> Result<(), BackupError> {
    let place = |name: &str| -> Result<PathBuf, BackupError> {
        let path = run(
            git(root, None, None).args(["rev-parse", "--git-path", name]),
            None,
        )?
        .ok()?;
        Ok(root.join(path.trim_end_matches(['\r', '\n'])))
    };
    let mut text = place("objects")?.to_string_lossy().into_owned();
    if cfg!(windows) {
        text = text.replace('\\', "/");
    }
    let info = bare.join("objects/info");
    fs::create_dir_all(&info)?;
    fs::write(info.join("alternates"), text + "\n")?;
    let shallow = place("shallow")?;
    if shallow.is_file() {
        fs::copy(shallow, bare.join("shallow"))?;
    }
    Ok(())
}

/// Übernimmt Stände aus einem Repository: erst ihre neuen Objekte, dann der
/// Eintrag im Verzeichnis. Erst damit gelten sie.
fn take_over(
    bare: &Path,
    stands: Vec<(i64, Meta)>,
    dir: &Path,
    index: &mut Index,
    key: &Key,
) -> Result<(), BackupError> {
    let shallow = shallow_of(bare);
    let mut fresh = Vec::new();
    for (time, meta) in stands {
        let prefix = format!("{REFS}/{time}/");
        let refs = run(
            git(bare, Some(bare), None).args([
                "for-each-ref",
                "--format=%(objectname) %(refname)",
                &prefix,
            ]),
            None,
        )?
        .ok()?;
        fresh.push(Entry {
            time,
            meta,
            refs: refs
                .lines()
                .filter_map(|line| {
                    let (id, name) = line.split_once(' ')?;
                    Some((name.strip_prefix(&prefix)?.to_string(), id.to_string()))
                })
                .collect(),
            shallow: shallow.clone(),
        });
    }
    let mut known = HashSet::new();
    for part in &index.parts {
        known.extend(objects_in(dir, *part, key)?);
    }
    let needed = objects_of(bare, &fresh)?
        .into_iter()
        .filter(|id| !known.contains(id))
        .collect::<Vec<_>>();
    if !needed.is_empty() {
        let part = index.next;
        write_part(bare, &needed, dir, part, key)?;
        index.next += 1;
        index.parts.push(part);
    }
    index.stands.extend(fresh);
    index.stands.sort_by_key(|e| e.time);
    write_index(dir, index, key)
}

fn shallow_of(bare: &Path) -> Vec<String> {
    fs::read_to_string(bare.join("shallow"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

/// Sagt git, bei welchen Commits der Verlauf endet.
fn cut_history(bare: &Path, shallow: &[String]) -> Result<(), BackupError> {
    let file = bare.join("shallow");
    if shallow.is_empty() {
        if file.exists() {
            fs::remove_file(file)?;
        }
        return Ok(());
    }
    let lines: String = shallow.iter().map(|id| format!("{id}\n")).collect();
    Ok(fs::write(file, lines)?)
}

/// Alle Objekte, die diese Stände brauchen, jedes einmal.
fn objects_of(bare: &Path, stands: &[Entry]) -> Result<Vec<String>, BackupError> {
    let tips: String = stands
        .iter()
        .flat_map(|e| e.refs.values())
        .map(|id| format!("{id}\n"))
        .collect();
    let list = run(
        git(bare, Some(bare), None).args(["rev-list", "--objects", "--no-object-names", "--stdin"]),
        Some(tips.as_bytes()),
    )?
    .ok()?;
    Ok(list.lines().map(String::from).collect())
}

fn part_file(dir: &Path, part: u32, kind: &str) -> PathBuf {
    dir.join(format!("{part:06}.{kind}.age"))
}

/// Schreibt eine Datei erst daneben, damit ein Abbruch nichts Halbes hinterlässt.
fn write_sealed(
    file: &Path,
    key: &Key,
    fill: impl FnOnce(&mut dyn Write) -> Result<(), BackupError>,
) -> Result<(), BackupError> {
    let dir = file.parent().unwrap_or(Path::new("."));
    let temp = tempfile::Builder::new().prefix(".neu-").tempfile_in(dir)?;
    let (out, ()) = key.seal(BufWriter::new(temp), fill)?;
    let temp = out
        .into_inner()
        .map_err(|e| BackupError::Io(e.to_string()))?;
    temp.as_file().sync_all()?;
    temp.persist(file).map_err(|e| e.error)?;
    Ok(())
}

fn write_part(
    bare: &Path,
    ids: &[String],
    dir: &Path,
    part: u32,
    key: &Key,
) -> Result<(), BackupError> {
    let list = ids.join("\n") + "\n";
    let input = bare.join("neu.txt");
    fs::write(&input, &list)?;
    write_sealed(&part_file(dir, part, "pack"), key, |out| {
        let errors = bare.join("fehler.txt");
        let mut child = git(bare, Some(bare), None)
            .args(["pack-objects", "--stdout", "-q"])
            .stdin(File::open(&input)?)
            .stdout(Stdio::piped())
            .stderr(File::create(&errors)?)
            .spawn()?;
        let copied = match child.stdout.take() {
            Some(mut pack) => io::copy(&mut pack, out).map(|_| ()),
            None => Ok(()),
        };
        let status = child.wait()?;
        copied?;
        if !status.success() {
            return Err(BackupError::Git(super::command::explain(
                &fs::read_to_string(&errors).unwrap_or_default(),
            )));
        }
        Ok(())
    })?;
    write_sealed(&part_file(dir, part, "liste"), key, |out| {
        Ok(out.write_all(list.as_bytes())?)
    })
}

/// Fehler beim Lesen aus dem Sicherungsordner. Fehlt der Ordner ganz, ist meist
/// das Laufwerk weg. Nur echte Daten- und Entschlüsselungsfehler gelten als
/// beschädigt; Rechte-, I/O- und andere Systemfehler bleiben `Io`.
fn reading(dir: &Path, name: &str, err: &io::Error) -> BackupError {
    let folder = dir.parent().unwrap_or(dir);
    if !folder.is_dir() {
        BackupError::FolderMissing(folder.display().to_string())
    } else if matches!(
        err.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
    ) {
        BackupError::Damaged(name.to_string())
    } else {
        BackupError::Io(format!("{name}: {err}"))
    }
}

/// Fehler beim Lesen eines im Verzeichnis genannten Teils (`pack`/`liste`).
/// Fehlt die Datei in einem vorhandenen Sicherungsordner, ist die Sicherung
/// unvollständig und damit beschädigt.
fn reading_part(dir: &Path, name: &str, err: &io::Error) -> BackupError {
    let folder = dir.parent().unwrap_or(dir);
    if !folder.is_dir() {
        BackupError::FolderMissing(folder.display().to_string())
    } else if err.kind() == io::ErrorKind::NotFound && dir.is_dir() {
        BackupError::Damaged(name.to_string())
    } else {
        reading(dir, name, err)
    }
}

fn objects_in(dir: &Path, part: u32, key: &Key) -> Result<Vec<String>, BackupError> {
    let file = part_file(dir, part, "liste");
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let text = fs::read(&file)
        .and_then(|sealed| key.open_bytes(&sealed))
        .map_err(|e| reading_part(dir, &name, &e))?;
    Ok(String::from_utf8_lossy(&text)
        .lines()
        .map(String::from)
        .collect())
}

fn holds_index(dir: &Path) -> bool {
    matches!(index_state(dir), Ok(true))
}

fn index_state(dir: &Path) -> Result<bool, io::Error> {
    for name in INDEX {
        match fs::symlink_metadata(dir.join(name)) {
            Ok(_) => return Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

/// Die erste lesbare Fassung des Verzeichnisses. Die Kopie hilft, wenn genau
/// dort das Laufwerk einen Fehler hat.
fn read_index(dir: &Path, key: &Key) -> Result<Index, BackupError> {
    let mut problem: Option<BackupError> = None;
    for name in INDEX {
        let read = fs::read(dir.join(name)).and_then(|sealed| key.open_bytes(&sealed));
        match read {
            Ok(text) => {
                let index: Index =
                    serde_json::from_slice(&text).map_err(|_| BackupError::Damaged(name.into()))?;
                if index.version > VERSION {
                    return Err(BackupError::Io(
                        "Sie stammt aus einer neueren Version von DEVwerft.".into(),
                    ));
                }
                for entry in &index.stands {
                    if super::stand::validate_meta(&entry.meta).is_err() {
                        return Err(BackupError::Damaged(name.into()));
                    }
                }
                return Ok(index);
            }
            Err(e) => {
                let err = reading(dir, name, &e);
                if matches!(err, BackupError::FolderMissing(_)) {
                    return Err(err);
                }
                problem = Some(match (problem, err) {
                    // Ein Rechte- oder I/O-Fehler darf nie zu „beschädigt“ werden.
                    (Some(prev @ BackupError::Io(_)), _) => prev,
                    // Ein echter Schaden darf nicht durch eine fehlende Kopie verdeckt werden.
                    (Some(prev @ BackupError::Damaged(_)), _)
                        if e.kind() == io::ErrorKind::NotFound =>
                    {
                        prev
                    }
                    (_, next) => next,
                });
            }
        }
    }
    Err(problem.unwrap_or_else(|| BackupError::Io(INDEX[0].into())))
}

/// Schreibt das Verzeichnis und entfernt Teile, die es nicht mehr nennt.
fn write_index(dir: &Path, index: &Index, key: &Key) -> Result<(), BackupError> {
    let text = serde_json::to_vec(index).map_err(|e| BackupError::Io(e.to_string()))?;
    for name in INDEX {
        write_atomic(&dir.join(name), &key.seal_bytes(&text)?)?;
    }
    for entry in fs::read_dir(dir)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let part = name
            .split_once('.')
            .filter(|(_, rest)| matches!(*rest, "pack.age" | "liste.age"))
            .and_then(|(number, _)| number.parse::<u32>().ok());
        let stale = part.is_some_and(|p| !index.parts.contains(&p)) || name.starts_with(".neu-");
        if stale {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// Setzt eine geschützte Sicherung im neuen Repository `bare` zusammen, mit den
/// Verweisen der Stände, die `wanted` auswählt. Jedes Teil wird dabei geprüft.
fn unpack(
    dir: &Path,
    index: &Index,
    key: &Key,
    bare: &Path,
    wanted: impl Fn(i64) -> bool,
) -> Result<(), BackupError> {
    init_bare(bare)?;
    for part in &index.parts {
        let file = part_file(dir, *part, "pack");
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let mut pack = File::open(&file)
            .and_then(|f| key.open(BufReader::new(f)))
            .map_err(|e| reading_part(dir, &name, &e))?;
        let errors = bare.join("fehler.txt");
        let mut child = git(bare, Some(bare), None)
            .args(["index-pack", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(File::create(&errors)?)
            .spawn()?;
        // Lesefehler und Schreibfehler auseinanderhalten: Nur der erste liegt an
        // der Sicherung.
        let mut unreadable = None;
        if let Some(mut stdin) = child.stdin.take() {
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                match pack.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        // Bricht git vorher ab, steht der Grund in dessen Ausgabe.
                        if stdin.write_all(&buffer[..n]).is_err() {
                            break;
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(e) => {
                        unreadable = Some(e);
                        break;
                    }
                }
            }
        }
        let status = child.wait()?;
        if let Some(e) = unreadable {
            return Err(reading_part(dir, &name, &e));
        }
        if !status.success() {
            let text = fs::read_to_string(&errors).unwrap_or_default();
            return Err(
                match super::command::out_of_space(&text) || super::rehearsal::is_os_error(&text) {
                    true => BackupError::Git(super::command::explain(&text)),
                    false => BackupError::Damaged(name.into_owned()),
                },
            );
        }
    }
    let chosen: Vec<&Entry> = index.stands.iter().filter(|e| wanted(e.time)).collect();
    let shallow = effective_shallow(bare, &chosen)?;
    cut_history(bare, &shallow)?;
    let refs: String = chosen
        .iter()
        .flat_map(|e| {
            e.refs
                .iter()
                .map(|(name, id)| format!("create {REFS}/{}/{name} {id}\n", e.time))
        })
        .collect();
    // Scheitert, wenn ein Objekt fehlt.
    run(
        git(bare, Some(bare), None).args(["update-ref", "--stdin"]),
        Some(refs.as_bytes()),
    )?
    .ok()
    .map_err(|err| match err {
        BackupError::Git(text)
            if !super::command::is_out_of_space(&text) && !super::rehearsal::is_os_error(&text) =>
        {
            BackupError::Damaged(INDEX[0].into())
        }
        other => other,
    })?;
    Ok(())
}

/// Bestimmt die zulässigen Verlaufsgrenzen: Ein Commit aus `shallow` eines
/// älteren Stands darf den Verlauf keines anderen Stands abschneiden, der ihn
/// ohne diese Grenze erreicht.
fn effective_shallow(bare: &Path, chosen: &[&Entry]) -> Result<Vec<String>, BackupError> {
    let all: BTreeSet<String> = chosen
        .iter()
        .flat_map(|e| e.shallow.iter().cloned())
        .collect();
    if all.is_empty() || chosen.len() <= 1 {
        return Ok(all.into_iter().collect());
    }
    let mut groups: BTreeMap<BTreeSet<String>, Vec<&Entry>> = BTreeMap::new();
    for entry in chosen {
        groups
            .entry(entry.shallow.iter().cloned().collect())
            .or_default()
            .push(entry);
    }
    if groups.len() <= 1 {
        return Ok(all.into_iter().collect());
    }
    let mut forbidden = BTreeSet::new();
    for (group_shallow, entries) in &groups {
        if all.iter().all(|id| group_shallow.contains(id)) {
            continue;
        }
        let tips: String = entries
            .iter()
            .flat_map(|e| e.refs.values())
            .map(|id| format!("{id}\n"))
            .collect();
        if tips.is_empty() {
            continue;
        }
        cut_history(bare, &group_shallow.iter().cloned().collect::<Vec<_>>())?;
        let out = run(
            git(bare, Some(bare), None).args(["rev-list", "--stdin"]),
            Some(tips.as_bytes()),
        )?;
        let list = match out.ok() {
            Ok(list) => list,
            Err(BackupError::Git(text))
                if super::command::is_out_of_space(&text)
                    || super::rehearsal::is_os_error(&text) =>
            {
                return Err(BackupError::Git(text));
            }
            // Ein fehlendes Objekt verhindert die Prüfung: Verlauf nicht abschneiden.
            Err(_) => return Ok(Vec::new()),
        };
        for id in list.lines() {
            if all.contains(id) && !group_shallow.contains(id) {
                forbidden.insert(id.to_string());
            }
        }
    }
    Ok(all.difference(&forbidden).cloned().collect())
}

/// Setzt alles zusammen, für eine Probe.
pub(super) fn unpack_all(dir: &Path, key: &Key, bare: &Path) -> Result<(), BackupError> {
    // Auch die Listen lesen: Ohne sie ließe sich nichts mehr dazusichern.
    let index = read_index(dir, key)?;
    for part in &index.parts {
        objects_in(dir, *part, key)?;
    }
    unpack(dir, &index, key, bare, |_| true)
}

/// Fasst alle Teile zu einem zusammen und lässt weg, was kein Stand mehr braucht.
fn condense(dir: &Path, mut index: Index, key: &Key, work: &Path) -> Result<(), BackupError> {
    let bare = work.join("alles.git");
    unpack(dir, &index, key, &bare, |_| true)?;
    // Je gekürztem Verlauf für sich: Sonst endete auch ein vollständiger Stand
    // dort, wo ein früherer gekürzt war, und seine alten Commits gingen verloren.
    let mut groups: BTreeMap<&[String], Vec<Entry>> = BTreeMap::new();
    for entry in &index.stands {
        groups
            .entry(&entry.shallow)
            .or_default()
            .push(entry.clone());
    }
    let mut needed = BTreeSet::new();
    for (shallow, stands) in &groups {
        cut_history(&bare, shallow)?;
        needed.extend(objects_of(&bare, stands)?);
    }
    let ids: Vec<String> = needed.into_iter().collect();
    let part = index.next;
    write_part(&bare, &ids, dir, part, key)?;
    index.next += 1;
    index.parts = vec![part];
    index.dropped = 0;
    write_index(dir, &index, key)
}

/// Stellt einen Stand in einem neuen Ordner her, wie [`super::restore`].
pub fn restore_sealed(dir: &Path, key: &Key, time: i64, dest: &Path) -> Result<(), BackupError> {
    with_path_lock(&lock_of(dir), || restore_now(dir, key, time, dest))
}

fn restore_now(dir: &Path, key: &Key, time: i64, dest: &Path) -> Result<(), BackupError> {
    let index = read_index(dir, key)?;
    let meta = index
        .stands
        .iter()
        .find(|e| e.time == time)
        .map(|e| e.meta.clone())
        .ok_or(BackupError::UnknownStand)?;
    settle(dest, |work, root| {
        let bare = work.join("stand.git");
        unpack(dir, &index, key, &bare, |t| t == time)?;
        rebuild(&bare, time, &meta, root)
    })
}

fn saved_from_index(dir: PathBuf, index: Index) -> SavedProject {
    SavedProject {
        bytes: size_of(&dir),
        stands: index
            .stands
            .iter()
            .rev()
            .map(|e| public(e.time, &e.meta))
            .collect(),
        name: index.name,
        path: index.path,
        encrypted: true,
        damaged: set_aside_name(&dir),
        dir,
    }
}

/// Lädt genau eine geschützte Sicherung. `None`, wenn dort kein Ordner liegt.
pub fn sealed_project(dir: &Path, key: &Key) -> Result<Option<SavedProject>, BackupError> {
    let folder = dir.parent().unwrap_or(dir);
    if !folder.is_dir() {
        return Err(BackupError::FolderMissing(folder.display().to_string()));
    }
    if !dir.is_dir() {
        return Ok(None);
    }
    let index = read_index(dir, key)?;
    Ok(Some(saved_from_index(dir.to_path_buf(), index)))
}

/// Geschützte Sicherungen im Ordner, die sich mit `keys` öffnen lassen, und wie
/// viele verschlossen sind. Beschädigte fehlen, andere Lesefehler werden gemeldet.
pub fn sealed_projects(
    folder: &Path,
    keys: &[Key],
) -> Result<(Vec<SavedProject>, usize), BackupError> {
    let entries = fs::read_dir(folder)
        .map_err(|_| BackupError::FolderMissing(folder.display().to_string()))?;
    let (mut list, mut locked) = (Vec::new(), 0);
    for dir in entries.flatten().map(|e| e.path()) {
        if !dir.is_dir() {
            continue;
        }
        let Some(name) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let Some((id, _)) = name.split_once('-') else {
            continue;
        };
        if !is_id(id) {
            continue;
        }
        let has_index = index_state(&dir).map_err(|e| reading(&dir, INDEX[0], &e))?;
        if !has_index {
            continue;
        }
        let Some(key) = keys.iter().find(|k| k.id() == id) else {
            locked += 1;
            continue;
        };
        let index = match read_index(&dir, key) {
            Ok(index) => index,
            Err(BackupError::Damaged(_)) => continue,
            Err(err) => return Err(err),
        };
        list.push(saved_from_index(dir, index));
    }
    list.sort_by_key(|p| p.name.to_lowercase());
    Ok((list, locked))
}

/// Ergebnis von [`seal_folder`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Sealing {
    pub done: usize,
    /// Was unverschlüsselt liegen blieb, mit Grund.
    pub failed: Vec<(String, BackupError)>,
}

fn open_dirs(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|dir| info(dir).is_some())
        .collect()
}

/// Wie viele Sicherungen im Ordner noch jeder lesen kann.
pub fn unsealed(folder: &Path) -> usize {
    let days = fs::read_dir(folder.join(DAILY_FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .count();
    open_dirs(folder).len() + days
}

/// Verschlüsselt, was im Ordner noch offen liegt. Die offene Fassung geht erst,
/// wenn sich die neue vollständig zurücklesen ließ.
pub fn seal_folder(folder: &Path, key: &Key, work: &Path) -> Result<Sealing, BackupError> {
    if !folder.is_dir() {
        return Err(BackupError::FolderMissing(folder.display().to_string()));
    }
    let mut out = Sealing::default();
    for open in open_dirs(folder) {
        let Some(info) = info(&open) else { continue };
        match seal_one(&open, &info.name, &info.path, folder, key, work) {
            Ok(()) => out.done += 1,
            Err(e) => out.failed.push((info.name, e)),
        }
    }
    match seal_daily(folder, key) {
        Ok(count) => out.done += count,
        Err(e) => out.failed.push((DAILY_FOLDER.into(), e)),
    }
    Ok(out)
}

fn seal_one(
    open: &Path,
    name: &str,
    path: &Path,
    folder: &Path,
    key: &Key,
    work: &Path,
) -> Result<(), BackupError> {
    let mut dir = sealed_dir(folder, path, key);
    if set_aside_name(open) {
        // Beiseitegelegtes bleibt für sich, es kann Lücken haben.
        let old = open.to_string_lossy();
        dir = sealed_dir(folder, Path::new(old.as_ref()), key);
    }
    with_path_lock(&lock_of(open), || {
        with_path_lock(&lock_of(&dir), || {
            let mut index = match holds_index(&dir) {
                true => read_index(&dir, key)?,
                false => Index::new(name, path),
            };
            let old = read_stands(open)?;
            // Einen Stand mit unlesbarer Beschreibung nicht stillschweigend verlieren.
            if old.len() != count_stands(open)? {
                return Err(BackupError::Damaged(name.into()));
            }
            let mut fresh = Vec::new();
            for (time, meta) in old {
                match index.stands.iter().find(|e| e.time == time) {
                    None => fresh.push((time, meta)),
                    Some(known) if known.meta == meta => {}
                    Some(_) => return Err(BackupError::Occupied(dir.display().to_string())),
                }
            }
            if !fresh.is_empty() {
                fs::create_dir_all(&dir)?;
                take_over(open, fresh, &dir, &mut index, key)?;
            }
            if !index.stands.is_empty() {
                let work = work_dir(work)?;
                let bare = work.path().join("probe.git");
                unpack_all(&dir, key, &bare)?;
                super::rehearsal::check(&bare)?;
            }
            fs::remove_dir_all(open)?;
            Ok(())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(dir: &Path, args: &[&str]) -> String {
        let mut cmd = git(dir, None, None);
        for role in ["AUTHOR", "COMMITTER"] {
            cmd.env(format!("GIT_{role}_NAME"), "Ada")
                .env(format!("GIT_{role}_EMAIL"), "ada@example.org");
        }
        run(cmd.args(args), None)
            .unwrap()
            .ok()
            .unwrap()
            .trim()
            .into()
    }

    #[test]
    fn zusammenfassen_verliert_nach_einem_gekuerzten_verlauf_nichts() {
        let lab = tempfile::tempdir().unwrap();
        let at = |name: &str| lab.path().join(name);
        for name in ["herkunft", "sicherung", "arbeit"] {
            fs::create_dir(at(name)).unwrap();
        }
        call(&at("herkunft"), &["init", "-q", "-b", "main"]);
        for n in 0..4 {
            fs::write(at("herkunft").join("a.txt"), format!("{n}\n")).unwrap();
            call(&at("herkunft"), &["add", "-A"]);
            call(&at("herkunft"), &["commit", "-q", "-m", "x"]);
        }
        let project = at("projekt");
        let url = format!("file:///{}", at("herkunft").display()).replace('\\', "/");
        let url = url.replace("file:////", "file:///");
        call(
            lab.path(),
            &["clone", "-q", "--depth", "1", &url, "projekt"],
        );
        let key = Key::generate();
        let save = |now| {
            back_up_sealed(&project, "P", &at("sicherung"), now, &key, &at("arbeit")).unwrap()
        };
        assert!(save(1000).created);
        call(&project, &["fetch", "-q", "--unshallow"]);
        fs::write(project.join("b.txt"), "b\n").unwrap();
        assert!(save(2000).created);

        let dir = sealed_dir(&at("sicherung"), &project, &key);
        let index = read_index(&dir, &key).unwrap();
        assert_eq!(index.parts, [1, 2]);
        condense(&dir, index, &key, &at("arbeit")).unwrap();
        assert_eq!(read_index(&dir, &key).unwrap().parts, [3]);
        assert!(!part_file(&dir, 1, "pack").exists());
        for (time, commits) in [(1000, "1"), (2000, "4")] {
            let dest = at(&format!("zurueck-{time}"));
            restore_sealed(&dir, &key, time, &dest).unwrap();
            assert_eq!(call(&dest, &["rev-list", "--count", "HEAD"]), commits);
            call(&dest, &["fsck", "--full"]);
        }
    }

    #[test]
    fn reading_stuft_nur_echte_datenfehler_als_beschaedigt_ein() {
        let lab = tempfile::tempdir().unwrap();
        let folder = lab.path().join("sicherung");
        let dir = folder.join("proj");
        fs::create_dir_all(&dir).unwrap();

        for kind in [
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::NotFound,
            io::ErrorKind::Interrupted,
            io::ErrorKind::WouldBlock,
            io::ErrorKind::Other,
        ] {
            let err = io::Error::from(kind);
            assert!(
                matches!(reading(&dir, "verzeichnis.age", &err), BackupError::Io(_)),
                "{kind:?}"
            );
        }
        for kind in [io::ErrorKind::InvalidData, io::ErrorKind::UnexpectedEof] {
            let err = io::Error::from(kind);
            assert_eq!(
                reading(&dir, "verzeichnis.age", &err),
                BackupError::Damaged("verzeichnis.age".into())
            );
        }
        assert_eq!(
            reading_part(
                &dir,
                "000001.pack.age",
                &io::Error::from(io::ErrorKind::NotFound)
            ),
            BackupError::Damaged("000001.pack.age".into())
        );
        assert!(matches!(
            reading_part(
                &dir,
                "000001.pack.age",
                &io::Error::from(io::ErrorKind::PermissionDenied)
            ),
            BackupError::Io(_)
        ));
    }

    #[test]
    fn neuere_version_wird_nie_geschluckt_oder_als_beschaedigt_gemeldet() {
        let lab = tempfile::tempdir().unwrap();
        let folder = lab.path().join("sicherung");
        let key = Key::generate();
        let dir = sealed_dir(&folder, Path::new("/projekt"), &key);
        fs::create_dir_all(&dir).unwrap();
        let mut index = Index::new("P", Path::new("/projekt"));
        index.version = VERSION + 1;
        write_index(&dir, &index, &key).unwrap();

        let err = sealed_projects(&folder, std::slice::from_ref(&key)).unwrap_err();
        assert!(matches!(err, BackupError::Io(_)), "{err:?}");
        let err = sealed_project(&dir, &key).unwrap_err();
        assert!(matches!(err, BackupError::Io(_)), "{err:?}");
    }

    #[test]
    fn effective_shallow_kuerzt_keinen_vollstaendigen_stand() {
        let lab = tempfile::tempdir().unwrap();
        let at = |name: &str| lab.path().join(name);
        for name in ["herkunft", "sicherung", "arbeit"] {
            fs::create_dir(at(name)).unwrap();
        }
        call(&at("herkunft"), &["init", "-q", "-b", "main"]);
        for n in 0..3 {
            fs::write(at("herkunft").join("a.txt"), format!("{n}\n")).unwrap();
            call(&at("herkunft"), &["add", "-A"]);
            call(&at("herkunft"), &["commit", "-q", "-m", "x"]);
        }
        let project = at("projekt");
        let url = format!("file:///{}", at("herkunft").display()).replace('\\', "/");
        let url = url.replace("file:////", "file:///");
        call(
            lab.path(),
            &["clone", "-q", "--depth", "1", &url, "projekt"],
        );
        let key = Key::generate();
        let save = |now| {
            back_up_sealed(&project, "P", &at("sicherung"), now, &key, &at("arbeit")).unwrap()
        };
        assert!(save(1000).created);
        call(&project, &["fetch", "-q", "--unshallow"]);
        fs::write(project.join("b.txt"), "b\n").unwrap();
        assert!(save(2000).created);

        let dir = sealed_dir(&at("sicherung"), &project, &key);
        let bare = at("probe.git");
        unpack_all(&dir, &key, &bare).unwrap();
        assert!(
            !bare.join("shallow").exists(),
            "vollständiger Stand darf nicht hinter altem shallow versteckt werden"
        );
        super::super::rehearsal::check(&bare).unwrap();
    }
}
