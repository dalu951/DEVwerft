//! Commits nach den Regeln des Repositorys: Hooks, Signaturpflicht, Git LFS und
//! Submodule (ADR-0045). Den Commit macht das installierte `git`; ohne Git geht
//! es nur, wenn das Repository nichts davon verlangt.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use git2::{AttrCheckFlags, AttrValue, Repository, RepositoryState, Signature};
use serde::Serialize;

use super::error::GitError;
use super::hooks::{COMMIT_HOOKS, HookCall};
use super::native::{Extra, GitOutput, command_error};
use super::repo::{Repo, check_relative, status_options};

/// Modus eines Submoduls im Index.
const GITLINK: u32 = 0o160_000;
/// So viele Pfade gehen höchstens in einen Aufruf.
const MAX_PATHS: usize = 500;

/// Was beim nächsten Commit gilt, damit die Oberfläche es vorher zeigen kann.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CommitRules {
    /// Aktive Hooks, z. B. `pre-commit`.
    pub hooks: Vec<String>,
    /// Commits werden signiert.
    pub signed: bool,
    /// Unter den Änderungen sind Dateien für Git LFS.
    pub lfs: bool,
    /// Was den Commit verhindern würde oder nicht hineingehört.
    pub problems: Vec<CommitProblem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CommitProblem {
    GitMissing,
    LfsMissing {
        path: String,
    },
    DirtySubmodule {
        path: String,
    },
    NestedRepository {
        path: String,
    },
    /// Verhindert nichts, ist aber selten gewollt (ADR-0102).
    ConflictMarkers {
        path: String,
        line: u32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Amend,
    Merge,
}

struct Draft<'a> {
    kind: Kind,
    message: &'a str,
    index: Option<&'a Path>,
    /// Ohne Git-Identität zeichnet DEVwerft selbst.
    stand_in: bool,
}

impl Repo {
    /// Stellt Dateien bereit. Gelöschte Dateien werden aus dem Index entfernt.
    pub fn stage(&self, paths: &[&str]) -> Result<(), GitError> {
        self.stage_into(paths, None)
    }

    pub(super) fn stage_into(&self, paths: &[&str], index: Option<&Path>) -> Result<(), GitError> {
        let mut filtered = false;
        for path in paths {
            check_relative(path)?;
            self.check_nested(path)?;
            if let Some(filter) = self.filter_of(path) {
                filtered = true;
                if filter == "lfs" {
                    self.ensure_lfs(path)?;
                }
            }
        }
        // Schon als gelöscht bereitgestellt: Git fände dazu nichts mehr.
        let root = self.workdir()?;
        let mut known = self.inner.index()?;
        known.read(false)?;
        let paths: Vec<&str> = paths
            .iter()
            .map(|p| p.trim_end_matches('/'))
            .filter(|p| {
                root.join(p).symlink_metadata().is_ok()
                    || (0..=3).any(|stage| known.get_path(Path::new(p), stage).is_some())
            })
            .collect();
        if paths.is_empty() {
            return Ok(());
        }
        if !self.has_git() {
            if filtered {
                return Err(GitError::GitNeeded);
            }
            return self.stage_without_git(&paths);
        }
        let list = paths.join("\0");
        self.git_with(
            &[
                "--literal-pathspecs",
                "add",
                "-A",
                "--pathspec-from-file=-",
                "--pathspec-file-nul",
            ],
            &Extra {
                input: Some(list.as_bytes()),
                index,
                ..Extra::default()
            },
        )
        .map(drop)
        .map_err(command_error)
    }

    fn stage_without_git(&self, paths: &[&str]) -> Result<(), GitError> {
        let root = self.workdir()?.to_path_buf();
        let mut index = self.inner.index()?;
        for path in paths {
            if root.join(path).symlink_metadata().is_ok() {
                index.add_path(Path::new(path))?;
            } else {
                index.remove_path(Path::new(path))?;
            }
        }
        index.write()?;
        Ok(())
    }

    /// Erstellt einen Commit aus dem Index und gibt die Commit-ID zurück.
    pub fn commit(&self, message: &str) -> Result<String, GitError> {
        self.commit_as(message, false)
    }

    /// Wie [`Repo::commit`]. Fehlt eine Git-Identität, zeichnet DEVwerft selbst,
    /// damit Einsteiger nichts einrichten müssen.
    pub fn commit_or_stand_in(&self, message: &str) -> Result<String, GitError> {
        self.commit_as(message, true)
    }

