//! Abgleich mit Remotes: holen, pullen, pushen, Remotes verwalten sowie
//! Merge und Rebase mit Konfliktlösung (ADR-0020).
//!
//! Alles, was das Netz oder eine Folge von Commits betrifft, läuft über das
//! installierte `git`. So greifen SSH-Schlüssel, Agent, Hooks und eigene
//! Einstellungen des Nutzers wie gewohnt, und Rebase verhält sich genau wie auf
//! der Kommandozeile. Lesende Abfragen und das Verwalten der Remotes erledigt
//! libgit2 direkt.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use git2::{IndexConflict, RepositoryState};
use serde::Serialize;

use super::error::GitError;
use super::hooks::HookCall;
use super::leftover::Leftover;
use super::native::{Extra, GitOutput, command_error};
use super::push::network_error;
use super::repo::{Repo, check_relative, contained_path};
use crate::care::GitAuth;

/// Ein eingetragenes Remote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Remote {
    pub name: String,
    pub url: String,
    /// Abweichende Push-Adresse, falls eingetragen.
    pub push_url: Option<String>,
}

/// Laufender Vorgang, der erst abgeschlossen oder abgebrochen werden muss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    None,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Other,
}

/// Stand des aktuellen Branches gegenüber seinem Upstream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncState {
    pub branch: Option<String>,
    /// z. B. `origin/main`.
    pub upstream: Option<String>,
    /// Remote des Upstreams, sonst das Remote, auf das ein erster Push ginge.
    pub remote: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub operation: Operation,
    /// Dateien mit ungelösten Konflikten.
    pub conflicts: Vec<String>,
    /// Beim Rebase: aktueller Schritt und Gesamtzahl.
    pub step: Option<(usize, usize)>,
    /// Was gerade eingearbeitet wird (Branch oder Commit-Betreff).
    pub incoming: Option<String>,
    /// Letztes Holen, Sekunden seit 1970-01-01 UTC.
    pub last_fetch: Option<i64>,
}

/// Wie ein Pull die neuen Commits einarbeitet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PullMode {
    Merge,
    Rebase,
}

/// Ergebnis von Pull, Merge, Rebase und Fortsetzen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum SyncOutcome {
    /// Neue Commits wurden eingearbeitet.
    Done { summary: String },
    /// Es gab nichts einzuarbeiten.
    UpToDate,
    /// Angehalten: diese Dateien brauchen eine Entscheidung.
    Conflicts { files: Vec<String> },
    /// Nicht ausgeführt: Hier stehen noch Konfliktzeichen (ADR-0102).
    Markers { found: Vec<Leftover> },
}

/// Ein Abschnitt einer Datei mit Konfliktmarkern.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Segment {
    Text {
        text: String,
    },
    Conflict {
        ours: String,
        base: Option<String>,
        theirs: String,
    },
}

/// Alles, was der Konflikt-Editor zu einer Datei braucht.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConflictFile {
    pub path: String,
    /// Datei im Arbeitsordner, zerlegt an den Konfliktmarkern.
    pub segments: Vec<Segment>,
    /// Ganze Datei in „unserer“ Fassung, `None` wenn dort gelöscht.
    pub ours: Option<String>,
    pub theirs: Option<String>,
    pub base: Option<String>,
    /// Binärdatei: nur ganze Fassungen wählbar.
    pub binary: bool,
}

impl Repo {
    pub fn remotes(&self) -> Result<Vec<Remote>, GitError> {
        let names = self.inner.remotes()?;
        let mut list = Vec::new();
        for name in names.iter().flatten() {
            let remote = self.inner.find_remote(name)?;
            list.push(Remote {
                name: name.to_string(),
                url: remote.url().unwrap_or_default().to_string(),
                push_url: remote.pushurl().ok().flatten().map(String::from),
            });
        }
        Ok(list)
    }

    pub fn add_remote(&self, name: &str, url: &str) -> Result<(), GitError> {
        check_remote_name(name)?;
        check_url(url)?;
        if self.inner.find_remote(name).is_ok() {
            return Err(GitError::Git(format!("Das Remote „{name}“ gibt es schon")));
        }
        self.inner.remote(name, url.trim())?;
        Ok(())
    }

    pub fn set_remote_url(&self, name: &str, url: &str) -> Result<(), GitError> {
        check_url(url)?;
        self.find_remote(name)?;
        self.inner.remote_set_url(name, url.trim())?;
        Ok(())
    }

