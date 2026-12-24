//! Geheimdateien, die in eine Arbeitskopie mitgenommen wurden (ADR-0076). Sie
//! stehen in `info/exclude`, damit Git sie übersieht. Hat ein Agent sie trotzdem
//! committet, fällt das hier auf, bevor etwas ins Projekt kommt.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use git2::{Delta, Oid, ResetType, Tree, TreeWalkMode, TreeWalkResult};

use super::error::GitError;
use super::native::command_error;
use super::repo::{Repo, blob_id};
use super::types::Worktree;
use super::worktree::{base_tip, branch_tip};
use crate::storage::{with_path_lock, write_atomic};

const BEGIN: &str = "# DEVwerft: mitgenommene Dateien, nie committen";
const END: &str = "# DEVwerft: Ende";

/// Was aus einer Arbeitskopie nie in einen Commit darf.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Withheld {
    paths: BTreeSet<String>,
    /// Inhalte, damit auch eine Kopie unter anderem Namen auffällt.
    contents: BTreeSet<String>,
}

impl Withheld {
    /// `paths` relativ zum Projekt, `places` sind die Ordner, in denen diese
    /// Dateien liegen: das Projekt und die Arbeitskopie.
    pub fn new(paths: impl IntoIterator<Item = String>, places: &[&Path]) -> Self {
        let paths: BTreeSet<String> = paths.into_iter().collect();
        let contents = paths
            .iter()
            .flat_map(|path| places.iter().map(move |place| place.join(path)))
            .filter_map(|file| fs::read(file).ok())
            .flat_map(|bytes| ids(&bytes))
            .collect();
        Self { paths, contents }
    }

    /// Hält auch diese Pfade zurück, was immer darin steht.
    pub fn and(mut self, paths: &[String]) -> Self {
        self.paths.extend(paths.iter().cloned());
        self
    }

    /// Ob die Datei `path` unter `root` zurückbleibt.
    pub(super) fn covers(&self, root: &Path, path: &str) -> bool {
        if self.paths.contains(path) {
            return true;
        }
        !self.contents.is_empty()
            && fs::read(root.join(path))
                .is_ok_and(|bytes| ids(&bytes).iter().any(|id| self.contents.contains(id)))
    }
}

/// Unter welchen Kennungen Git diesen Inhalt führt: wie er ist und, falls Git
/// unter Windows Zeilenenden umwandelt, mit LF. Leeres ist kein Geheimnis.
fn ids(bytes: &[u8]) -> Vec<String> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Vec::new();
    }
    let mut ids: Vec<String> = blob_id(bytes).into_iter().collect();
    if let Ok(text) = std::str::from_utf8(bytes)
        && text.contains("\r\n")
    {
        ids.extend(blob_id(text.replace("\r\n", "\n").as_bytes()));
    }
    ids
}

impl Repo {
    /// Lässt Git genau diese Dateien übersehen, im Projekt und in allen seinen
    /// Arbeitskopien. Andere Einträge in `info/exclude` bleiben, wie sie sind.
    pub fn exclude(&self, paths: &BTreeSet<String>) -> Result<(), GitError> {
        let file = self.inner.commondir().join("info").join("exclude");
        with_path_lock(&file, || -> io::Result<()> {
            let before = match fs::read_to_string(&file) {
                Ok(text) => text,
                Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
                Err(err) => return Err(err),
            };
            let after = with_block(&before, paths);
            if after == before {
                return Ok(());
            }
            write_atomic(&file, after.as_bytes())
        })
        .map_err(|err| GitError::Git(err.to_string()))
    }

    /// Geheimdateien, die in den Commits der Arbeitskopie stehen, auch wenn ein
    /// späterer Commit sie wieder entfernt hat.
    pub(super) fn committed_secrets(
        &self,
        wt: &Worktree,
        withheld: &Withheld,
    ) -> Result<Vec<String>, GitError> {
        if withheld.paths.is_empty() {
            return Ok(Vec::new());
        }
        let main = self.main()?;
        let Some(tip) = branch_tip(&main, &wt.branch) else {
            return Ok(Vec::new());
        };
        let base = base_tip(&main, wt.base.as_deref());
        let mut walk = main.revwalk()?;
        walk.push(tip)?;
        if let Some(base) = base {
            walk.hide(base)?;
        }
        let mut by_path = BTreeSet::new();
        let mut by_content: BTreeMap<String, Oid> = BTreeMap::new();
        for id in walk {
            let commit = main.find_commit(id?)?;
            let parent = commit.parent(0).ok().map(|p| p.tree()).transpose()?;
            let diff = main.diff_tree_to_tree(parent.as_ref(), Some(&commit.tree()?), None)?;
            for delta in diff.deltas().filter(|d| d.status() != Delta::Deleted) {
                let new = delta.new_file();
                let Some(path) = new.path().map(slashes) else {
                    continue;
                };
                if withheld.paths.contains(&path) {
                    by_path.insert(path);
                } else if withheld.contents.contains(&new.id().to_string()) {
                    by_content.insert(path, new.id());
                }
            }
        }
        if let Some(base) = base {
            // Was das Projekt inzwischen selbst verwaltet, ist kein Geheimnis,
            // ebenso wenig, was einer Datei darin gleicht, etwa einer Vorlage.
            let tree = main.find_commit(base)?.tree()?;
            by_path.retain(|path| tree.get_path(Path::new(path)).is_err());
            if !by_content.is_empty() {
                let known = blobs(&tree)?;
                by_content.retain(|_, id| !known.contains(id));
            }
        }
        by_path.extend(by_content.into_keys());
        Ok(by_path.into_iter().collect())
    }

