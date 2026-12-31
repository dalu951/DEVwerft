//! Releases aus Conventional Commits: nächste Version bestimmen, Changelog
//! schreiben, Versionsnummern anheben, committen und taggen. Alles lokal.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use thiserror::Error;

use super::changelog::{self, FILE as CHANGELOG};
use super::ecosystem::SKIP;
use crate::git::{ChangeKind, CommitMessage, GitError, Repo};

/// Ab so vielen Commits seit dem letzten Release wird eines vorgeschlagen.
pub const RELEASE_AFTER_COMMITS: usize = 10;
#[derive(Debug, Error)]
pub enum ReleaseError {
    #[error("Seit {0} gibt es keine neuen Commits")]
    NothingToRelease(String),
    #[error(
        "Das Arbeitsverzeichnis hat ungesicherte Änderungen. Bitte erst committen oder verwerfen."
    )]
    DirtyWorktree,
    #[error("Der Stand hat sich geändert (erwartet {expected}, jetzt {actual}). Bitte neu prüfen.")]
    Outdated { expected: String, actual: String },
    #[error("Datei {0} konnte nicht geschrieben werden: {1}")]
    Io(String, String),
    #[error(transparent)]
    Git(#[from] GitError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// `1.2.3` oder `v1.2.3`; Vorabversionen (`-rc.1`) zählen nicht als Release.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let mut parts = text.split('.');
        let version = Self {
            major: parts.next()?.parse().ok()?,
            minor: parts.next()?.parse().ok()?,
            patch: parts.next()?.parse().ok()?,
        };
        parts.next().is_none().then_some(version)
    }

    /// Welche Stelle sich von hier zu `later` ändert.
    fn step_to(self, later: Self) -> Bump {
        match () {
            () if self.major != later.major => Bump::Major,
            () if self.minor != later.minor => Bump::Minor,
            () => Bump::Patch,
        }
    }

    fn bump(self, bump: Bump) -> Self {
        match bump {
            // Vor 1.0 heben inkompatible Änderungen nur die zweite Stelle (SemVer-Konvention).
            Bump::Major if self.major == 0 => Self {
                minor: self.minor + 1,
                patch: 0,
                ..self
            },
            Bump::Major => Self {
                major: self.major + 1,
                minor: 0,
                patch: 0,
            },
            Bump::Minor => Self {
                minor: self.minor + 1,
                patch: 0,
                ..self
            },
            Bump::Patch => Self {
                patch: self.patch + 1,
                ..self
            },
        }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bump {
    Major,
    Minor,
    Patch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeGroup {
    Breaking,
    Security,
    Features,
    Fixes,
    Performance,
    Other,
}

impl ChangeGroup {
    pub(super) const ALL: [Self; 6] = [
        Self::Breaking,
        Self::Security,
        Self::Features,
        Self::Fixes,
        Self::Performance,
        Self::Other,
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Security => "Sicherheit",
            Self::Breaking => "Achtung: nicht abwärtskompatibel",
            Self::Features => "Neue Funktionen",
            Self::Fixes => "Fehlerbehebungen",
            Self::Performance => "Leistung",
            Self::Other => "Weitere Änderungen",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeEntry {
    pub group: ChangeGroup,
    pub scope: Option<String>,
    pub text: String,
    pub commit: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReleasePlan {
    /// Letzter Release-Tag, falls es schon einen gibt.
    pub previous: Option<String>,
    pub version: String,
    pub tag: String,
    pub bump: Option<Bump>,
    pub entries: Vec<ChangeEntry>,
    /// Neuer Abschnitt für das Changelog (Markdown).
    pub notes: String,
    /// Dateien, die geändert oder angelegt werden.
    pub files: Vec<String>,
    /// Commit, auf dem der Plan beruht.
    pub head: String,
    /// Nummer und Text stehen schon im Projekt, es fehlt nur noch der Tag.
    pub prepared: Option<Prepared>,
}

/// Eine vorbereitete, noch nicht veröffentlichte Version (ADR-0160).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Prepared {
    /// Der Commit, mit dem Nummer und Text ins Projekt kamen. Er bekommt den Tag.
    pub commit: String,
    /// So viele Commits kamen danach. Sie gehören zur nächsten Version.
    pub later: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReleaseOutcome {
    pub tag: String,
    pub commit: String,
    pub files: Vec<String>,
}

/// Der höchste Versions-Tag im Repository.
pub fn latest_release_tag(repo: &Repo) -> Result<Option<String>, GitError> {
    Ok(repo
        .tags()?
        .into_iter()
        .filter_map(|tag| Version::parse(&tag.name).map(|v| (v, tag.name)))
        .max_by(|(a, _), (b, _)| a.cmp(b))
        .map(|(_, name)| name))
}

/// Bestimmt das nächste Release. `date` im Format `JJJJ-MM-TT`.
pub fn plan_release(repo: &Repo, date: &str) -> Result<ReleasePlan, ReleaseError> {
    plan_with(repo, date, &[])
}

/// Wie [`plan_release`], mit Einträgen, die kein Commit nennt.
pub(super) fn plan_with(
    repo: &Repo,
    date: &str,
    extra: &[ChangeEntry],
) -> Result<ReleasePlan, ReleaseError> {
    let root = repo.info()?.root;
    let previous = repo
        .tags()?
        .into_iter()
        .filter_map(|tag| Version::parse(&tag.name).map(|v| (v, tag)))
        .max_by(|(a, _), (b, _)| a.cmp(b));

    let messages = repo.messages_since(previous.as_ref().map(|(_, t)| t.commit.as_str()))?;
    let head = messages.first().map(|m| m.id.clone()).ok_or_else(|| {
        ReleaseError::NothingToRelease(
            previous
                .as_ref()
                .map(|(_, t)| t.name.clone())
                .unwrap_or_else(|| "dem Anfang".to_string()),
        )
    })?;
    let parsed: Vec<Parsed> = messages.iter().filter_map(parse_commit).collect();
    let log = fs::read_to_string(root.join(CHANGELOG)).unwrap_or_default();

    let manifests = find_version_files(&root);
    let (version, bump, old_version) = match &previous {
        Some((last, _)) => {
            // Steht im Changelog schon eine neuere Version, hat ein Mensch sie so gewollt.
            match changelog::newest(&log).filter(|v| v > last) {
                Some(named) => (named, Some(last.step_to(named)), Some(*last)),
                None => {
                    let bump = parsed.iter().map(|p| p.bump).min().unwrap_or(Bump::Patch);
                    (last.bump(bump), Some(bump), Some(*last))
                }
            }
        }
        None => {
            // Erstes Release: die Version aus dem Manifest übernehmen.
            let current = manifests
                .iter()
                .filter_map(|f| f.version)
                .min()
                .unwrap_or(Version {
                    major: 0,
                    minor: 1,
                    patch: 0,
                });
            (current, None, None)
        }
    };

    let tag_prefix = previous
        .as_ref()
        .map(|(_, t)| if t.name.starts_with('v') { "v" } else { "" })
        .unwrap_or("v");
    let mut entries: Vec<ChangeEntry> = parsed.into_iter().filter_map(|p| p.entry).collect();
    entries.extend_from_slice(extra);
    entries.sort_by_key(|e| e.group);

    // Einen vorhandenen Abschnitt hat ein Mensch geschrieben oder schon geprüft.
    let written = changelog::section_text(&log, version);
    let stale: Vec<&Manifest> = manifests
        .iter()
        .filter(|m| old_version.is_some() && m.version == old_version)
        .collect();
    let prepared = match old_version {
        Some(_) if written.is_some() && stale.is_empty() => {
            let named: Vec<&Manifest> = manifests
                .iter()
                .filter(|m| m.version == Some(version))
                .collect();
            find_prepared(repo, &root, version, &named, &messages)?
        }
        _ => None,
    };

    let mut files: Vec<String> = stale
        .iter()
        .flat_map(|m| m.touched())
        .map(|p| relative(&root, &p))
        .collect();
    if written.is_none() {
        files.push(CHANGELOG.to_string());
    }
    files.sort();
    files.dedup();

    Ok(ReleasePlan {
        previous: previous.map(|(_, t)| t.name),
        notes: written.unwrap_or_else(|| changelog::render(&version, date, &entries)),
        tag: format!("{tag_prefix}{version}"),
        version: version.to_string(),
        bump,
        entries,
        files,
        head,
        prepared,
    })
}

/// Sucht den Commit, mit dem Nummer und Text ins Projekt kamen, egal wie der
/// Vorschlag zusammengeführt wurde. Spätere Commits stehen nicht im Text.
fn find_prepared(
    repo: &Repo,
    root: &Path,
    version: Version,
    named: &[&Manifest],
    messages: &[CommitMessage],
) -> Result<Option<Prepared>, ReleaseError> {
    let section = |read: &dyn Fn(&str) -> Option<String>| {
        read(CHANGELOG).and_then(|text| changelog::section_text(&text, version))
    };
    let mut wanted = None;
    let commit = repo.oldest_with(|read| {
        let text = section(read);
        let same = text.is_some() && text == *wanted.get_or_insert_with(|| text.clone());
        same && named.iter().all(|m| {
            read(&relative(root, &m.path))
                .and_then(|text| m.kind.version_in(&text))
                .is_some_and(|found| found == version)
        })
    })?;
    // Steht er nur im Arbeitsordner, ist noch nichts vorbereitet.
    Ok(commit.and_then(|commit| {
        let later = messages.iter().position(|m| m.id == commit)?;
        Some(Prepared { commit, later })
    }))
}

/// Führt einen Plan aus: Changelog und Versionen schreiben, committen, taggen.
/// Ist die Version schon vorbereitet, fehlt nur der Tag.
/// `expected_tag` schützt davor, einen veralteten Plan auszuführen.
pub fn create_release(
    repo: &Repo,
    expected_tag: &str,
    date: &str,
) -> Result<ReleaseOutcome, ReleaseError> {
    let dirty = repo
        .status()?
        .iter()
        .any(|c| c.staged.is_some() || c.unstaged.is_some_and(|k| k != ChangeKind::Untracked));
    if dirty {
        return Err(ReleaseError::DirtyWorktree);
    }
    let plan = plan_release(repo, date)?;
    if plan.tag != expected_tag {
        return Err(ReleaseError::Outdated {
            expected: expected_tag.to_string(),
            actual: plan.tag,
        });
    }
    let commit = match &plan.prepared {
        Some(ready) => ready.commit.clone(),
        None => {
            write_release(repo, &plan)?;
            if plan.files.is_empty() {
                plan.head.clone()
            } else {
                repo.commit(&format!("chore(release): {}", plan.tag))?
            }
        }
    };
    repo.create_tag_at(
        &plan.tag,
        &format!("{}\n\n{}", plan.tag, plan.notes),
        &commit,
    )?;
    Ok(ReleaseOutcome {
        tag: plan.tag,
        commit,
        files: plan.files,
    })
}

/// Schreibt Nummern und Changelog und merkt sie für den Commit vor.
pub(super) fn write_release(repo: &Repo, plan: &ReleasePlan) -> Result<(), ReleaseError> {
    let root = repo.info()?.root;
    let new = Version::parse(&plan.version).expect("selbst erzeugte Version");
    if let Some(old) = plan.previous.as_deref().and_then(Version::parse) {
        raise_numbers(&root, old, new)?;
    }
    if plan.files.iter().any(|f| f == CHANGELOG) {
        let path = root.join(CHANGELOG);
        let existing = fs::read_to_string(&path).unwrap_or_default();
        write_text(&path, &changelog::add(&existing, &plan.notes))?;
    }
    let paths: Vec<&str> = plan.files.iter().map(String::as_str).collect();
    if !paths.is_empty() {
        repo.stage(&paths)?;
    }
    Ok(())
}

/// Hebt überall `old` auf `new` an und nennt die geänderten Dateien.
fn raise_numbers(root: &Path, old: Version, new: Version) -> Result<Vec<String>, ReleaseError> {
    let mut files = Vec::new();
    for manifest in find_version_files(root)
        .into_iter()
        .filter(|m| m.version == Some(old) && old != new)
    {
        manifest.rewrite(old, new)?;
        files.extend(manifest.touched().iter().map(|p| relative(root, p)));
    }
    Ok(files)
}

/// Ergänzt eine schon geschriebene Version, die inzwischen vielleicht ein Mensch
/// überarbeitet hat. `None`, wenn ihr Abschnitt fehlt.
pub(super) fn extend_release(
    repo: &Repo,
    old: Version,
    new: Version,
    entries: &[ChangeEntry],
) -> Result<Option<()>, ReleaseError> {
    let root = repo.info()?.root;
    let path = root.join(CHANGELOG);
    let existing = fs::read_to_string(&path).unwrap_or_default();
    let Some(grown) = changelog::grow(&existing, old, new, entries) else {
        return Ok(None);
    };
    write_text(&path, &grown)?;
    let mut files = raise_numbers(&root, old, new)?;
    files.push(CHANGELOG.to_string());
    let paths: Vec<&str> = files.iter().map(String::as_str).collect();
    repo.stage(&paths)?;
    Ok(Some(()))
}

/// Die Version, die im Changelog eines Ordners oben steht.
pub(super) fn named_version(root: &Path) -> Option<Version> {
    changelog::newest(&fs::read_to_string(root.join(CHANGELOG)).ok()?)
}

/// Commits als Einträge, dazu wie viele zählen und wann der älteste sichtbare war.
pub(super) struct Digest {
    pub count: usize,
    pub entries: Vec<ChangeEntry>,
    pub oldest: Option<i64>,
}

pub(super) fn digest(messages: &[CommitMessage]) -> Digest {
    let mut all = Digest {
        count: 0,
        entries: Vec::new(),
        oldest: None,
    };
    for message in messages {
        let Some(parsed) = parse_commit(message) else {
            continue;
        };
        all.count += 1;
        if let Some(entry) = parsed.entry {
            if entry.group != ChangeGroup::Other {
                all.oldest = Some(all.oldest.map_or(message.time, |t| t.min(message.time)));
            }
            all.entries.push(entry);
        }
    }
    all.entries.sort_by_key(|e| e.group);
    all
}

fn write_text(path: &Path, text: &str) -> Result<(), ReleaseError> {
    fs::write(path, text).map_err(|e| ReleaseError::Io(CHANGELOG.into(), e.to_string()))
}

struct Parsed {
    bump: Bump,
    entry: Option<ChangeEntry>,
}

/// Liest eine Conventional-Commit-Nachricht. Merge- und Release-Commits zählen nicht.
fn parse_commit(commit: &CommitMessage) -> Option<Parsed> {
    let summary = commit.message.lines().next()?.trim();
    if summary.starts_with("Merge ") || summary.starts_with("chore(release)") {
        return None;
    }
    let short = commit.id.chars().take(7).collect::<String>();
    let breaking_footer = commit
        .message
        .lines()
        .any(|l| l.starts_with("BREAKING CHANGE:") || l.starts_with("BREAKING-CHANGE:"));

    let conventional = summary.split_once(": ").and_then(|(head, text)| {
        let bang = head.ends_with('!');
        let head = head.trim_end_matches('!');
        let (kind, scope) = match head.split_once('(') {
            Some((kind, scope)) => (kind, Some(scope.strip_suffix(')')?.to_string())),
            None => (head, None),
        };
        let valid = !kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphabetic());
        valid.then(|| {
            (
                kind.to_ascii_lowercase(),
                scope,
                text.trim().to_string(),
                bang,
            )
        })
    });

    let Some((kind, scope, text, bang)) = conventional else {
        return Some(Parsed {
            bump: Bump::Patch,
            entry: Some(ChangeEntry {
                group: if names_hole(summary) {
                    ChangeGroup::Security
                } else {
                    ChangeGroup::Other
                },
                scope: None,
                text: summary.to_string(),
                commit: short,
            }),
        });
    };
    let breaking = bang || breaking_footer;
    let marked = |scope: &String| matches!(scope.as_str(), "security" | "sicherheit");
    let secures = kind == "security" || scope.as_ref().is_some_and(marked) || names_hole(summary);
    // Steht schon in der Überschrift.
    let scope = scope.filter(|s| breaking || !marked(s));
    let (bump, group) = match kind.as_str() {
        _ if breaking => (Bump::Major, Some(ChangeGroup::Breaking)),
        "feat" if secures => (Bump::Minor, Some(ChangeGroup::Security)),
        "security" | "fix" | "chore" | "build" | "refactor" if secures => {
            (Bump::Patch, Some(ChangeGroup::Security))
        }
        "feat" => (Bump::Minor, Some(ChangeGroup::Features)),
        "fix" => (Bump::Patch, Some(ChangeGroup::Fixes)),
        "perf" => (Bump::Patch, Some(ChangeGroup::Performance)),
        "docs" | "refactor" | "revert" => (Bump::Patch, Some(ChangeGroup::Other)),
        // chore, ci, test, build, style: zählen, erscheinen aber nicht im Changelog.
        _ => (Bump::Patch, None),
    };
    Some(Parsed {
        bump,
        entry: group.map(|group| ChangeEntry {
            group,
            scope,
            text,
            commit: short,
        }),
    })
}

/// Nennt die Zusammenfassung eine bekannte Sicherheitslücke?
fn names_hole(summary: &str) -> bool {
    ["CVE-", "GHSA-"].iter().any(|id| summary.contains(id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManifestKind {
    Cargo,
    PackageJson,
    TauriConf,
}

impl ManifestKind {
    fn version_in(self, text: &str) -> Option<Version> {
        let version = match self {
            Self::Cargo => cargo_version(text).1,
            Self::PackageJson | Self::TauriConf => serde_json::from_str::<serde_json::Value>(text)
                .ok()
                .and_then(|v| Some(v.get("version")?.as_str()?.to_string())),
        };
        version.as_deref().and_then(Version::parse)
    }
}

#[derive(Debug, Clone)]
struct Manifest {
    path: PathBuf,
    kind: ManifestKind,
    version: Option<Version>,
    /// Paketname (Cargo), um die Sperrdatei mitzuziehen.
    name: Option<String>,
}

impl Manifest {
    /// Diese Datei und ihre Sperrdatei, falls sie mitgeändert wird.
    fn touched(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.path.clone()];
        let dir = self.path.parent().unwrap_or(Path::new(""));
        match self.kind {
            ManifestKind::Cargo => {
                if let Some(lock) = find_upwards(dir, "Cargo.lock") {
                    paths.push(lock);
                }
            }
            ManifestKind::PackageJson => {
                let lock = dir.join("package-lock.json");
                if lock.is_file() {
                    paths.push(lock);
                }
            }
            ManifestKind::TauriConf => {}
        }
        paths
    }

    fn rewrite(&self, old: Version, new: Version) -> Result<(), ReleaseError> {
        let (old, new) = (old.to_string(), new.to_string());
        let io =
            |p: &Path, e: std::io::Error| ReleaseError::Io(p.display().to_string(), e.to_string());
        let text = fs::read_to_string(&self.path).map_err(|e| io(&self.path, e))?;
        let updated = match self.kind {
            ManifestKind::Cargo => replace_cargo_version(&text, &old, &new),
            ManifestKind::PackageJson | ManifestKind::TauriConf => {
                replace_json_versions(&text, &old, &new, 1)
            }
        };
        fs::write(&self.path, updated).map_err(|e| io(&self.path, e))?;

        let dir = self.path.parent().unwrap_or(Path::new(""));
        match self.kind {
            ManifestKind::Cargo => {
                if let (Some(lock), Some(name)) = (find_upwards(dir, "Cargo.lock"), &self.name) {
                    let text = fs::read_to_string(&lock).map_err(|e| io(&lock, e))?;
                    let updated = changelog::with_endings(&text, |text| {
                        replace_cargo_lock(text, name, &old, &new)
                    });
                    fs::write(&lock, updated).map_err(|e| io(&lock, e))?;
                }
            }
            ManifestKind::PackageJson => {
                let lock = dir.join("package-lock.json");
                if let Ok(text) = fs::read_to_string(&lock) {
                    // Oberste Ebene und packages[""] tragen die eigene Version.
                    fs::write(&lock, replace_json_versions(&text, &old, &new, 2))
                        .map_err(|e| io(&lock, e))?;
                }
            }
            ManifestKind::TauriConf => {}
        }
        Ok(())
    }
}

fn find_version_files(root: &Path) -> Vec<Manifest> {
    let mut out = Vec::new();
    collect_manifests(root, 0, &mut out);
    out
}

fn collect_manifests(dir: &Path, depth: usize, out: &mut Vec<Manifest>) {
    let cargo = dir.join("Cargo.toml");
    if let Ok(text) = fs::read_to_string(&cargo) {
        out.push(Manifest {
            path: cargo,
            kind: ManifestKind::Cargo,
            version: ManifestKind::Cargo.version_in(&text),
            name: cargo_version(&text).0,
        });
    }
    for (file, kind) in [
        ("package.json", ManifestKind::PackageJson),
        ("tauri.conf.json", ManifestKind::TauriConf),
    ] {
        let path = dir.join(file);
        if let Ok(text) = fs::read_to_string(&path) {
            out.push(Manifest {
                path,
                kind,
                version: kind.version_in(&text),
                name: None,
            });
        }
    }
    if depth >= 3 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIP.contains(&name.as_ref())
        })
        .map(|e| e.path())
        .collect();
    dirs.sort();
    for sub in dirs {
        collect_manifests(&sub, depth + 1, out);
    }
}

/// Name und Version aus `[package]` bzw. `[workspace.package]`.
fn cargo_version(text: &str) -> (Option<String>, Option<String>) {
    let mut section = "";
    let (mut name, mut version) = (None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            section = line;
            continue;
        }
        if section != "[package]" && section != "[workspace.package]" {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim();
            if !value.starts_with('"') {
                continue; // z. B. version.workspace = true
            }
            let value = value.trim_matches('"').to_string();
            match key.trim() {
                "name" if section == "[package]" => name = Some(value),
                "version" if version.is_none() => version = Some(value),
                _ => {}
            }
        }
    }
    (name, version)
}

fn replace_cargo_version(text: &str, old: &str, new: &str) -> String {
    let mut section = String::new();
    let mut done = false;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed.to_string();
        }
        let in_package = section == "[package]" || section == "[workspace.package]";
        let is_version = trimmed
            .split_once('=')
            .is_some_and(|(k, v)| k.trim() == "version" && v.trim() == format!("\"{old}\""));
        if !done && in_package && is_version {
            out.push_str(&line.replacen(&format!("\"{old}\""), &format!("\"{new}\""), 1));
            done = true;
        } else {
            out.push_str(line);
        }
    }
    out
}

fn replace_cargo_lock(text: &str, name: &str, old: &str, new: &str) -> String {
    let needle = format!("name = \"{name}\"\nversion = \"{old}\"\n");
    let mut out = String::with_capacity(text.len());
    for (i, block) in text.split("[[package]]").enumerate() {
        if i > 0 {
            out.push_str("[[package]]");
        }
        // Eigene Crates haben keine `source`.
        if block.contains(&needle) && !block.contains("\nsource = ") {
            out.push_str(&block.replacen(
                &needle,
                &format!("name = \"{name}\"\nversion = \"{new}\"\n"),
                1,
            ));
        } else {
            out.push_str(block);
        }
    }
    out
}

/// Ersetzt die ersten `limit` Vorkommen von `"version": "<old>"`.
fn replace_json_versions(text: &str, old: &str, new: &str, limit: usize) -> String {
    let re = regex::Regex::new(&format!(r#""version"(\s*):(\s*)"{}""#, regex::escape(old)))
        .expect("gültiges Muster");
    re.replacen(text, limit, format!(r#""version"${{1}}:${{2}}"{new}""#))
        .into_owned()
}

fn find_upwards(start: &Path, file: &str) -> Option<PathBuf> {
    start
        .ancestors()
        .take(4)
        .map(|dir| dir.join(file))
        .find(|p| p.is_file())
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(text: &str) -> CommitMessage {
        CommitMessage {
            id: "abcdef1234".into(),
            message: text.into(),
            time: 0,
        }
    }

    #[test]
    fn versionen_werden_gelesen_und_angehoben() {
        let v = Version::parse("v1.4.2").unwrap();
        assert_eq!(v.bump(Bump::Patch).to_string(), "1.4.3");
        assert_eq!(v.bump(Bump::Minor).to_string(), "1.5.0");
        assert_eq!(v.bump(Bump::Major).to_string(), "2.0.0");
        assert_eq!(
            Version::parse("0.3.1")
                .unwrap()
                .bump(Bump::Major)
                .to_string(),
            "0.4.0"
        );
        assert!(Version::parse("1.0.0-rc.1").is_none());
        assert!(Version::parse("latest").is_none());
    }

    #[test]
    fn conventional_commits_werden_eingeordnet() {
        let feat = parse_commit(&msg("feat(git): Push über HTTPS")).unwrap();
        assert_eq!(feat.bump, Bump::Minor);
        let entry = feat.entry.unwrap();
        assert_eq!(entry.group, ChangeGroup::Features);
        assert_eq!(entry.scope.as_deref(), Some("git"));
        assert_eq!(entry.commit, "abcdef1");

        let bang = parse_commit(&msg("fix!: Format geändert")).unwrap();
        assert_eq!(bang.bump, Bump::Major);
        let footer = parse_commit(&msg("refactor: neu\n\nBREAKING CHANGE: alte API weg")).unwrap();
        assert_eq!(footer.entry.unwrap().group, ChangeGroup::Breaking);

        let chore = parse_commit(&msg("chore(deps): Updates")).unwrap();
        assert_eq!(chore.bump, Bump::Patch);
        assert!(chore.entry.is_none());

        let frei = parse_commit(&msg("Tippfehler korrigiert")).unwrap();
        assert_eq!(frei.entry.unwrap().group, ChangeGroup::Other);

        assert!(parse_commit(&msg("Merge pull request #3 from x/y")).is_none());
        assert!(parse_commit(&msg("chore(release): v1.0.0")).is_none());
    }

    #[test]
    fn sicherheit_steht_in_einer_eigenen_gruppe() {
        for text in [
            "fix(security): Eingaben prüfen",
            "security: Eingaben prüfen",
            "chore(deps): lodash, schließt CVE-2026-1234",
            "Lücke GHSA-abcd-1234 geschlossen",
        ] {
            let entry = parse_commit(&msg(text)).unwrap().entry.unwrap();
            assert_eq!(entry.group, ChangeGroup::Security, "{text}");
            assert_ne!(entry.scope.as_deref(), Some("security"), "{text}");
        }
        let entry = parse_commit(&msg("docs: Seite über Sicherheit")).unwrap();
        assert_eq!(entry.entry.unwrap().group, ChangeGroup::Other);
    }

    #[test]
    fn cargo_toml_nur_im_package_abschnitt() {
        let text = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nfoo = { version = \"0.1.0\" }\n";
        assert_eq!(
            cargo_version(text),
            (Some("app".into()), Some("0.1.0".into()))
        );
        let out = replace_cargo_version(text, "0.1.0", "0.2.0");
        assert!(out.contains("[package]\nname = \"app\"\nversion = \"0.2.0\"\n"));
        assert!(out.contains("foo = { version = \"0.1.0\" }"));
        let ws = "[package]\nname = \"x\"\nversion.workspace = true\n";
        assert_eq!(cargo_version(ws).1, None);
    }

    #[test]
    fn sperrdateien_ziehen_mit() {
        let lock = "[[package]]\nname = \"app\"\nversion = \"0.1.0\"\ndependencies = []\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nsource = \"registry+x\"\n";
        let out = replace_cargo_lock(lock, "app", "0.1.0", "0.2.0");
        assert_eq!(out.matches("version = \"0.2.0\"").count(), 1);
        assert!(out.contains("version = \"0.1.0\"\nsource"));

        let json = "{\n  \"name\": \"shop\",\n  \"version\": \"1.0.0\",\n  \"packages\": {\n    \"\": {\"version\": \"1.0.0\"},\n    \"node_modules/x\": {\"version\": \"1.0.0\"}\n  }\n}";
        let out = replace_json_versions(json, "1.0.0", "1.1.0", 2);
        assert_eq!(out.matches("1.1.0").count(), 2);
        assert!(out.contains("\"node_modules/x\": {\"version\": \"1.0.0\"}"));
    }
}