    pub fn rename_remote(&self, name: &str, new_name: &str) -> Result<(), GitError> {
        check_remote_name(new_name)?;
        self.find_remote(name)?;
        let problems = self.inner.remote_rename(name, new_name)?;
        if let Some(problem) = problems.iter().flatten().next() {
            return Err(GitError::Git(format!(
                "Umbenannt, aber eine Regel blieb unverändert: {problem}"
            )));
        }
        Ok(())
    }

    pub fn remove_remote(&self, name: &str) -> Result<(), GitError> {
        self.find_remote(name)?;
        self.inner.remote_delete(name)?;
        Ok(())
    }

    /// Stand des aktuellen Branches, laufender Vorgang und Konflikte.
    pub fn sync_state(&self) -> Result<SyncState, GitError> {
        let git_dir = self.inner.path().to_path_buf();
        // Beim Rebase steht HEAD lose, der eigentliche Branch steht im Rebase-Ordner.
        let branch = self
            .head_branch_name()
            .filter(|_| !self.inner.head_detached().unwrap_or(false))
            .or_else(|| rebase_branch(&git_dir));
        let local = branch
            .as_ref()
            .and_then(|b| self.inner.find_branch(b, git2::BranchType::Local).ok());
        let upstream = local.as_ref().and_then(|b| b.upstream().ok());
        let (ahead, behind) = match (&local, &upstream) {
            (Some(l), Some(u)) => match (l.get().target(), u.get().target()) {
                (Some(a), Some(b)) => self.inner.graph_ahead_behind(a, b)?,
                _ => (0, 0),
            },
            _ => (0, 0),
        };
        let upstream_name = upstream
            .as_ref()
            .and_then(|u| u.name().ok().map(String::from));
        let remote = branch
            .as_ref()
            .and_then(|b| self.upstream_remote(b))
            .or_else(|| self.default_remote());

        let operation = match self.inner.state() {
            RepositoryState::Clean => Operation::None,
            RepositoryState::Merge => Operation::Merge,
            RepositoryState::Rebase
            | RepositoryState::RebaseInteractive
            | RepositoryState::RebaseMerge => Operation::Rebase,
            RepositoryState::CherryPick | RepositoryState::CherryPickSequence => {
                Operation::CherryPick
            }
            RepositoryState::Revert | RepositoryState::RevertSequence => Operation::Revert,
            _ => Operation::Other,
        };
        let (step, incoming) = match operation {
            Operation::Rebase => rebase_progress(&git_dir),
            Operation::Merge => (None, merge_incoming(&git_dir)),
            _ => (None, None),
        };
        let last_fetch = std::fs::metadata(git_dir.join("FETCH_HEAD"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);

        Ok(SyncState {
            branch,
            upstream: upstream_name,
            remote,
            ahead,
            behind,
            operation,
            conflicts: self.conflicted_paths()?,
            step,
            incoming,
            last_fetch,
        })
    }

    /// Holt neue Commits eines Remotes, ohne etwas am Arbeitsordner zu ändern.
    pub fn fetch(&self, remote: &str, auth: Option<&GitAuth>) -> Result<(), GitError> {
        self.find_remote(remote)?;
        let url = auth
            .is_some()
            .then(|| self.remote_fetch_url(remote))
            .flatten();
        self.git_with(
            &["fetch", "--prune", "--tags", remote],
            &Extra {
                auth,
                url: url.as_deref(),
                ..Extra::default()
            },
        )
        .map(|_| ())
        .map_err(network_error)
    }

    /// Wie [`Self::fetch`], wenn niemand am Rechner sitzt: Fragt nie nach
    /// Kennwörtern oder unbekannten Servern und gibt nach `limit` auf.
    pub fn fetch_unattended(
        &self,
        remote: &str,
        auth: Option<&GitAuth>,
        limit: Duration,
    ) -> Result<(), GitError> {
        self.find_remote(remote)?;
        let url = auth
            .is_some()
            .then(|| self.remote_fetch_url(remote))
            .flatten();
        // `core.sshCommand` aus dem Repository nie übernehmen (Code aus dem Projekt).
        let ssh = std::env::var("GIT_SSH_COMMAND")
            .ok()
            // Eigene Programme wie plink kennen die Angabe nicht.
            .or_else(|| std::env::var_os("GIT_SSH").is_none().then(|| "ssh".into()));
        let cancel = Arc::new(AtomicBool::new(false));
        let own = Self::open(self.workdir()?)?.stoppable(&cancel);
        let (done, wait) = mpsc::channel::<()>();
        let timer = std::thread::spawn(move || {
            let late = wait.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout);
            if late {
                cancel.store(true, Ordering::SeqCst);
            }
            late
        });
        let out = own.launch(
            &[
                "-c",
                "core.sshCommand=",
                "fetch",
                "--prune",
                "--tags",
                remote,
            ],
            &Extra {
                auth,
                url: url.as_deref(),
                network: true,
                ..Extra::default()
            },
            |cmd| {
                cmd.env("GCM_INTERACTIVE", "never")
                    .env("GIT_ASKPASS", "")
                    .env("SSH_ASKPASS_REQUIRE", "never");
                if let Some(ssh) = ssh {
                    cmd.env("GIT_SSH_COMMAND", format!("{ssh} -o BatchMode=yes"));
                }
            },
        );
        drop(done);
        if timer.join().unwrap_or(false) {
            return Err(GitError::Git(format!(
                "Der Dienst hat nach {} Minuten nicht geantwortet.",
                limit.as_secs().div_ceil(60)
            )));
        }
        out.map(|_| ()).map_err(network_error)
    }