    fn commit_as(&self, message: &str, stand_in: bool) -> Result<String, GitError> {
        if message.trim().is_empty() {
            return Err(GitError::EmptyMessage);
        }
        // Ein Merge darf auch ohne eigene Änderung abgeschlossen werden.
        let merging = self.inner.state() == RepositoryState::Merge;
        if !merging && self.nothing_staged()? {
            return Err(GitError::NothingToCommit);
        }
        self.record(&Draft {
            kind: if merging { Kind::Merge } else { Kind::Normal },
            message,
            index: None,
            stand_in,
        })
    }

    /// Sichert genau diese Dateien des Projektordners in einem Commit, damit
    /// danach etwas anderes übernommen werden kann.
    pub fn secure(&self, files: &[String], message: &str) -> Result<String, GitError> {
        if let Some(head) = self.head_commit()? {
            let mut open = self.leftovers_since(&head.id().to_string())?;
            open.retain(|left| files.contains(&left.path));
            if let Some(left) = open.first() {
                return Err(GitError::Git(format!(
                    "In {} stehen ab Zeile {} noch Konfliktzeichen. Kläre das zuerst unter „Git“.",
                    left.path, left.line
                )));
            }
        }
        let paths: Vec<&str> = files.iter().map(String::as_str).collect();
        self.stage(&paths)?;
        self.commit(message)
    }

    /// Bessert den letzten Commit (HEAD) nach. Lehnt laufende Merges/Rebases ab.
    pub fn commit_amend(&self, message: &str) -> Result<String, GitError> {
        if message.trim().is_empty() {
            return Err(GitError::EmptyMessage);
        }
        if self.inner.state() != RepositoryState::Clean {
            return Err(GitError::Git(
                "Ein Merge oder Rebase läuft noch. Amend ist jetzt nicht möglich.".into(),
            ));
        }
        if self.head_commit()?.is_none() {
            return Err(GitError::Git(
                "Es gibt noch keinen Commit zum Ändern.".into(),
            ));
        }
        self.record(&Draft {
            kind: Kind::Amend,
            message,
            index: None,
            stand_in: false,
        })
    }

    /// Schließt einen vorbereiteten Merge mit der Nachricht von Git ab.
    pub(super) fn commit_merge(&self) -> Result<String, GitError> {
        let message = fs::read_to_string(self.inner.path().join("MERGE_MSG"))
            .unwrap_or_else(|_| "Merge".into());
        self.record(&Draft {
            kind: Kind::Merge,
            message: &message,
            index: None,
            stand_in: false,
        })
    }

    /// Committet nur `paths`. Alles andere, auch schon Bereitgestelltes, bleibt
    /// unangetastet. `None`, wenn es nichts zu tun gibt oder gerade kein
    /// normaler Commit möglich ist (Merge läuft, kein Branch, noch kein Commit).
    pub fn commit_only(&self, paths: &[&str], message: &str) -> Result<Option<String>, GitError> {
        if self.inner.state() != RepositoryState::Clean
            || self.inner.head_detached().unwrap_or(false)
            || self.head_commit()?.is_none()
        {
            return Ok(None);
        }
        let root = self.workdir()?.to_path_buf();
        let mut wanted = Vec::new();
        for path in paths {
            check_relative(path)?;
            if root.join(path).is_file() && !self.inner.is_path_ignored(Path::new(path))? {
                wanted.push(*path);
            }
        }
        if wanted.is_empty() {
            return Ok(None);
        }
        if !self.has_git() {
            return Err(GitError::GitNeeded);
        }
        // Ein eigener Index: der Stand von HEAD plus die gewünschten Dateien.
        let dir = tempfile::Builder::new()
            .prefix("devwerft-index-")
            .tempdir_in(self.git_dir())
            .map_err(|e| GitError::Git(e.to_string()))?;
        let index = dir.path().join("index");
        let extra = Extra {
            index: Some(&index),
            ..Extra::default()
        };
        self.git_with(&["read-tree", "HEAD"], &extra)
            .map_err(command_error)?;
        self.stage_into(&wanted, Some(&index))?;
        if self
            .git_with(&["diff-index", "--cached", "--quiet", "HEAD", "--"], &extra)
            .is_ok()
        {
            return Ok(None);
        }
        let id = self.record(&Draft {
            kind: Kind::Normal,
            message,
            index: Some(&index),
            stand_in: true,
        })?;
        self.unstage(&wanted)?;
        Ok(Some(id))
    }

