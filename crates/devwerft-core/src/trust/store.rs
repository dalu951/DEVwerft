//! Freigaben je Projekt: Fingerabdrücke, die der Mensch gesehen hat.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Untrusted;
use super::scan::{Part, parts, read_text, read_text_and_hash};
use crate::copies::setup_commands;
use crate::foreign;
use crate::git::{Repo, blob_id, text_diff};
use crate::sandbox::{is_broad, project_of};
use crate::storage::{with_path_lock, write_atomic};

/// So viele Fassungen je Datei bleiben freigegeben, damit ein Wechsel zwischen
/// Branches nicht jedes Mal nachfragt.
const VERSIONS: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum TrustError {
    #[error("Diese Datei gehört nicht zu den geprüften Teilen: {0}")]
    Unknown(String),
    #[error("Die Freigabe konnte nicht gespeichert werden: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenPart {
    #[serde(flatten)]
    pub part: Part,
    /// Eine andere Fassung war schon freigegeben.
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub project: PathBuf,
    /// Neu oder geändert, noch nicht freigegeben.
    pub open: Vec<OpenPart>,
    /// Schon freigegebene Teile.
    pub approved: Vec<Part>,
}

/// Was die Oberfläche gezeigt hat. Nur genau das wird freigegeben.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Seen {
    pub path: String,
    pub hash: String,
}

/// Inhalt eines Teils zum Ansehen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Detail {
    /// Fingerabdruck des gezeigten Inhalts.
    pub hash: String,
    /// `None`, wenn sich der Inhalt nicht als Text zeigen lässt.
    pub text: Option<String>,
    /// Unterschied zur zuletzt freigegebenen Fassung, falls Git sie noch hat.
    pub diff: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Version {
    hash: String,
    /// Objekt in Git, um später den Unterschied zu zeigen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    blob: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    projects: BTreeMap<PathBuf, BTreeMap<String, Vec<Version>>>,
}

/// Wo die Freigaben liegen.
#[derive(Debug, Clone)]
pub struct Trust {
    file: PathBuf,
    home: PathBuf,
    /// Einstellungen der Arbeitskopien, siehe [`Trust::with_copies`].
    copies: Option<PathBuf>,
}

/// Was geprüft wird und unter welchem Projekt die Freigabe gilt.
struct Place {
    root: PathBuf,
    /// Bei einer Arbeitskopie das Haupt-Repository.
    project: PathBuf,
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn unix_lines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Unter welcher Kennung Git den Text führt. Unter Windows liegt eine Datei oft
/// mit CRLF im Ordner, aber mit LF im Repository.
fn committed_as(root: &Path, text: &str) -> Option<String> {
    let id = blob_id(text.as_bytes())?;
    if !text.contains("\r\n") || Repo::open(root).is_ok_and(|r| r.blob_text(&id).is_some()) {
        return Some(id);
    }
    blob_id(unix_lines(text).as_bytes())
}

impl Trust {
    pub fn new(file: impl Into<PathBuf>, home: impl AsRef<Path>) -> Self {
        Self {
            file: file.into(),
            home: real(home.as_ref()),
            copies: None,
        }
    }

    /// In Arbeitskopien zählen auch die Skripte, die der Einrichtungsbefehl des
    /// Projekts aufruft (ADR-0076). `file` ist die Datei von [`crate::copies`].
    pub fn with_copies(mut self, file: impl Into<PathBuf>) -> Self {
        self.copies = Some(file.into());
        self
    }

    /// Agenten lesen Einstellungen bis hinauf zur Wurzel des Repositorys.
    fn place(&self, workdir: &Path) -> Place {
        let workdir = real(workdir);
        let root = workdir
            .ancestors()
            .take_while(|dir| !is_broad(dir, &self.home))
            .find(|dir| dir.join(".git").symlink_metadata().is_ok())
            .unwrap_or(&workdir)
            .to_path_buf();
        Place {
            // Dieselbe Schreibweise wie `root`: Unter Windows gäbe es sonst zwei.
            project: real(&project_of(&root)),
            root,
        }
    }

    /// Im Benutzerordner selbst liegen die eigenen Einstellungen des Nutzers,
    /// kein Projekt.
    fn parts(&self, place: &Place) -> Vec<Part> {
        if is_broad(&place.root, &self.home) {
            return Vec::new();
        }
        let setup = match &self.copies {
            Some(file) if place.root != place.project => setup_commands(file, &place.project),
            _ => Vec::new(),
        };
        parts(&place.root, &setup)
    }

    /// Eine unlesbare Datei gilt als leer: Dann wird neu gefragt.
    fn load(&self) -> Stored {
        crate::damaged::read(&self.file).unwrap_or_default()
    }