    /// Nimmt Geheimdateien aus den Commits der Arbeitskopie: Ihre Arbeit wird zu
    /// einem Commit ohne sie. Die Dateien selbst bleiben im Ordner liegen.
    pub fn purge_worktree(
        &self,
        name: &str,
        message: &str,
        withheld: &Withheld,
    ) -> Result<(), GitError> {
        self.commit_worktree_without(name, message, withheld)?;
        let wt = self.worktree(name)?;
        let secrets = self.committed_secrets(&wt, withheld)?;
        if secrets.is_empty() {
            return Ok(());
        }
        let repo = Repo::open(&wt.path)?;
        let inner = &repo.inner;
        let tip = inner.head()?.peel_to_commit()?;
        let base = base_tip(inner, wt.base.as_deref())
            .ok_or_else(|| GitError::BranchNotFound(wt.base.clone().unwrap_or_default()))?;
        let start = inner.find_commit(inner.merge_base(tip.id(), base)?)?;
        inner.reset(start.as_object(), ResetType::Soft, None)?;
        let result =
            repo.drop_from_index(&secrets, &start)
                .and_then(|()| match repo.commit(message) {
                    // Außer den Geheimdateien stand nichts darin.
                    Err(GitError::NothingToCommit) => Ok(()),
                    other => other.map(drop),
                });
        if result.is_err() {
            // Etwa weil ein Hook ablehnt: alles wieder wie zuvor.
            repo.reset_index(&tip)?;
        }
        result
    }

    /// Setzt Branch und Index auf `commit`, die Dateien bleiben, wie sie sind.
    fn reset_index(&self, commit: &git2::Commit<'_>) -> Result<(), GitError> {
        if self.has_git() {
            let id = commit.id().to_string();
            return self
                .git(&["reset", "--quiet", "--mixed", &id], None)
                .map(drop)
                .map_err(command_error);
        }
        self.inner
            .reset(commit.as_object(), ResetType::Mixed, None)?;
        Ok(())
    }

    /// Gab es eine Datei in `start` schon, gilt wieder ihr alter Stand.
    fn drop_from_index(&self, paths: &[String], start: &git2::Commit<'_>) -> Result<(), GitError> {
        if self.has_git() {
            let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
            return self.reset_paths(Some(start), &paths);
        }
        let tree = start.tree()?;
        let mut index = self.inner.index()?;
        index.read(true)?;
        for path in paths {
            let path = Path::new(path);
            let entry = index.get_path(path, 0);
            if entry.is_some() {
                index.remove_path(path)?;
            }
            if let (Some(mut entry), Ok(old)) = (entry, tree.get_path(path)) {
                entry.id = old.id();
                entry.mode = old.filemode() as u32;
                // Größe 0 lässt Git den Inhalt neu vergleichen.
                entry.file_size = 0;
                index.add(&entry)?;
            }
        }
        index.write()?;
        Ok(())
    }
}

fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn blobs(tree: &Tree<'_>) -> Result<BTreeSet<Oid>, GitError> {
    let mut found = BTreeSet::new();
    tree.walk(TreeWalkMode::PreOrder, |_, entry| {
        found.insert(entry.id());
        TreeWalkResult::Ok
    })?;
    Ok(found)
}

/// `text` mit genau einem Abschnitt der App, oder ohne, wenn `paths` leer ist.
fn with_block(text: &str, paths: &BTreeSet<String>) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in text.lines() {
        match line.trim_end() {
            BEGIN => inside = true,
            END if inside => inside = false,
            _ if inside => {}
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    if !paths.is_empty() {
        out.push_str(BEGIN);
        out.push('\n');
        for path in paths {
            out.push_str(&pattern(path));
            out.push('\n');
        }
        out.push_str(END);
        out.push('\n');
    }
    out
}

/// Ein Muster, das genau diese Datei trifft.
fn pattern(path: &str) -> String {
    let mut out = String::from("/");
    for c in path.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']' | ' ') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn eigener_abschnitt_laesst_fremde_zeilen_stehen() {
        let text = "# git\n*.swp\n";
        let one = with_block(text, &set(&[".env", "app/a [1].env"]));
        assert!(one.starts_with(text));
        assert!(one.contains("\n/.env\n/app/a\\ \\[1\\].env\n"));
        let two = with_block(&one, &set(&["b"]));
        assert!(two.contains("\n/b\n") && !two.contains(".env"));
        assert_eq!(two.matches(BEGIN).count(), 1);
        assert_eq!(with_block(&two, &set(&[])), text);
    }

    #[test]
    fn leere_dateien_sind_kein_geheimnis() {
        assert!(ids(b" \r\n").is_empty());
        assert_eq!(ids(b"A=1\n").len(), 1);
        assert_eq!(ids(b"A=1\r\n").len(), 2);
    }
}
