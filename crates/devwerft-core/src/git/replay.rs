//! Alte Stände neben dem Projekt auspacken, für die Fehlersuche (ADR-0080).
//!
//! Der Ordner bekommt kein `.git` und ist keine Arbeitskopie: Verzeichnis und
//! Ordner liegen getrennt vom Repository. So bleiben Branches, Index und Dateien
//! des Projekts unberührt, und Code aus alten Commits findet kein Repository,
//! das er verändern könnte.

use std::fs;
use std::path::{Path, PathBuf};

use git2::{Oid, Sort, TreeWalkMode, TreeWalkResult};

use super::error::GitError;
use super::native::{Extra, GitOutput, command_error};
use super::repo::{Repo, blob_id};
use super::types::CommitInfo;

/// Ein Ordner, in dem nacheinander verschiedene Stände liegen. Er verschwindet
/// mit diesem Wert.
#[derive(Debug)]
pub(crate) struct Stage {
    place: PathBuf,
}

impl Stage {
    /// `place` gehört nur der Fehlersuche. Reste eines Absturzes werden entfernt.
    pub fn new(place: &Path) -> std::io::Result<Self> {
        clear(place)?;
        fs::create_dir_all(place.join("stand"))?;
        Ok(Self {
            place: dunce::canonicalize(place)?,
        })
    }

    pub fn tree(&self) -> PathBuf {
        self.place.join("stand")
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Err(err) = clear(&self.place) {
            crate::diagnostics::fault("Ordner der Fehlersuche nicht entfernt", err);
        }
    }
}

fn clear(place: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(place) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

impl Repo {
    /// Bringt den Ordner genau auf den Stand von `sha`. Was Git dort ausschließt
    /// (`node_modules`, Bauergebnisse), bleibt für den nächsten Stand liegen.
    /// Liefert, ob dabei fremde Dateien verschwunden sind.
    pub(crate) fn lay_out(&self, stage: &Stage, sha: &str) -> Result<bool, GitError> {
        self.staged(stage, &["read-tree", "--reset", "-u", sha])
            .map_err(command_error)?;
        let cleaned = self
            .staged(stage, &["clean", "-ffd"])
            .map_err(command_error)?;
        Ok(!cleaned.stdout.trim().is_empty())
    }

    fn staged(&self, stage: &Stage, args: &[&str]) -> Result<GitOutput, GitOutput> {
        let mut all = vec![
            "-c",
            "submodule.recurse=false",
            "-c",
            "core.sparseCheckout=false",
            "-c",
            "clean.requireForce=true",
            "-c",
            "core.sshCommand=",
            "-c",
            "filter.lfs.clean=",
            "-c",
            "filter.lfs.smudge=",
            "-c",
            "filter.lfs.process=",
            "-c",
            "filter.lfs.required=false",
        ];
        all.extend(args);
        self.launch(
            &all,
            &Extra {
                no_filters: true,
                ..Extra::default()
            },
            |cmd| {
                cmd.current_dir(stage.tree())
                    .env("GIT_DIR", dunce::simplified(self.inner.path()))
                    .env("GIT_WORK_TREE", stage.tree())
                    .env("GIT_INDEX_FILE", stage.place.join("index"));
            },
        )
    }

    /// Verdächtige Commits: alle bis `bad`, die kein guter Stand schon enthält.
    /// Vorn steht, wessen Prüfung am meisten ausschließt.
    pub(crate) fn suspects(&self, bad: &str, good: &[String]) -> Result<Vec<String>, GitError> {
        let mut args = vec!["rev-list", "--bisect-all", bad, "--not"];
        args.extend(good.iter().map(String::as_str));
        let out = self.git(&args, None).map_err(command_error)?;
        Ok(out
            .stdout
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .map(String::from)
            .collect())
    }

    /// Der ausgecheckte Stand und seine Vorgänger in gerader Linie, ohne die
    /// Commits aus zusammengeführten Zweigen.
    pub(crate) fn straight_line(&self) -> Result<Vec<String>, GitError> {
        if self.head_commit()?.is_none() {
            return Ok(Vec::new());
        }
        let mut walk = self.inner.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL)?;
        walk.simplify_first_parent()?;
        walk.push_head()?;
        walk.map(|id| Ok(id?.to_string())).collect()
    }

    /// Commit hinter einer Angabe wie `v1.2.0` oder `a1b2c3d`.
    pub fn commit_named(&self, name: &str) -> Result<String, GitError> {
        self.inner
            .revparse_single(name.trim())
            .and_then(|object| object.peel_to_commit())
            .map(|commit| commit.id().to_string())
            .map_err(|_| GitError::Git(format!("Diesen Stand gibt es nicht: {name}")))
    }

    /// Ob `old` in der Geschichte von `new` liegt und nicht derselbe Stand ist.
    pub(crate) fn is_before(&self, old: &str, new: &str) -> Result<bool, GitError> {
        Ok(self
            .inner
            .graph_descendant_of(Oid::from_str(new)?, Oid::from_str(old)?)?)
    }

    pub(crate) fn commit_info(&self, sha: &str) -> Result<CommitInfo, GitError> {
        let commit = self.inner.find_commit(Oid::from_str(sha)?)?;
        Ok(CommitInfo {
            id: commit.id().to_string(),
            summary: commit
                .summary_bytes()
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .unwrap_or_default(),
            author: String::from_utf8_lossy(commit.author().name_bytes()).into_owned(),
            time: commit.time().seconds(),
        })
    }

    pub(crate) fn first_parent(&self, sha: &str) -> Result<Option<String>, GitError> {
        let commit = self.inner.find_commit(Oid::from_str(sha)?)?;
        Ok(commit.parent_ids().next().map(|id| id.to_string()))
    }

    /// Fingerabdruck aller Dateien in `sha`, deren Pfad `wanted` trifft.
    pub(crate) fn fingerprint(
        &self,
        sha: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<String, GitError> {
        let tree = self.inner.find_commit(Oid::from_str(sha)?)?.tree()?;
        let mut found = String::new();
        tree.walk(TreeWalkMode::PreOrder, |dir, entry| {
            if let Ok(name) = entry.name() {
                let path = format!("{dir}{name}");
                if wanted(&path) {
                    found.push_str(&format!("{} {path}\n", entry.id()));
                }
            }
            TreeWalkResult::Ok
        })?;
        Ok(blob_id(found.as_bytes()).unwrap_or_default())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn lay_out_fuehrt_keine_git_filter_aus() {
        let dir = tempfile::tempdir().unwrap();
        let stage_dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("filter-lief");
        let repo = Repo::init(dir.path()).unwrap();
        repo.set_identity("Test", "test@example.org").unwrap();
        fs::write(dir.path().join(".gitattributes"), "*.txt filter=evil\n").unwrap();
        fs::write(dir.path().join("a.txt"), "hallo\n").unwrap();
        repo.stage(&[".gitattributes", "a.txt"]).unwrap();
        let sha = repo.commit("init").unwrap();

        let cmd = format!("sh -c 'touch \"{}\" && cat'", marker.display());
        repo.inner
            .config()
            .unwrap()
            .set_str("filter.evil.smudge", &cmd)
            .unwrap();
        repo.inner
            .config()
            .unwrap()
            .set_bool("filter.evil.required", true)
            .unwrap();

        let stage = Stage::new(stage_dir.path()).unwrap();
        repo.lay_out(&stage, &sha).unwrap();
        assert!(!marker.exists(), "Git-Filter darf nicht ausgeführt werden");
        assert_eq!(
            fs::read_to_string(stage.tree().join("a.txt")).unwrap(),
            "hallo\n"
        );
    }
}