    pub fn report(&self, workdir: &Path) -> Report {
        let place = self.place(workdir);
        let stored = self.load();
        let known = stored.projects.get(&place.project);
        let mut report = Report {
            // Steht so in der Oberfläche, unter Windows also ohne `\\?\`.
            project: dunce::simplified(&place.project).to_path_buf(),
            open: Vec::new(),
            approved: Vec::new(),
        };
        for part in self.parts(&place) {
            let versions = known.and_then(|files| files.get(&part.path));
            if versions.is_some_and(|v| v.iter().any(|v| v.hash == part.hash)) {
                report.approved.push(part);
            } else {
                report.open.push(OpenPart {
                    changed: versions.is_some(),
                    part,
                });
            }
        }
        // Das Wichtigste zuerst: was ohne Zutun läuft.
        report
            .open
            .sort_by_key(|o| (o.part.kind, o.part.path.clone()));
        report
    }

    pub fn check(&self, workdir: &Path) -> Result<(), Untrusted> {
        let report = self.report(workdir);
        if report.open.is_empty() {
            return Ok(());
        }
        Err(Untrusted {
            project: report.project,
            files: report.open.into_iter().map(|o| o.part.path).collect(),
        })
    }

    /// Gibt frei, was der Mensch gesehen hat. Hat sich eine Datei seither
    /// geändert, bleibt sie offen.
    pub fn approve(&self, workdir: &Path, seen: &[Seen]) -> Result<Report, TrustError> {
        let place = self.place(workdir);
        let parts: Vec<Part> = self
            .parts(&place)
            .into_iter()
            .filter(|p| seen.iter().any(|s| s.path == p.path && s.hash == p.hash))
            .collect();
        self.remember(&place, &parts)?;
        Ok(self.report(workdir))
    }

    fn remember(&self, place: &Place, parts: &[Part]) -> Result<(), TrustError> {
        if parts.is_empty() {
            return Ok(());
        }
        with_path_lock(&self.file, || {
            let mut stored: Stored = crate::damaged::read(&self.file)?;
            remember_into(&mut stored, place, parts);
            let json = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
            write_atomic(&self.file, &json)
        })?;
        Ok(())
    }

    /// Siehe [`super::keep`].
    pub fn keep<T>(&self, workdir: &Path, change: impl FnOnce() -> T) -> T {
        self.keep_inner(workdir, None, change)
    }

    /// Siehe [`super::keep_paths`].
    pub fn keep_paths<T>(&self, workdir: &Path, allowed: &[&str], change: impl FnOnce() -> T) -> T {
        self.keep_inner(workdir, Some(allowed), change)
    }

    fn keep_inner<T>(
        &self,
        workdir: &Path,
        allowed: Option<&[&str]>,
        change: impl FnOnce() -> T,
    ) -> T {
        let place = self.place(workdir);
        let before = self.parts(&place);
        let result = change();
        if allowed.is_some_and(<[&str]>::is_empty) {
            return result;
        }
        let after = self.parts(&place);
        let candidates: Vec<Part> = after
            .into_iter()
            .filter(|p| allowed.is_none_or(|rules| matches_allowed(&p.path, rules)))
            .filter(|p| !before.iter().any(|b| b.path == p.path && b.hash == p.hash))
            .collect();
        if candidates.is_empty() {
            return result;
        }
        let saved = with_path_lock(&self.file, || {
            let mut stored: Stored = crate::damaged::read(&self.file)?;
            let known = stored.projects.get(&place.project);
            let made: Vec<Part> = candidates
                .into_iter()
                // Hatte die Datei vorher schon Ungeprüftes, bleibt sie offen.
                .filter(|p| {
                    before.iter().find(|b| b.path == p.path).is_none_or(|b| {
                        known
                            .and_then(|files| files.get(&b.path))
                            .is_some_and(|v| v.iter().any(|v| v.hash == b.hash))
                    })
                })
                .collect();
            if !made.is_empty() {
                remember_into(&mut stored, &place, &made);
                let json = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
                write_atomic(&self.file, &json)?;
            }
            Ok::<(), std::io::Error>(())
        });
        if let Err(err) = saved {
            // Schlimmstenfalls fragt die App später noch einmal nach.
            crate::diagnostics::fault("Freigabe nicht gespeichert", err);
        }
        result
    }

    /// Übernimmt nur exakt die `(path, hash)`-Freigaben aus `from`, die auch in
    /// `to` unverändert vorliegen.
    pub fn carry_over(&self, from: &Path, to: &Path) {
        let from_place = self.place(from);
        let to_place = self.place(to);
        let to_parts = self.parts(&to_place);
        if to_parts.is_empty() {
            return;
        }
        let saved = with_path_lock(&self.file, || {
            let mut stored: Stored = crate::damaged::read(&self.file)?;
            let Some(from_files) = stored.projects.get(&from_place.project) else {
                return Ok::<(), std::io::Error>(());
            };
            let matched: Vec<Part> = to_parts
                .into_iter()
                .filter(|part| {
                    from_files
                        .get(&part.path)
                        .is_some_and(|v| v.iter().any(|v| v.hash == part.hash))
                })
                .collect();
            if matched.is_empty() {
                return Ok(());
            }
            remember_into(&mut stored, &to_place, &matched);
            let json = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
            write_atomic(&self.file, &json)
        });
        if let Err(err) = saved {
            // Schlimmstenfalls fragt die App später noch einmal nach.
            crate::diagnostics::fault("Freigabe nicht gespeichert", err);
        }
    }