    /// Was beim nächsten Commit gilt und was ihn verhindern würde.
    pub fn commit_rules(&self) -> Result<CommitRules, GitError> {
        let mut rules = CommitRules {
            signed: self.config_flag("commit.gpgSign"),
            ..CommitRules::default()
        };
        for hook in COMMIT_HOOKS {
            if self.has_hook(hook)? {
                rules.hooks.push(hook.to_string());
            }
        }
        let mut lfs_checked = false;
        for change in self.status()? {
            let path = change.path;
            match self.check_nested(&path) {
                Err(GitError::DirtySubmodule(path)) => {
                    rules.problems.push(CommitProblem::DirtySubmodule { path });
                }
                Err(GitError::NestedRepository(path)) => {
                    rules
                        .problems
                        .push(CommitProblem::NestedRepository { path });
                }
                Err(err) => return Err(err),
                Ok(()) => {}
            }
            if !lfs_checked && self.filter_of(&path).as_deref() == Some("lfs") {
                lfs_checked = true;
                rules.lfs = true;
                if self.has_git() && !self.lfs_available() {
                    rules.problems.push(CommitProblem::LfsMissing { path });
                }
            }
        }
        for left in self.leftovers_staged()? {
            rules.problems.push(CommitProblem::ConflictMarkers {
                path: left.path,
                line: left.line,
            });
        }
        if !self.has_git() && (rules.signed || rules.lfs || !rules.hooks.is_empty()) {
            rules.problems.push(CommitProblem::GitMissing);
        }
        Ok(rules)
    }

    /// Bricht ab, wenn in diesem Repository gar kein Commit gelingen kann. So
    /// arbeitet kein Agent lange für etwas, das sich nicht sichern lässt.
    pub fn require_committable(&self) -> Result<(), GitError> {
        let signed = self.config_flag("commit.gpgSign");
        let hooked = COMMIT_HOOKS
            .iter()
            .map(|h| self.has_hook(h))
            .collect::<Result<Vec<_>, _>>()?
            .contains(&true);
        let lfs = self
            .tracked_files()?
            .into_iter()
            .filter(|f| f.rsplit('/').next() == Some(".gitattributes"))
            .find(|f| {
                fs::read_to_string(self.inner.workdir().unwrap_or(Path::new("")).join(f))
                    .is_ok_and(|text| text.contains("filter=lfs"))
            });
        if !self.has_git() {
            return if signed || hooked || lfs.is_some() {
                Err(GitError::GitNeeded)
            } else {
                Ok(())
            };
        }
        match lfs {
            Some(file) if !self.lfs_available() => Err(GitError::LfsMissing(file)),
            _ => Ok(()),
        }
    }

    fn nothing_staged(&self) -> Result<bool, GitError> {
        let mut index = self.inner.index()?;
        index.read(false)?;
        let tree = index.write_tree()?;
        Ok(match self.head_commit()? {
            Some(commit) => commit.tree_id() == tree,
            None => index.is_empty(),
        })
    }

    /// Git-Ordner dieser Arbeitskopie, ohne symbolische Verweise.
    fn git_dir(&self) -> PathBuf {
        let dir = self.inner.path();
        // Der Pfad geht an `git` und an Hooks.
        dunce::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
    }

    fn record(&self, draft: &Draft<'_>) -> Result<String, GitError> {
        if !self.has_git() {
            return self.record_without_git(draft);
        }
        let call = |args| HookCall {
            args,
            index: draft.index,
            input: None,
        };
        let first = match draft.kind {
            Kind::Merge => "pre-merge-commit",
            _ => "pre-commit",
        };
        self.run_hook(first, &call(&[]))?;
        let message = self.message_after_hooks(draft)?;

        let mut args = vec![
            "-c",
            "user.useConfigOnly=true",
            "commit",
            "--no-verify",
            "--quiet",
            "--file=-",
            // Bei einem Merge stehen Hinweise von Git als Kommentar dabei.
            if draft.kind == Kind::Merge {
                "--cleanup=strip"
            } else {
                "--cleanup=whitespace"
            },
        ];
        if draft.kind == Kind::Amend {
            args.push("--amend");
        }
        let extra = Extra {
            input: Some(message.as_bytes()),
            index: draft.index,
            ..Extra::default()
        };
        let mut result = self.git_with(&args, &extra).map_err(commit_error);
        if draft.stand_in && matches!(result, Err(GitError::MissingIdentity)) {
            let mut named = vec![
                "-c",
                "user.name=DEVwerft",
                "-c",
                "user.email=devwerft@localhost",
            ];
            named.extend(&args);
            result = self.git_with(&named, &extra).map_err(commit_error);
        }
        result?;
        // Der Commit steht; was danach kommt, kann ihn nicht mehr ablehnen.
        let _ = self.run_hook("post-commit", &call(&[]));
        self.head_commit()?
            .map(|c| c.id().to_string())
            .ok_or_else(|| GitError::Git("Der Commit ist nicht auffindbar.".into()))
    }