    /// Holt den Upstream und arbeitet ihn per Merge oder Rebase ein.
    pub fn pull(&self, mode: PullMode, auth: Option<&GitAuth>) -> Result<SyncOutcome, GitError> {
        self.require_clean_operation()?;
        let state = self.sync_state()?;
        let (Some(_), Some(upstream), Some(remote)) =
            (&state.branch, &state.upstream, &state.remote)
        else {
            return Err(GitError::Git(
                "Dieser Branch folgt noch keinem Remote-Branch. Pushe ihn zuerst.".into(),
            ));
        };
        self.fetch(remote, auth)?;
        match mode {
            PullMode::Merge => self.merge(upstream),
            PullMode::Rebase => self.rebase(upstream),
        }
    }

    /// Überträgt den aktuellen Branch. Ohne Upstream wird er beim
    /// Standard-Remote angelegt und als Upstream eingetragen.
    pub fn push(&self, auth: Option<&GitAuth>) -> Result<String, GitError> {
        self.require_clean_operation()?;
        let state = self.sync_state()?;
        let branch = state
            .branch
            .ok_or_else(|| GitError::Git("Kein Branch ausgecheckt (losgelöster HEAD).".into()))?;
        let remote = state
            .remote
            .ok_or_else(|| GitError::Git("Das Repository hat noch kein Remote.".into()))?;
        let target = match &state.upstream {
            Some(up) => up
                .strip_prefix(&format!("{remote}/"))
                .unwrap_or(&branch)
                .to_string(),
            None => branch.clone(),
        };
        let refspec = format!("refs/heads/{branch}:refs/heads/{target}");
        self.push_refs(&remote, &[refspec], state.upstream.is_none(), auth)?;
        Ok(format!("{remote}/{target}"))
    }

    /// Führt `target` (Branch, `origin/main` …) in den aktuellen Branch zusammen.
    pub fn merge(&self, target: &str) -> Result<SyncOutcome, GitError> {
        self.require_clean_operation()?;
        if target.is_empty() || target.starts_with('-') {
            return Err(GitError::InvalidName(target.to_string()));
        }
        let before = self.head_id();
        let result = self.git(
            &[
                "-c",
                "merge.conflictStyle=diff3",
                "merge",
                "--no-edit",
                // Erst fragen die Hooks, dann wird committet.
                "--no-commit",
                target,
            ],
            None,
        );
        if result.is_ok() && self.inner.state() == RepositoryState::Merge {
            return self.finish_merge(before);
        }
        self.outcome(result, before)
    }

    /// Wie [`Repo::merge`], aber nur, wenn `target` keine Konfliktzeichen
    /// mitbringt außer denen, die der Mensch als Absicht bestätigt hat.
    pub fn merge_accepting(
        &self,
        target: &str,
        accepted: &[Leftover],
    ) -> Result<SyncOutcome, GitError> {
        let tip = self.commit_at(target);
        if let (Some(tip), Some(head)) = (tip, self.head_id()) {
            let found = Leftover::open(self.leftovers_between(head, tip.id())?, accepted);
            if !found.is_empty() {
                return Ok(SyncOutcome::Markers { found });
            }
        }
        self.merge(target)
    }