    /// Inhalt eines geprüften Teils. Andere Dateien liest dieser Weg nicht.
    pub fn detail(&self, workdir: &Path, path: &str) -> Result<Detail, TrustError> {
        let place = self.place(workdir);
        let part = self
            .parts(&place)
            .into_iter()
            .find(|p| p.path == path)
            .ok_or_else(|| TrustError::Unknown(path.to_string()))?;
        let file = place.root.join(path);
        let (text, hash) = match file.symlink_metadata() {
            Ok(meta) if meta.file_type().is_symlink() => {
                // Ein Verweis nach draußen oder ins Leere zeigt nur sein Ziel.
                let outside = !file
                    .canonicalize()
                    .is_ok_and(|real| real.starts_with(&place.root));
                if outside {
                    (part.runs.first().cloned(), part.hash)
                } else {
                    (None, part.hash)
                }
            }
            Ok(meta) if meta.is_file() => match file
                .canonicalize()
                .ok()
                .filter(|real| real.starts_with(&place.root))
            {
                Some(real) => read_text_and_hash(&real),
                None => (None, "unlesbar".into()),
            },
            _ => (None, "unlesbar".into()),
        };
        let blob = self
            .load()
            .projects
            .get(&place.project)
            .and_then(|files| files.get(path)?.last()?.blob.clone());
        let before = blob.and_then(|id| Repo::open(&place.root).ok()?.blob_text(&id));
        // Andere Zeilenenden sollen nicht jede Zeile als geändert zeigen.
        let lines = |text: &Option<String>| text.as_deref().map(unix_lines);
        let diff = match (&lines(&before), &lines(&text)) {
            (Some(old), Some(new)) if old != new => text_diff(path, old, new),
            _ => None,
        };
        Ok(Detail {
            hash,
            text: text.as_deref().map(foreign::reveal),
            diff: diff.as_deref().map(foreign::reveal),
        })
    }
}

/// Prüft ohne Verweisen zu folgen, dass `path` eine reguläre Datei im
/// aufgelösten Projektordner `root` ist (kein Symlink, kein FIFO).
fn inside_regular_file(root: &Path, path: &Path) -> Option<PathBuf> {
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    path.canonicalize()
        .ok()
        .filter(|real| real.starts_with(root))
}

fn matches_allowed(part_path: &str, allowed: &[&str]) -> bool {
    let path = part_path.to_ascii_lowercase();
    allowed.iter().any(|raw| {
        let rule = raw.replace('\\', "/").to_ascii_lowercase();
        if rule.is_empty() || rule.starts_with('/') || rule.split('/').any(|s| s == "..") {
            return false;
        }
        if rule.ends_with('/') {
            path.starts_with(&rule)
        } else {
            path == rule
        }
    })
}

fn remember_into(stored: &mut Stored, place: &Place, parts: &[Part]) {
    if parts.is_empty() {
        return;
    }
    let files = stored.projects.entry(place.project.clone()).or_default();
    for part in parts {
        let versions = files.entry(part.path.clone()).or_default();
        versions.retain(|v| v.hash != part.hash);
        let path = place.root.join(&part.path);
        let blob = inside_regular_file(&place.root, &path)
            .and_then(|real| read_text(&real))
            .and_then(|t| committed_as(&place.root, &t));
        versions.push(Version {
            hash: part.hash.clone(),
            blob,
        });
        let excess = versions.len().saturating_sub(VERSIONS);
        versions.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pfadfilter_prueft_praefixe_und_verhindert_ausbruch() {
        assert!(matches_allowed(".claude/skills/a/SKILL.md", &[".claude/"]));
        assert!(matches_allowed(".CLAUDE/hooks/a.sh", &[".claude/"]));
        assert!(!matches_allowed(
            ".claude-plugin/plugin.json",
            &[".claude/"]
        ));
        assert!(matches_allowed(
            ".codex/config.toml",
            &[".codex\\config.toml"]
        ));
        assert!(!matches_allowed(".mcp.json.bak", &[".mcp.json"]));
        assert!(!matches_allowed(".claude/settings.json", &[]));
        assert!(!matches_allowed(".claude/settings.json", &["/.claude/"]));
        assert!(!matches_allowed(".claude/settings.json", &["../.claude/"]));
    }

    #[cfg(unix)]
    #[test]
    fn inside_regular_file_lehnt_verweise_und_ausbruch_ab() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let base = real(dir.path());
        let root = base.join("proj");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("ok.json"), "{}").unwrap();
        std::fs::write(outside.join("secret.json"), "{}").unwrap();
        symlink(outside.join("secret.json"), root.join("link.json")).unwrap();
        symlink(&outside, root.join("dirlink")).unwrap();

        assert!(inside_regular_file(&root, &root.join("ok.json")).is_some());
        assert!(inside_regular_file(&root, &root.join("link.json")).is_none());
        assert!(inside_regular_file(&root, &root.join("dirlink/secret.json")).is_none());
    }
}
