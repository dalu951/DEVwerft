//! Woher eine Datei kommt: Herkunft je Zeile und Verlauf über Umbenennungen
//! hinweg (ADR-0080). Beides rechnet das installierte `git`; libgit2 ist dafür
//! in langen Verläufen zu langsam.

use std::collections::HashMap;
use std::path::Path;

use git2::{DiffFindOptions, DiffFormat, DiffOptions, Oid};
use serde::Serialize;

use super::error::GitError;
use super::native::{Extra, command_error};
use super::repo::{Repo, check_relative};
use super::types::{ChangeKind, CommitInfo};

const MAX_ENTRIES: usize = 2_000;
const MAX_DIFF_BYTES: usize = 200 * 1024;

/// Herkunft je Zeile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Blame {
    pub commits: Vec<CommitInfo>,
    /// Je Zeile die Stelle in `commits`. `None`: noch nicht gesichert.
    pub lines: Vec<Option<usize>>,
}

/// Ein Commit, der eine Datei geändert hat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileCommit {
    #[serde(flatten)]
    pub commit: CommitInfo,
    pub kind: ChangeKind,
    /// Name der Datei nach diesem Commit.
    pub path: String,
    /// Früherer Name, wenn der Commit sie umbenannt hat.
    pub renamed_from: Option<String>,
}

/// Verlauf einer Datei, neueste Änderung zuerst.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FileHistory {
    pub commits: Vec<FileCommit>,
    /// Es gibt noch ältere Änderungen.
    pub more: bool,
}

