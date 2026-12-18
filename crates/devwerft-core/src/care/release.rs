//! Releases aus Conventional Commits: nächste Version bestimmen, Changelog
//! schreiben, Versionsnummern anheben, committen und taggen. Alles lokal.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use thiserror::Error;

use super::ecosystem::SKIP;
use crate::git::{ChangeKind, CommitMessage, GitError, Repo};

const CHANGELOG: &str = "CHANGELOG.md";
const CHANGELOG_HEADER: &str = "# Changelog\n\nAlle nennenswerten Änderungen an diesem Projekt. Erzeugt von Devwerft aus den Commit-Nachrichten.\n";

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
    Features,
    Fixes,
    Performance,
    Other,
}

impl ChangeGroup {
    fn title(self) -> &'static str {
        match self {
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

    let manifests = find_version_files(&root);
    let (version, bump, old_version) = match &previous {
        Some((last, _)) => {
            let bump = parsed.iter().map(|p| p.bump).min().unwrap_or(Bump::Patch);
            (last.bump(bump), Some(bump), Some(*last))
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
    entries.sort_by_key(|e| e.group);

    let mut files = vec![CHANGELOG.to_string()];
    if let Some(old) = old_version {
        files.extend(
            manifests
                .iter()
                .filter(|m| m.version == Some(old))
                .flat_map(|m| m.touched())
                .map(|p| relative(&root, &p)),
        );
    }
    files.sort();
    files.dedup();

    Ok(ReleasePlan {
        previous: previous.map(|(_, t)| t.name),
        notes: render_notes(&version, date, &entries),
        tag: format!("{tag_prefix}{version}"),
        version: version.to_string(),
        bump,
        entries,
        files,
        head,
    })
}

/// Führt einen Plan aus: Changelog und Versionen schreiben, committen, taggen.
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
    let root = repo.info()?.root;

    let old = plan.previous.as_deref().and_then(Version::parse);
    let new = Version::parse(&plan.version).expect("selbst erzeugte Version");
    if let Some(old) = old {
        for manifest in find_version_files(&root)
            .into_iter()
            .filter(|m| m.version == Some(old))
        {
            manifest.rewrite(old, new)?;
        }
    }
    write_changelog(&root.join(CHANGELOG), &plan.notes)?;

    let paths: Vec<&str> = plan.files.iter().map(String::as_str).collect();
    repo.stage(&paths)?;
    let commit = repo.commit(&format!("chore(release): {}", plan.tag))?;
    repo.create_tag(&plan.tag, &format!("{}\n\n{}", plan.tag, plan.notes))?;
    Ok(ReleaseOutcome {
        tag: plan.tag,
        commit,
        files: plan.files,
    })
}

/// Der Abschnitt eines Releases aus dem Changelog, z. B. als Text für die Release-Seite.
pub fn release_notes(changelog: &str, version: &str) -> Option<String> {
    let heading = format!("## [{}]", version.trim_start_matches('v'));
    let start = changelog.find(&heading)?;
    let rest = &changelog[start..];
    let body_start = rest.find('\n').map_or(rest.len(), |i| i + 1);
    let end = rest[body_start..]
        .find("\n## ")
        .map_or(rest.len(), |i| body_start + i);
    Some(rest[body_start..end].trim().to_string())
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
                group: ChangeGroup::Other,
                scope: None,
                text: summary.to_string(),
                commit: short,
            }),
        });
    };
    let breaking = bang || breaking_footer;
    let (bump, group) = match kind.as_str() {
        _ if breaking => (Bump::Major, Some(ChangeGroup::Breaking)),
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

fn render_notes(version: &Version, date: &str, entries: &[ChangeEntry]) -> String {
    let mut out = format!("## [{version}] – {date}\n");
    let mut current = None;
    for entry in entries {
        if current != Some(entry.group) {
            out.push_str(&format!("\n### {}\n\n", entry.group.title()));
            current = Some(entry.group);
        }
        match &entry.scope {
            Some(scope) => out.push_str(&format!(
                "- **{scope}:** {} ({})\n",
                entry.text, entry.commit
            )),
            None => out.push_str(&format!("- {} ({})\n", entry.text, entry.commit)),
        }
    }
    if entries.is_empty() {
        out.push_str("\nWartung und kleinere Verbesserungen.\n");
    }
    out
}

fn write_changelog(path: &Path, notes: &str) -> Result<(), ReleaseError> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let updated = if existing.trim().is_empty() {
        format!("{CHANGELOG_HEADER}\n{notes}")
    } else if let Some(pos) = existing.find("\n## ") {
        format!("{}\n{notes}{}", &existing[..=pos], &existing[pos..])
    } else {
        format!("{}\n\n{notes}", existing.trim_end())
    };
    fs::write(path, updated).map_err(|e| ReleaseError::Io(CHANGELOG.into(), e.to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ManifestKind {
    Cargo,
    PackageJson,
    TauriConf,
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
                    fs::write(&lock, replace_cargo_lock(&text, name, &old, &new))
                        .map_err(|e| io(&lock, e))?;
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
        let (name, version) = cargo_version(&text);
        out.push(Manifest {
            path: cargo,
            kind: ManifestKind::Cargo,
            version: version.as_deref().and_then(Version::parse),
            name,
        });
    }
    for (file, kind) in [
        ("package.json", ManifestKind::PackageJson),
        ("tauri.conf.json", ManifestKind::TauriConf),
    ] {
        let path = dir.join(file);
        if let Ok(text) = fs::read_to_string(&path) {
            let version = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("version")?.as_str().and_then(Version::parse));
            out.push(Manifest {
                path,
                kind,
                version,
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
    fn changelog_abschnitt_ist_gegliedert() {
        let entries = vec![
            ChangeEntry {
                group: ChangeGroup::Features,
                scope: None,
                text: "Suche".into(),
                commit: "aaaaaaa".into(),
            },
            ChangeEntry {
                group: ChangeGroup::Fixes,
                scope: Some("ui".into()),
                text: "Absturz".into(),
                commit: "bbbbbbb".into(),
            },
        ];
        let notes = render_notes(&Version::parse("1.1.0").unwrap(), "2026-12-18", &entries);
        assert_eq!(
            notes,
            "## [1.1.0] – 2026-12-18\n\n### Neue Funktionen\n\n- Suche (aaaaaaa)\n\n### Fehlerbehebungen\n\n- **ui:** Absturz (bbbbbbb)\n"
        );
        let changelog = format!("{CHANGELOG_HEADER}\n{notes}\n## [1.0.0] – 2026-01-01\n\n- alt\n");
        assert_eq!(
            release_notes(&changelog, "v1.1.0").unwrap(),
            notes.split_once('\n').unwrap().1.trim()
        );
        assert_eq!(release_notes(&changelog, "1.0.0").unwrap(), "- alt");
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