    /// `None`, wenn es `name` nicht gibt. Das erklärt dann Git selbst.
    fn commit_at(&self, name: &str) -> Option<git2::Commit<'_>> {
        self.inner.revparse_single(name).ok()?.peel_to_commit().ok()
    }

    /// Committet einen konfliktfreien Merge. Lehnt ein Hook ab, bleibt der Merge
    /// offen und lässt sich fortsetzen oder abbrechen.
    fn finish_merge(&self, before: Option<git2::Oid>) -> Result<SyncOutcome, GitError> {
        self.commit_merge()?;
        let _ = self.run_hook(
            "post-merge",
            &HookCall {
                args: &["0"],
                ..HookCall::default()
            },
        );
        self.outcome(Ok(GitOutput::failed("")), before)
    }

    /// Setzt die eigenen Commits auf `onto` neu auf.
    pub fn rebase(&self, onto: &str) -> Result<SyncOutcome, GitError> {
        self.require_clean_operation()?;
        if onto.starts_with('-') {
            return Err(GitError::InvalidName(onto.to_string()));
        }
        self.run_hook(
            "pre-rebase",
            &HookCall {
                args: &[onto],
                ..HookCall::default()
            },
        )?;
        let before = self.head_id();
        let result = self.git(&["-c", "merge.conflictStyle=diff3", "rebase", onto], None);
        self.outcome(result, before)
    }

    /// Wendet einen einzelnen Commit per Cherry-Pick auf den aktuellen Branch an.
    pub fn cherry_pick(&self, commit: &str) -> Result<SyncOutcome, GitError> {
        let rev = commit.trim();
        if rev.is_empty() || rev.starts_with('-') {
            return Err(GitError::InvalidName(commit.to_string()));
        }
        let before = self.head_id();
        let result = self.git(
            &["-c", "merge.conflictStyle=diff3", "cherry-pick", rev],
            None,
        );
        self.outcome(result, before)
    }

    /// Wie [`Repo::cherry_pick`], prüft aber vorher wie [`Repo::merge_accepting`].
    pub fn cherry_pick_accepting(
        &self,
        commit: &str,
        accepted: &[Leftover],
    ) -> Result<SyncOutcome, GitError> {
        let picked = self.commit_at(commit.trim());
        if let Some(picked) = picked
            && let Ok(parent) = picked.parent_id(0)
        {
            let found = self.leftovers_between(parent, picked.id())?;
            let found = Leftover::open(found, accepted);
            if !found.is_empty() {
                return Ok(SyncOutcome::Markers { found });
            }
        }
        self.cherry_pick(commit)
    }

    /// Wie [`Repo::continue_operation`], aber nur, wenn beim Lösen keine
    /// Konfliktzeichen stehen blieben.
    pub fn continue_accepting(&self, accepted: &[Leftover]) -> Result<SyncOutcome, GitError> {
        let found = Leftover::open(self.leftovers_staged()?, accepted);
        if self.conflicted_paths()?.is_empty() && !found.is_empty() {
            return Ok(SyncOutcome::Markers { found });
        }
        self.continue_operation()
    }

    /// Schließt einen angehaltenen Merge, Rebase oder Cherry-Pick ab, sobald alle
    /// Konflikte gelöst sind. Ein Rebase kann am nächsten Commit erneut anhalten.
    pub fn continue_operation(&self) -> Result<SyncOutcome, GitError> {
        let conflicts = self.conflicted_paths()?;
        if !conflicts.is_empty() {
            return Ok(SyncOutcome::Conflicts { files: conflicts });
        }
        let before = self.head_id();
        let result = match self.sync_state()?.operation {
            Operation::Merge => return self.finish_merge(before),
            Operation::CherryPick => self.git(
                &[
                    "-c",
                    "merge.conflictStyle=diff3",
                    "cherry-pick",
                    "--continue",
                    "--no-edit",
                ],
                None,
            ),
            Operation::Rebase => {
                let first = self.git(
                    &["-c", "merge.conflictStyle=diff3", "rebase", "--continue"],
                    None,
                );
                match first {
                    // Nach der Lösung bleibt vom Commit nichts übrig: überspringen.
                    Err(out) if self.conflicted_paths()?.is_empty() && is_empty_step(&out) => self
                        .git(
                            &["-c", "merge.conflictStyle=diff3", "rebase", "--skip"],
                            None,
                        ),
                    other => other,
                }
            }
            Operation::None => return Ok(SyncOutcome::UpToDate),
            _ => {
                return Err(GitError::Git(
                    "Dieser Vorgang lässt sich hier nicht fortsetzen.".into(),
                ));
            }
        };
        self.outcome(result, before)
    }

    /// Bricht Merge oder Rebase ab und stellt den Stand davor wieder her.
    pub fn abort_operation(&self) -> Result<(), GitError> {
        let args: &[&str] = match self.sync_state()?.operation {
            Operation::Merge => &["merge", "--abort"],
            Operation::Rebase => &["rebase", "--abort"],
            Operation::CherryPick => &["cherry-pick", "--abort"],
            Operation::Revert => &["revert", "--abort"],
            Operation::None => return Ok(()),
            Operation::Other => {
                return Err(GitError::Git(
                    "Unbekannter Vorgang, bitte in git abbrechen.".into(),
                ));
            }
        };
        self.git(args, None).map(|_| ()).map_err(command_error)
    }

    /// Fassungen einer Konfliktdatei für den Editor.
    pub fn conflict_file(&self, path: &str) -> Result<ConflictFile, GitError> {
        check_relative(path)?;
        let conflict = self
            .find_conflict(path)?
            .ok_or_else(|| GitError::Git(format!("{path} hat keinen Konflikt")))?;
        let blob = |entry: &Option<git2::IndexEntry>| -> Result<Option<Vec<u8>>, GitError> {
            Ok(match entry {
                Some(e) => Some(self.inner.find_blob(e.id)?.content().to_vec()),
                None => None,
            })
        };
        let (ours, theirs, base) = (
            blob(&conflict.our)?,
            blob(&conflict.their)?,
            blob(&conflict.ancestor)?,
        );
        let working = std::fs::read(self.root()?.join(path)).ok();
        let binary = [&ours, &theirs, &base, &working]
            .iter()
            .any(|b| b.as_deref().is_some_and(is_binary));
        let text = |b: Option<Vec<u8>>| b.map(|b| String::from_utf8_lossy(&b).into_owned());
        let segments = if binary {
            Vec::new()
        } else {
            parse_conflicts(&text(working).unwrap_or_default())
        };
        Ok(ConflictFile {
            path: path.to_string(),
            segments,
            ours: if binary { None } else { text(ours) },
            theirs: if binary { None } else { text(theirs) },
            base: if binary { None } else { text(base) },
            binary,
        })
    }

    /// Schreibt die gelöste Fassung und markiert den Konflikt als erledigt.
    /// `None` heißt: die Datei soll gelöscht sein.
    pub fn resolve_conflict(&self, path: &str, content: Option<&str>) -> Result<(), GitError> {
        let file = contained_path(&self.root()?, path)?;
        if self.find_conflict(path)?.is_none() {
            return Err(GitError::Git(format!("{path} hat keinen Konflikt")));
        }
        if std::fs::symlink_metadata(&file)
            .as_ref()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(GitError::InvalidPath(path.to_string()));
        }
        match content {
            Some(text) => {
                crate::storage::write_atomic(&file, text.as_bytes()).map_err(io_error)?;
            }
            None => match std::fs::symlink_metadata(&file) {
                Ok(m) if !m.is_dir() => std::fs::remove_file(&file).map_err(io_error)?,
                Ok(_) => return Err(GitError::InvalidPath(path.to_string())),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(io_error(e)),
            },
        }
        self.stage(&[path])
    }

    /// Wählt eine ganze Fassung (auch für Binärdateien).
    pub fn resolve_with_side(&self, path: &str, theirs: bool) -> Result<(), GitError> {
        let file = contained_path(&self.root()?, path)?;
        let conflict = self
            .find_conflict(path)?
            .ok_or_else(|| GitError::Git(format!("{path} hat keinen Konflikt")))?;
        if std::fs::symlink_metadata(&file)
            .as_ref()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(GitError::InvalidPath(path.to_string()));
        }
        let entry = if theirs { conflict.their } else { conflict.our };
        match entry {
            Some(e) => {
                let blob = self.inner.find_blob(e.id)?;
                crate::storage::write_atomic(&file, blob.content()).map_err(io_error)?;
            }
            None => {
                match std::fs::symlink_metadata(&file) {
                    Ok(m) if !m.is_dir() => std::fs::remove_file(&file).map_err(io_error)?,
                    Ok(_) => return Err(GitError::InvalidPath(path.to_string())),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(io_error(e)),
                }
                return self.stage(&[path]);
            }
        }
        self.stage(&[path])?;
        // Bei Git LFS steht in der Datei jetzt der Zeiger: Inhalt holen.
        if self.filter_of(path).is_some() {
            self.restore_from_index(path)?;
        }
        Ok(())
    }

    fn find_remote(&self, name: &str) -> Result<git2::Remote<'_>, GitError> {
        self.inner
            .find_remote(name)
            .map_err(|_| GitError::Git(format!("Kein Remote „{name}“")))
    }

    fn upstream_remote(&self, branch: &str) -> Option<String> {
        let config = self.inner.config().ok()?;
        config
            .get_string(&format!("branch.{branch}.remote"))
            .ok()
            .filter(|r| r != ".")
    }

    /// `origin`, sonst das einzige Remote.
    fn default_remote(&self) -> Option<String> {
        let names = self.inner.remotes().ok()?;
        let names: Vec<&str> = names.iter().flatten().collect();
        if names.contains(&"origin") {
            Some("origin".into())
        } else if names.len() == 1 {
            Some(names[0].to_string())
        } else {
            None
        }
    }

    pub(super) fn conflicted_paths(&self) -> Result<Vec<String>, GitError> {
        let index = self.fresh_index()?;
        if !index.has_conflicts() {
            return Ok(Vec::new());
        }
        let mut paths: Vec<String> = index
            .conflicts()?
            .flatten()
            .filter_map(|c| c.our.or(c.their).or(c.ancestor))
            .filter_map(|e| String::from_utf8(e.path).ok())
            .collect();
        paths.sort();
        paths.dedup();
        Ok(paths)
    }

    fn find_conflict(&self, path: &str) -> Result<Option<IndexConflict>, GitError> {
        let index = self.fresh_index()?;
        if !index.has_conflicts() {
            return Ok(None);
        }
        Ok(index.conflicts()?.flatten().find(|c| {
            [&c.our, &c.their, &c.ancestor]
                .iter()
                .any(|e| e.as_ref().is_some_and(|e| e.path == path.as_bytes()))
        }))
    }

    /// Index frisch von der Platte, denn `git` im Hintergrund hat ihn womöglich geändert.
    fn fresh_index(&self) -> Result<git2::Index, GitError> {
        let mut index = self.inner.index()?;
        index.read(true)?;
        Ok(index)
    }

    pub(super) fn rebasing(&self) -> bool {
        matches!(
            self.inner.state(),
            RepositoryState::Rebase
                | RepositoryState::RebaseInteractive
                | RepositoryState::RebaseMerge
                | RepositoryState::ApplyMailbox
                | RepositoryState::ApplyMailboxOrRebase
        )
    }

    pub(super) fn require_clean_operation(&self) -> Result<(), GitError> {
        if self.inner.state() != RepositoryState::Clean {
            return Err(GitError::Git(
                "Ein Merge oder Rebase ist noch nicht abgeschlossen. Löse die Konflikte oder brich ihn ab."
                    .into(),
            ));
        }
        Ok(())
    }

    fn head_id(&self) -> Option<git2::Oid> {
        self.inner.head().ok().and_then(|h| h.target())
    }

    fn root(&self) -> Result<PathBuf, GitError> {
        Ok(self.info()?.root)
    }

    /// Wertet einen Merge-, Rebase- oder Fortsetzen-Lauf aus.
    fn outcome(
        &self,
        result: Result<GitOutput, GitOutput>,
        before: Option<git2::Oid>,
    ) -> Result<SyncOutcome, GitError> {
        let conflicts = self.conflicted_paths()?;
        if !conflicts.is_empty() {
            return Ok(SyncOutcome::Conflicts { files: conflicts });
        }
        match result {
            Ok(_) => {
                let after = self.head_id();
                if after == before && self.inner.state() == RepositoryState::Clean {
                    Ok(SyncOutcome::UpToDate)
                } else {
                    let summary = self
                        .head_commit()?
                        .and_then(|c| c.summary().ok().flatten().map(String::from))
                        .unwrap_or_default();
                    Ok(SyncOutcome::Done { summary })
                }
            }
            Err(out) => Err(command_error(out)),
        }
    }
}