impl Repo {
    /// Pfad im Repository. Ein Projekt kann ein Unterordner davon sein.
    pub fn path_from(&self, project: &Path, path: &str) -> Result<String, GitError> {
        check_relative(path)?;
        let real = |p: &Path| dunce::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let prefix = real(project)
            .strip_prefix(real(self.workdir()?))
            .map_err(|_| GitError::InvalidPath(project.display().to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        let path = if cfg!(windows) {
            path.replace('\\', "/")
        } else {
            path.to_string()
        };
        Ok(if prefix.is_empty() {
            path
        } else {
            format!("{prefix}/{path}")
        })
    }

    /// Wer jede Zeile von `text` zuletzt geändert hat. `text` ist der Stand im
    /// Editor, der von der gespeicherten Datei abweichen darf.
    pub fn blame(&self, path: &str, text: &str) -> Result<Blame, GitError> {
        check_relative(path)?;
        let committed = self
            .head_tree()?
            .is_some_and(|tree| tree.get_path(Path::new(path)).is_ok());
        if !committed {
            return Ok(Blame {
                commits: Vec::new(),
                lines: vec![None; text.lines().count()],
            });
        }
        // `--no-textconv`: Sonst liefe ein Programm aus den Git-Einstellungen.
        let out = self
            .git_with(
                &[
                    "blame",
                    "--porcelain",
                    "--no-textconv",
                    "--contents",
                    "-",
                    "--",
                    path,
                ],
                &Extra {
                    input: Some(text.as_bytes()),
                    ..Extra::default()
                },
            )
            .map_err(command_error)?;
        Ok(parse_blame(&out.stdout))
    }

    /// Commits, die `path` geändert haben, auch unter früheren Namen.
    pub fn file_history(&self, path: &str, limit: usize) -> Result<FileHistory, GitError> {
        check_relative(path)?;
        if self.head_commit()?.is_none() {
            return Ok(FileHistory::default());
        }
        let limit = limit.clamp(1, MAX_ENTRIES);
        let out = self
            .git(
                &[
                    "--literal-pathspecs",
                    "log",
                    "--follow",
                    "--name-status",
                    "-z",
                    "--no-color",
                    "--no-show-signature",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--format=%x01%H%x00%an%x00%ct%x00%s",
                    &format!("--max-count={}", limit + 1),
                    "HEAD",
                    "--",
                    path,
                ],
                None,
            )
            .map_err(command_error)?;
        let mut commits = parse_history(&out.stdout);
        let more = commits.len() > limit;
        commits.truncate(limit);
        Ok(FileHistory { commits, more })
    }

    /// Was ein Commit an einer Datei geändert hat, als Unified Diff.
    pub fn file_diff_in(
        &self,
        sha: &str,
        path: &str,
        renamed_from: Option<&str>,
    ) -> Result<String, GitError> {
        check_relative(path)?;
        let commit = self.inner.find_commit(Oid::from_str(sha)?)?;
        let before = match commit.parent_count() {
            0 => None,
            _ => Some(commit.parent(0)?.tree()?),
        };
        let mut options = DiffOptions::new();
        options.disable_pathspec_match(true).pathspec(path)?;
        if let Some(old) = renamed_from {
            check_relative(old)?;
            options.pathspec(old)?;
        }
        let mut diff = self.inner.diff_tree_to_tree(
            before.as_ref(),
            Some(&commit.tree()?),
            Some(&mut options),
        )?;
        if renamed_from.is_some() {
            diff.find_similar(Some(DiffFindOptions::new().renames(true)))?;
        }
        let mut text = String::new();
        diff.print(DiffFormat::Patch, |_, _, line| {
            if text.len() < MAX_DIFF_BYTES {
                if matches!(line.origin(), '+' | '-' | ' ') {
                    text.push(line.origin());
                }
                text.push_str(&String::from_utf8_lossy(line.content()));
            }
            true
        })?;
        Ok(text)
    }
}

/// Liest `git blame --porcelain`. Angaben zu einem Commit stehen nur bei seiner
/// ersten Zeile.
fn parse_blame(text: &str) -> Blame {
    let mut blame = Blame::default();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut current: Option<usize> = None;
    for line in text.split_terminator('\n') {
        if line.starts_with('\t') {
            blame.lines.push(current);
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let is_id = key.len() >= 40 && key.bytes().all(|b| b.is_ascii_hexdigit());
        if is_id {
            // Lauter Nullen: nur im Editor oder im Arbeitsordner.
            current = (!key.bytes().all(|b| b == b'0')).then(|| {
                *seen.entry(key.to_string()).or_insert_with(|| {
                    blame.commits.push(CommitInfo {
                        id: key.to_string(),
                        summary: String::new(),
                        author: String::new(),
                        time: 0,
                    });
                    blame.commits.len() - 1
                })
            });
        } else if let Some(commit) = current.map(|i| &mut blame.commits[i]) {
            match key {
                "author" => commit.author = value.to_string(),
                "committer-time" => commit.time = value.parse().unwrap_or(0),
                "summary" => commit.summary = value.to_string(),
                _ => {}
            }
        }
    }
    blame
}

fn parse_history(text: &str) -> Vec<FileCommit> {
    text.split('\u{1}')
        .filter_map(|entry| {
            let mut fields = entry.split('\0');
            let mut next = || fields.next();
            let commit = CommitInfo {
                id: next()?.to_string(),
                author: next()?.to_string(),
                time: next()?.parse().ok()?,
                summary: next()?.to_string(),
            };
            let status = next()?.trim_start_matches('\n');
            let first = next()?.to_string();
            let (kind, path, renamed_from) = match status.chars().next()? {
                'R' => (ChangeKind::Renamed, next()?.to_string(), Some(first)),
                // Aus einer Kopie entstanden: Für die Datei ist das ihr Anfang.
                'C' => (ChangeKind::Added, next()?.to_string(), Some(first)),
                'A' => (ChangeKind::Added, first, None),
                'D' => (ChangeKind::Deleted, first, None),
                'T' => (ChangeKind::TypeChange, first, None),
                _ => (ChangeKind::Modified, first, None),
            };
            Some(FileCommit {
                commit,
                kind,
                path,
                renamed_from,
            })
        })
        .collect()
}
