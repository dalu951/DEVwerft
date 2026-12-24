//! Konfliktzeichen, die beim Lösen stehen geblieben sind (ADR-0102). Für Git gilt
//! ein Konflikt mit `git add` als gelöst, auch wenn `<<<<<<<` noch in der Datei
//! steht. Hier fällt das auf, bevor es in den Branch des Projekts kommt.
//!
//! Manche Dateien enthalten solche Zeichen mit Absicht. Deshalb zählt nur, was
//! neu ist, Beispiele in Codeblöcken von Markdown zählen nur nach einem echten
//! Merge, und `conflict-marker-size` in `.gitattributes` gilt wie bei Git selbst.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use git2::{AttrCheckFlags, AttrValue, Delta, Diff, Oid, Repository, Tree};
use serde::{Deserialize, Serialize};

use super::error::GitError;
use super::repo::Repo;

/// So viele Zeichen setzt Git, wenn nichts anderes eingestellt ist.
const MARKER_SIZE: usize = 7;
/// Sperrdateien werden groß, größere Texte schreibt niemand mehr.
const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// Mehr Text einer Zeile braucht niemand, um die Stelle zu erkennen.
const MAX_TEXT: usize = 80;

/// Eine Stelle mit übrig gebliebenen Konfliktzeichen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leftover {
    pub path: String,
    /// Ab 1 gezählt.
    pub line: u32,
    /// Die Zeile mit dem ersten Zeichen, etwa `<<<<<<< HEAD`.
    pub text: String,
}