fn is_empty_step(out: &GitOutput) -> bool {
    let all = format!("{}\n{}", out.stdout, out.stderr);
    all.contains("No changes") || all.contains("nothing to commit")
}

fn io_error(err: std::io::Error) -> GitError {
    GitError::Git(err.to_string())
}

fn check_remote_name(name: &str) -> Result<(), GitError> {
    if git2::Remote::is_valid_name(name.trim()) && name == name.trim() {
        Ok(())
    } else {
        Err(GitError::InvalidName(name.to_string()))
    }
}

/// Lehnt leere Adressen und solche ab, die git als Option lesen würde.
fn check_url(url: &str) -> Result<(), GitError> {
    super::clone::validate_clone_url(url).map(|_| ())
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8000).any(|b| *b == 0)
}

fn rebase_progress(git_dir: &Path) -> (Option<(usize, usize)>, Option<String>) {
    for dir in ["rebase-merge", "rebase-apply"] {
        let dir = git_dir.join(dir);
        if !dir.is_dir() {
            continue;
        }
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        let num = |name: &str| read(name).and_then(|t| t.trim().parse::<usize>().ok());
        let step = num("msgnum")
            .or_else(|| num("next"))
            .zip(num("end").or_else(|| num("last")));
        let incoming = read("message")
            .or_else(|| read("final-commit"))
            .and_then(|m| m.lines().next().map(String::from));
        return (step, incoming);
    }
    (None, None)
}