    /// Reicht die Nachricht durch `prepare-commit-msg` und `commit-msg`.
    fn message_after_hooks(&self, draft: &Draft<'_>) -> Result<String, GitError> {
        let file = self.git_dir().join("COMMIT_EDITMSG");
        // Ein Agent könnte hier einen Verweis hinterlassen haben. Auch `git
        // commit` schreibt in diese Datei und würde ihm folgen.
        let clear = || match fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(GitError::Git(format!("COMMIT_EDITMSG: {e}")))
            }
            _ => Ok(()),
        };
        clear()?;
        let prepare = self.has_hook("prepare-commit-msg")?;
        if !prepare && !self.has_hook("commit-msg")? {
            return Ok(draft.message.to_string());
        }
        let io = |e: std::io::Error| GitError::Git(format!("COMMIT_EDITMSG: {e}"));
        crate::storage::write_atomic(&file, format!("{}\n", draft.message.trim_end()).as_bytes())
            .map_err(io)?;
        let path = file.to_string_lossy().into_owned();
        let source = if draft.kind == Kind::Merge {
            "merge"
        } else {
            "message"
        };
        for (hook, args) in [
            ("prepare-commit-msg", &[path.as_str(), source][..]),
            ("commit-msg", &[path.as_str()]),
        ] {
            let call = HookCall {
                args,
                index: draft.index,
                input: None,
            };
            self.run_hook(hook, &call)?;
        }
        // Nie einem Verweis folgen: Er könnte auf ein Geheimnis des Nutzers zeigen.
        if !file.symlink_metadata().map_err(io)?.is_file() {
            return Err(GitError::Git(
                "Ein Hook hat die Commit-Nachricht durch etwas anderes ersetzt.".into(),
            ));
        }
        let message = fs::read_to_string(&file).map_err(io)?;
        clear()?;
        if message.trim().is_empty() {
            return Err(GitError::EmptyMessage);
        }
        Ok(message)
    }

    /// Ohne installiertes Git: nur, wenn das Repository keine Regeln hat, die
    /// dabei still übergangen würden.
    fn record_without_git(&self, draft: &Draft<'_>) -> Result<String, GitError> {
        self.require_committable()?;
        if draft.kind == Kind::Merge {
            return Err(GitError::GitNeeded);
        }
        let mut index = self.inner.index()?;
        let tree = self.inner.find_tree(index.write_tree()?)?;
        let signature = match self.inner.signature() {
            Ok(signature) => signature,
            Err(_) if draft.stand_in => Signature::now("DEVwerft", "devwerft@localhost")?,
            Err(_) => return Err(GitError::MissingIdentity),
        };
        let head = self.head_commit()?;
        let id = match (&head, draft.kind) {
            (Some(head), Kind::Amend) => head.amend(
                Some("HEAD"),
                None,
                Some(&signature),
                None,
                Some(draft.message),
                Some(&tree),
            )?,
            _ => self.inner.commit(
                Some("HEAD"),
                &signature,
                &signature,
                draft.message,
                &tree,
                &head.iter().collect::<Vec<_>>(),
            )?,
        };
        Ok(id.to_string())
    }

    /// Filter laut `.gitattributes`, z. B. `lfs`.
    pub(super) fn filter_of(&self, path: &str) -> Option<String> {
        let value = self
            .inner
            .get_attr(Path::new(path), "filter", AttrCheckFlags::FILE_THEN_INDEX)
            .ok()?;
        match AttrValue::from_string(value) {
            AttrValue::String(name) if !name.is_empty() => Some(name.to_string()),
            _ => None,
        }
    }

    fn lfs_configured(&self) -> bool {
        ["filter.lfs.process", "filter.lfs.clean"]
            .iter()
            .any(|key| self.git(&["config", "--get", key], None).is_ok())
    }

    fn lfs_available(&self) -> bool {
        self.git(&["lfs", "version"], None).is_ok()
    }

    /// Sorgt dafür, dass Git die Datei als Zeiger ablegt. Ohne eingerichteten
    /// Filter nähme `git add` still den ganzen Inhalt.
    fn ensure_lfs(&self, path: &str) -> Result<(), GitError> {
        if !self.has_git() {
            return Err(GitError::GitNeeded);
        }
        if !self.lfs_available() {
            return Err(GitError::LfsMissing(path.to_string()));
        }
        if !self.lfs_configured() {
            self.git(&["lfs", "install", "--local", "--skip-repo"], None)
                .map_err(command_error)?;
        }
        Ok(())
    }

    /// Lehnt Ordner ab, deren Inhalt im Commit fehlen würde: Submodule mit
    /// ungesicherten Änderungen und fremde Repositories ohne `.gitmodules`.
    fn check_nested(&self, path: &str) -> Result<(), GitError> {
        let path = path.trim_end_matches('/');
        let dir = self.workdir()?.join(path);
        let is_dir = dir.symlink_metadata().is_ok_and(|m| m.is_dir());
        if !is_dir || dir.join(".git").symlink_metadata().is_err() {
            return Ok(());
        }
        let mut index = self.inner.index()?;
        index.read(false)?;
        let known = index
            .get_path(Path::new(path), 0)
            .is_some_and(|e| e.mode == GITLINK)
            || self
                .inner
                .find_submodule(path)
                .is_ok_and(|s| s.url().is_ok_and(|u| u.is_some()));
        if !known {
            return Err(GitError::NestedRepository(path.to_string()));
        }
        // Nur libgit2: Die Einstellungen des Submoduls sind nicht vor Agenten
        // geschützt, `git` könnte dort hinterlegte Befehle ausführen.
        let Ok(module) = Repository::open(&dir) else {
            return Ok(());
        };
        let mut options = status_options();
        options.include_untracked(true);
        if module.statuses(Some(&mut options))?.is_empty() {
            Ok(())
        } else {
            Err(GitError::DirtySubmodule(path.to_string()))
        }
    }

    /// Aus `paths` die Dateien, die nur scheinbar geändert sind. libgit2 kennt Git
    /// LFS nicht und vergleicht den Inhalt mit dem Zeiger. Und es hält eine Datei
    /// schon für geändert, wenn sie eine andere Länge hat als beim Commit, auch
    /// wenn beim Zurücksetzen unter Windows nur CRLF statt LF hineinkam.
    pub(super) fn only_seemingly_changed<'p>(
        &self,
        paths: impl Iterator<Item = &'p str>,
    ) -> HashSet<String> {
        let suspects: Vec<&str> = paths
            .filter(|p| self.filter_of(p).is_some() || self.other_line_ends(p))
            .collect();
        let mut same = HashSet::new();
        if suspects.is_empty() || !self.has_git() {
            return same;
        }
        for chunk in suspects.chunks(MAX_PATHS) {
            let mut args = vec![
                "--literal-pathspecs",
                "diff",
                "--no-ext-diff",
                "--name-only",
                "-z",
                "--",
            ];
            args.extend(chunk);
            let Ok(out) = self.git(&args, None) else {
                continue;
            };
            let changed: HashSet<&str> = out.stdout.split('\0').collect();
            same.extend(
                chunk
                    .iter()
                    .filter(|p| !changed.contains(**p))
                    .map(ToString::to_string),
            );
        }
        same
    }

    /// Ob die Datei CRLF enthält und eine andere Länge hat als im Index vermerkt.
    fn other_line_ends(&self, path: &str) -> bool {
        let entry = self
            .inner
            .index()
            .ok()
            .and_then(|index| index.get_path(Path::new(path), 0));
        let (Some(entry), Ok(root)) = (entry, self.workdir()) else {
            return false;
        };
        let file = root.join(path);
        fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() != u64::from(entry.file_size))
            && fs::read(&file).is_ok_and(|text| text.windows(2).any(|two| two == b"\r\n"))
    }
}