impl Leftover {
    /// Was davon der Mensch noch nicht als Absicht bestätigt hat.
    pub fn open(found: Vec<Self>, accepted: &[Self]) -> Vec<Self> {
        found
            .into_iter()
            .filter(|l| !accepted.contains(l))
            .collect()
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Block {
    line: u32,
    /// Der ganze Abschnitt, damit ein bekannter wiedererkannt wird.
    content: String,
    /// Steht in einem Codeblock, ist also vielleicht ein Beispiel.
    quoted: bool,
}

/// Abschnitte mit Konfliktzeichen. Eine Zeile `=======` allein zählt nicht, so
/// unterstreicht man auch Überschriften.
fn blocks(path: &str, text: &str, size: usize) -> Vec<Block> {
    let (start, middle, end) = ("<".repeat(size), "=".repeat(size), ">".repeat(size));
    if !text.contains(&start) && !text.contains(&end) {
        return Vec::new();
    }
    let marks = |line: &str, mark: &str| {
        line.strip_prefix(mark)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    let markdown = is_markdown(path);
    let mut fence: Option<&str> = None;
    let mut found = Vec::new();
    // Ein begonnener Abschnitt und wie lang er wäre, bräche er hier ab.
    let mut open: Option<Block> = None;
    let mut divided = false;
    let first_line = |block: Block| Block {
        content: block.content.lines().next().unwrap_or_default().into(),
        ..block
    };
    for (at, line) in text.split('\n').enumerate() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if markdown {
            fence = next_fence(fence, line);
        }
        let begin = || Block {
            line: u32::try_from(at + 1).unwrap_or(u32::MAX),
            content: line.to_string(),
            quoted: fence.is_some(),
        };
        if marks(line, &start) {
            found.extend(open.replace(begin()).map(first_line));
            divided = false;
        } else if marks(line, &end) {
            if let Some(mut block) = open.take() {
                block.content.push('\n');
                block.content.push_str(line);
                found.push(block);
            } else if divided {
                // Der Anfang ist schon weg, der Rest blieb stehen.
                found.push(begin());
            }
            divided = false;
        } else {
            divided |= line == middle;
            if let Some(block) = &mut open {
                block.content.push('\n');
                block.content.push_str(line);
            }
        }
    }
    found.extend(open.map(first_line));
    found
}

fn is_markdown(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    [".md", ".mdx", ".mdc", ".markdown"]
        .iter()
        .any(|end| path.ends_with(end))
}

/// Der Codeblock, der nach dieser Zeile offen ist, benannt nach seinem Zaun.
fn next_fence<'a>(open: Option<&'a str>, line: &'a str) -> Option<&'a str> {
    let line = line.trim();
    let run = |c: char| &line[..line.len() - line.trim_start_matches(c).len()];
    // Drei Backticks mitten im Satz sind kein Zaun.
    let inline = line.trim_start_matches('`').contains('`');
    let fence = [run('`'), run('~')]
        .into_iter()
        .find(|f| f.len() >= 3 && !(inline && f.starts_with('`')));
    match (open, fence) {
        (None, fence) => fence,
        (Some(open), Some(fence)) if fence.starts_with(open) && fence == line => None,
        _ => open,
    }
}

/// Eine Datei, wie sie jetzt ist, und wie sie an den Ausgangspunkten war.
struct Candidate {
    path: String,
    after: Vec<u8>,
    before: Vec<Vec<u8>>,
}

impl Candidate {
    /// Neue Abschnitte: Es sind mehr als an jedem Ausgangspunkt, und genau
    /// diesen gab es an keinem.
    fn new_blocks(&self, size: usize) -> Vec<Block> {
        let read = |bytes: &[u8]| {
            if bytes.contains(&0) {
                return Vec::new();
            }
            blocks(&self.path, &String::from_utf8_lossy(bytes), size)
        };
        let now = read(&self.after);
        if now.is_empty() {
            return now;
        }
        let before: Vec<Vec<Block>> = self.before.iter().map(|b| read(b)).collect();
        if before.iter().any(|b| b.len() >= now.len()) {
            return Vec::new();
        }
        let known: BTreeSet<&str> = before
            .iter()
            .flatten()
            .map(|b| b.content.as_str())
            .collect();
        now.into_iter()
            .filter(|b| !known.contains(b.content.as_str()))
            .collect()
    }
}

impl Repo {
    /// Was `tip` seit seinem gemeinsamen Vorfahren mit `base` an Konfliktzeichen
    /// mitbrächte. `self` liefert die Regeln aus `.gitattributes`.
    pub(super) fn leftovers_between(&self, base: Oid, tip: Oid) -> Result<Vec<Leftover>, GitError> {
        let repo = &self.inner;
        let from = repo.merge_base(base, tip).ok();
        let old = from.map(|id| repo.find_commit(id)?.tree()).transpose()?;
        let new = repo.find_commit(tip)?.tree()?;
        let mut diff = repo.diff_tree_to_tree(old.as_ref(), Some(&new), None)?;
        // Eine verschobene Datei bringt nichts Neues mit.
        diff.find_similar(None)?;
        let candidates = candidates(&diff, |delta| blob(repo, delta.new_file().id()), repo);
        self.judge(candidates, from, tip)
    }

    /// Was seit `commit` an Konfliktzeichen dazukam, gesichert oder nicht.
    pub fn leftovers_since(&self, commit: &str) -> Result<Vec<Leftover>, GitError> {
        let from = Oid::from_str(commit)?;
        let root = self.workdir()?.to_path_buf();
        let mut diff = self.diff_since(commit)?;
        diff.find_similar(None)?;
        let read = |delta: &git2::DiffDelta<'_>| {
            let file = root.join(delta.new_file().path()?);
            let meta = file.symlink_metadata().ok()?;
            (meta.is_file() && meta.len() <= MAX_BYTES)
                .then(|| fs::read(&file).ok())
                .flatten()
        };
        let found = candidates(&diff, read, &self.inner);
        let tip = self.head_commit()?.map_or(from, |c| c.id());
        self.judge(found, Some(from), tip)
    }

    /// Was der nächste Commit an Konfliktzeichen festschriebe. Bei einem
    /// angehaltenen Vorgang zählt nur, was auf keiner der beiden Seiten stand,
    /// also beim Lösen übrig blieb.
    pub fn leftovers_staged(&self) -> Result<Vec<Leftover>, GitError> {
        let repo = &self.inner;
        let mut index = repo.index()?;
        index.read(true)?;
        let head = self.head_tree()?;
        let mut diff = repo.diff_tree_to_index(head.as_ref(), Some(&index), None)?;
        diff.find_similar(None)?;
        let mut found = candidates(&diff, |delta| blob(repo, delta.new_file().id()), repo);
        let other = [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "REBASE_HEAD",
        ]
        .iter()
        .find_map(|name| repo.revparse_single(name).ok()?.peel_to_tree().ok());
        let Some(other) = other else {
            return Ok(self.report(&found, |_, block| !block.quoted));
        };
        for file in &mut found {
            file.before.extend(blob_at(repo, &other, &file.path));
        }
        Ok(self.report(&found, |_, _| true))
    }

    /// Ein Beispiel in einem Codeblock zählt nur, wenn es bei einem Merge
    /// entstand und auf keiner seiner Seiten stand.
    fn judge(
        &self,
        found: Vec<Candidate>,
        from: Option<Oid>,
        tip: Oid,
    ) -> Result<Vec<Leftover>, GitError> {
        let doubtful: Vec<&str> = found
            .iter()
            .filter(|f| {
                let new = f.new_blocks(self.marker_size(&f.path));
                new.iter().any(|b| b.quoted)
            })
            .map(|f| f.path.as_str())
            .collect();
        let merged = if doubtful.is_empty() {
            BTreeMap::new()
        } else {
            self.left_by_merges(&doubtful, from, tip)?
        };
        Ok(self.report(&found, |path, block| {
            !block.quoted
                || merged
                    .get(path)
                    .is_some_and(|left| left.contains(&block.content))
        }))
    }

    /// Abschnitte, die ein Merge zwischen `from` und `tip` neu hineinbrachte.
    fn left_by_merges(
        &self,
        paths: &[&str],
        from: Option<Oid>,
        tip: Oid,
    ) -> Result<BTreeMap<String, BTreeSet<String>>, GitError> {
        let repo = &self.inner;
        let mut walk = repo.revwalk()?;
        walk.push(tip)?;
        if let Some(from) = from {
            walk.hide(from)?;
        }
        let mut left: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for id in walk {
            let commit = repo.find_commit(id?)?;
            if commit.parent_count() < 2 {
                continue;
            }
            let tree = commit.tree()?;
            let parents = commit
                .parents()
                .map(|p| p.tree())
                .collect::<Result<Vec<_>, _>>()?;
            for path in paths {
                let Some(after) = blob_at(repo, &tree, path) else {
                    continue;
                };
                let file = Candidate {
                    path: (*path).to_string(),
                    after,
                    before: parents
                        .iter()
                        .filter_map(|p| blob_at(repo, p, path))
                        .collect(),
                };
                let new = file.new_blocks(self.marker_size(path));
                left.entry(file.path)
                    .or_default()
                    .extend(new.into_iter().map(|b| b.content));
            }
        }
        Ok(left)
    }

    fn report(&self, found: &[Candidate], counts: impl Fn(&str, &Block) -> bool) -> Vec<Leftover> {
        let mut list: Vec<Leftover> = found
            .iter()
            .flat_map(|file| {
                let blocks = file.new_blocks(self.marker_size(&file.path));
                blocks
                    .into_iter()
                    .filter(|block| counts(&file.path, block))
                    .map(|block| Leftover {
                        path: file.path.clone(),
                        line: block.line,
                        text: first_text(&block.content),
                    })
            })
            .collect();
        list.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        list
    }

    /// Wer Dateien mit solchen Zeichen pflegt, stellt für sie eine andere Länge
    /// ein. Dann schreibt auch Git echte Konflikte in dieser Länge.
    fn marker_size(&self, path: &str) -> usize {
        let value = self.inner.get_attr(
            Path::new(path),
            "conflict-marker-size",
            AttrCheckFlags::FILE_THEN_INDEX,
        );
        match value.map(AttrValue::from_string) {
            Ok(AttrValue::String(size)) => size.parse().ok().filter(|n| *n > 0),
            _ => None,
        }
        .unwrap_or(MARKER_SIZE)
    }
}

fn first_text(content: &str) -> String {
    let line = content.lines().next().unwrap_or_default();
    line.chars().take(MAX_TEXT).collect()
}

/// Alle Dateien eines Vergleichs, die es danach noch gibt.
fn candidates(
    diff: &Diff<'_>,
    read: impl Fn(&git2::DiffDelta<'_>) -> Option<Vec<u8>>,
    repo: &Repository,
) -> Vec<Candidate> {
    diff.deltas()
        .filter(|delta| delta.status() != Delta::Deleted)
        .filter_map(|delta| {
            let path = delta
                .new_file()
                .path()?
                .to_string_lossy()
                .replace('\\', "/");
            Some(Candidate {
                after: read(&delta)?,
                before: blob(repo, delta.old_file().id()).into_iter().collect(),
                path,
            })
        })
        .collect()
}

fn blob(repo: &Repository, id: Oid) -> Option<Vec<u8>> {
    let blob = repo.find_blob(id).ok()?;
    (blob.size() as u64 <= MAX_BYTES).then(|| blob.content().to_vec())
}

fn blob_at(repo: &Repository, tree: &Tree<'_>, path: &str) -> Option<Vec<u8>> {
    blob(repo, tree.get_path(Path::new(path)).ok()?.id())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFLICT: &str = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n";

    fn lines(path: &str, text: &str) -> Vec<(u32, bool)> {
        blocks(path, text, MARKER_SIZE)
            .iter()
            .map(|b| (b.line, b.quoted))
            .collect()
    }

    #[test]
    fn findet_ganze_und_halbe_abschnitte() {
        assert_eq!(
            lines("a.rs", &format!("x\n{CONFLICT}y\n{CONFLICT}")),
            [(2, false), (8, false)]
        );
        let windows = CONFLICT.replace('\n', "\r\n");
        assert_eq!(lines("a.rs", &windows), [(1, false)]);
        // Nur ein Teil wurde entfernt.
        assert_eq!(lines("a.rs", "a\n=======\nb\n>>>>>>> main\n"), [(4, false)]);
        assert_eq!(lines("a.rs", "<<<<<<< HEAD\na\nb\n"), [(1, false)]);
    }

    #[test]
    fn aehnliches_ist_kein_konflikt() {
        for text in [
            "Titel\n=======\n",
            "    <<<<<<< HEAD\n",
            "<<<<<<<< acht\n",
            "\"\\n<<<<<<< HEAD\\n\"",
            ">>>>>>> siebenfach zitiert\n",
        ] {
            assert!(lines("a.txt", text).is_empty(), "{text}");
        }
    }

    #[test]
    fn codebloecke_gelten_nur_in_markdown() {
        let text = format!("```text\n{CONFLICT}```\n{CONFLICT}");
        assert_eq!(lines("a.md", &text), [(2, true), (8, false)]);
        assert_eq!(lines("a.txt", &text), [(2, false), (8, false)]);
        let longer = format!("````\n```\n{CONFLICT}```\n````\n");
        assert_eq!(lines("a.MD", &longer), [(3, true)]);
    }
}