fn rebase_branch(git_dir: &Path) -> Option<String> {
    ["rebase-merge", "rebase-apply"].iter().find_map(|d| {
        let name = std::fs::read_to_string(git_dir.join(d).join("head-name")).ok()?;
        Some(name.trim().trim_start_matches("refs/heads/").to_string())
    })
}

fn merge_incoming(git_dir: &Path) -> Option<String> {
    let msg = std::fs::read_to_string(git_dir.join("MERGE_MSG")).ok()?;
    let line = msg.lines().next()?;
    // „Merge branch 'feature' into main“ bzw. „Merge remote-tracking branch 'origin/main'“
    let quoted = line.split('\'').nth(1);
    Some(quoted.unwrap_or(line).to_string())
}

/// Zerlegt Text mit Konfliktmarkern (auch im diff3-Stil mit `|||||||`).
pub fn parse_conflicts(text: &str) -> Vec<Segment> {
    enum Part {
        Text,
        Ours,
        Base,
        Theirs,
    }
    let mut segments = Vec::new();
    let mut plain = String::new();
    let (mut ours, mut base, mut theirs) = (String::new(), None::<String>, String::new());
    let mut part = Part::Text;
    let mut raw = String::new();

    for line in text.split_inclusive('\n') {
        let marker = |m: &str| line.starts_with(m) && !line.starts_with(&format!("{m}<"));
        match part {
            Part::Text if marker("<<<<<<<") => {
                raw = line.to_string();
                part = Part::Ours;
            }
            Part::Text => plain.push_str(line),
            Part::Ours if marker("|||||||") => {
                raw.push_str(line);
                base = Some(String::new());
                part = Part::Base;
            }
            Part::Ours | Part::Base if marker("=======") => {
                raw.push_str(line);
                part = Part::Theirs;
            }
            Part::Ours => {
                raw.push_str(line);
                ours.push_str(line);
            }
            Part::Base => {
                raw.push_str(line);
                base.get_or_insert_default().push_str(line);
            }
            Part::Theirs if marker(">>>>>>>") => {
                if !plain.is_empty() {
                    segments.push(Segment::Text {
                        text: std::mem::take(&mut plain),
                    });
                }
                segments.push(Segment::Conflict {
                    ours: std::mem::take(&mut ours),
                    base: base.take(),
                    theirs: std::mem::take(&mut theirs),
                });
                raw.clear();
                part = Part::Text;
            }
            Part::Theirs => {
                raw.push_str(line);
                theirs.push_str(line);
            }
        }
    }
    // Unvollständige Marker: als normalen Text behalten.
    if !matches!(part, Part::Text) {
        plain.push_str(&raw);
    }
    if !plain.is_empty() {
        segments.push(Segment::Text { text: plain });
    }
    segments
}