fn commit_error(out: GitOutput) -> GitError {
    // Mit `--quiet` schweigt Git, wenn nichts bereitsteht, z. B. weil ein Hook
    // alles zurückgenommen hat.
    if out.all().trim().is_empty() {
        GitError::NothingToCommit
    } else {
        command_error(out)
    }
}

/// Verhalten, wenn kein `git` installiert ist.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::ReviewSide;

    fn project() -> (tempfile::TempDir, Repo) {
        let dir = tempfile::tempdir().unwrap();
        let mut repo = Repo::init(dir.path()).unwrap();
        repo.set_identity("Test", "test@example.com").unwrap();
        set(&repo, "commit.gpgSign", "false");
        set(&repo, "core.hooksPath", ".git/hooks");
        repo.without_git = true;
        fs::write(dir.path().join("a.txt"), "a\n").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        (dir, repo)
    }

    fn set(repo: &Repo, key: &str, value: &str) {
        repo.inner.config().unwrap().set_str(key, value).unwrap();
    }

    #[test]
    fn einfache_projekte_gehen_weiter_ohne_git() {
        let (dir, repo) = project();
        repo.commit("a").unwrap();
        repo.create_branch("neu", true).unwrap();
        fs::write(dir.path().join("a.txt"), "b\n").unwrap();
        repo.discard_file("a.txt").unwrap();
        // Unter Windows stellt Git Dateien je nach Einstellung mit CRLF her.
        let text = fs::read_to_string(dir.path().join("a.txt")).unwrap();
        assert_eq!(text.replace("\r\n", "\n"), "a\n");
        fs::remove_file(dir.path().join("a.txt")).unwrap();
        fs::write(dir.path().join("b.txt"), "b\n").unwrap();
        repo.stage(&["a.txt", "b.txt"]).unwrap();
        repo.commit("b").unwrap();
        repo.commit_amend("besser").unwrap();
        assert_eq!(repo.log(5).unwrap()[0].summary, "besser");
        assert_eq!(repo.log(5).unwrap().len(), 2);
        repo.create_tag("v1", "v1").unwrap();
        assert!(repo.commit_rules().unwrap().problems.is_empty());
    }

    #[test]
    fn index_geht_auch_ohne_git() {
        let (dir, repo) = project();
        repo.unstage(&["a.txt"]).unwrap();
        assert!(repo.tracked_files().unwrap().is_empty());
        let lines = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        fs::write(dir.path().join("a.txt"), lines).unwrap();
        repo.stage(&["a.txt"]).unwrap();
        repo.commit("a").unwrap();

        let changed = lines.replace('1', "eins").replace('9', "neun");
        fs::write(dir.path().join("a.txt"), changed).unwrap();
        let first = |side| repo.review(side).unwrap()[0].hunks[0].id.clone();
        repo.accept_hunk("a.txt", &first(ReviewSide::Open)).unwrap();
        let staged = repo.diff("a.txt", true).unwrap();
        assert!(staged.contains("+eins") && !staged.contains("+neun"));
        repo.unaccept_hunk("a.txt", &first(ReviewSide::Accepted))
            .unwrap();
        assert_eq!(repo.diff("a.txt", true).unwrap(), "");
        repo.stage(&["a.txt"]).unwrap();
        repo.unstage(&["a.txt"]).unwrap();
        assert_eq!(repo.diff("a.txt", true).unwrap(), "");
    }

    #[test]
    fn regeln_werden_nie_still_uebergangen() {
        let (_dir, repo) = project();
        set(&repo, "commit.gpgSign", "true");
        assert!(matches!(repo.commit("a"), Err(GitError::GitNeeded)));
        assert_eq!(
            repo.commit_rules().unwrap().problems,
            [CommitProblem::GitMissing]
        );

        let (dir, repo) = project();
        fs::write(dir.path().join(".gitattributes"), "*.bin filter=lfs\n").unwrap();
        fs::write(dir.path().join("x.bin"), "x").unwrap();
        assert!(matches!(repo.stage(&["x.bin"]), Err(GitError::GitNeeded)));
        repo.stage(&[".gitattributes"]).unwrap();
        assert!(matches!(repo.commit("a"), Err(GitError::GitNeeded)));
    }

    #[cfg(unix)]
    #[test]
    fn hooks_verlangen_ein_installiertes_git() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, repo) = project();
        let hook = dir.path().join(".git/hooks/pre-commit");
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(repo.commit("a"), Err(GitError::GitNeeded)));
    }
}