/// Erstellt einen sicheren Auftrag für einen Agenten zur Konfliktlösung im Projektordner.
pub fn conflict_agent_brief(conflicts: &[String], operation: Operation) -> String {
    let op = match operation {
        Operation::Merge => "Merge",
        Operation::Rebase => "Rebase",
        Operation::CherryPick => "Cherry-Pick",
        Operation::Revert => "Revert",
        _ => "Git-Vorgang",
    };
    let files = if conflicts.is_empty() {
        "- (keine Konfliktdateien gemeldet)".to_string()
    } else {
        conflicts
            .iter()
            .map(|f| format!("- {f}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "A {op} is currently paused with conflicts in this repository.\n\
         Resolve the conflicts in these files carefully while preserving the intent of both sides:\n\
         {files}\n\n\
         Rules:\n\
         - Inspect each conflict marker (`<<<<<<<`, `=======`, `>>>>>>>`) and resolve it cleanly.\n\
         - Run the project's tests/checks after resolving to verify nothing broke.\n\
         - Stage the resolved files (`git add <file>`).\n\
         - Do NOT run `git push`, `git reset --hard`, or abort the {op}. Stop after staging and summarize the resolution in German."
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn zerlegt_diff3_konflikt() {
        let text =
            "a\n<<<<<<< HEAD\nunser\n||||||| base\nalt\n=======\nderen\n>>>>>>> feature\nz\n";
        let segs = parse_conflicts(text);
        assert_eq!(
            segs,
            vec![
                Segment::Text { text: "a\n".into() },
                Segment::Conflict {
                    ours: "unser\n".into(),
                    base: Some("alt\n".into()),
                    theirs: "deren\n".into()
                },
                Segment::Text { text: "z\n".into() },
            ]
        );
    }

    #[test]
    fn zerlegt_einfachen_konflikt_ohne_basis() {
        let segs = parse_conflicts("<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b\n");
        assert_eq!(
            segs,
            vec![Segment::Conflict {
                ours: "x\n".into(),
                base: None,
                theirs: "y\n".into()
            }]
        );
    }

    #[test]
    fn unvollstaendige_marker_bleiben_text() {
        let text = "a\n<<<<<<< HEAD\nx\n";
        assert_eq!(
            parse_conflicts(text),
            vec![Segment::Text { text: text.into() }]
        );
    }

    #[test]
    fn gefaehrliche_adressen_werden_abgelehnt() {
        assert!(check_url("ext::sh -c touch% /tmp/x").is_err());
        assert!(check_url("--upload-pack=evil").is_err());
        assert!(check_url("").is_err());
        assert!(check_url("https://example.com/a/b.git").is_ok());
        assert!(check_url("git@example.com:a/b.git").is_ok());
    }

    #[test]
    fn cherry_pick_uebernimmt_commit_und_lehnt_optionen_ab() {
        let dir = tempfile::tempdir().unwrap();
        let run = |args: &[&str]| {
            let status = Command::new("git")
                .args(args)
                .current_dir(dir.path())
                .env("GIT_AUTHOR_NAME", "T")
                .env("GIT_AUTHOR_EMAIL", "t@example.com")
                .env("GIT_COMMITTER_NAME", "T")
                .env("GIT_COMMITTER_EMAIL", "t@example.com")
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        };
        run(&["init", "-b", "main"]);
        // Cherry-Pick läuft über System-git ohne die Umgebung oben und braucht
        // daher einen Autor im Repo (CI-Runner haben keinen globalen).
        run(&["config", "user.name", "T"]);
        run(&["config", "user.email", "t@example.com"]);
        std::fs::write(dir.path().join("a.txt"), "base\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "init"]);
        run(&["checkout", "-b", "feature"]);
        std::fs::write(dir.path().join("b.txt"), "pick\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "feat"]);
        let sha = String::from_utf8(
            Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(dir.path())
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let sha = sha.trim().to_string();
        run(&["checkout", "main"]);
        assert!(!dir.path().join("b.txt").exists());

        let repo = Repo::open(dir.path()).unwrap();
        assert!(repo.cherry_pick("--abort").is_err());
        assert!(repo.cherry_pick("").is_err());
        let outcome = repo.cherry_pick(&sha).unwrap();
        assert!(matches!(outcome, SyncOutcome::Done { .. }));
        // Unter Windows stellt Git Dateien je nach Einstellung mit CRLF her.
        let text = std::fs::read_to_string(dir.path().join("b.txt")).unwrap();
        assert_eq!(text.replace("\r\n", "\n"), "pick\n");
    }
}
