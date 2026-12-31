//! Git-Anbindung des Ablaufs: Branch anlegen, Änderungen sehen, committen,
//! pushen und den Pull Request beim passenden Git-Dienst öffnen.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::care::git_command;
use crate::checkpoint::Checkpoints;
use crate::design;
use crate::diagnostics;
use crate::forge::{AccountStore, HttpClient, NewPullRequest, SecretStore, client_for};
use crate::git::{GitError, Leftover, Repo};
use crate::process::HeldOutput;
use crate::proof::{TestFile, inventory};

use super::FlowError;
use super::engine::{Delivery, DeliveryReport, Workspace};
use super::progress::Progress;
use super::remote::{parse_remote, repo_for_account};

fn git_err(err: GitError) -> FlowError {
    match err {
        GitError::Hook { hook, reason } => FlowError::Hook { hook, reason },
        err => FlowError::Workspace(err.to_string()),
    }
}

/// So sichert „Mein Produkt“ offene Arbeit, die es auf einem Arbeitsbranch
/// vorfindet, bevor es auf den Hauptstand wechselt.
pub(crate) const PARKED: &str = "wip: Unterbrochener Versuch";

/// Löst solche Zwischenstände wieder in offene Arbeit auf. Sonst fände der
/// Ablauf am Ende nichts mehr zum Übergeben. `true`, wenn es welche gab.
fn unpark(repo: &Repo, root: &Path) -> Result<bool, FlowError> {
    let parked = repo
        .log(20)
        .map_err(git_err)?
        .iter()
        .take_while(|commit| commit.summary == PARKED)
        .count();
    if parked == 0 {
        return Ok(false);
    }
    let out = git_command(root, None)
        .args(["reset", "--quiet", "--mixed", &format!("HEAD~{parked}")])
        .held_output()
        .map_err(|err| {
            FlowError::Workspace(crate::toolbox::ToolboxError::not_started("git", &err))
        })?;
    if out.status.success() {
        Ok(true)
    } else {
        let reason = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(FlowError::Workspace(reason))
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

pub struct GitWorkspace {
    root: PathBuf,
    cancel: Arc<AtomicBool>,
    /// Ablage für die Stände und die Kennung des Ablaufs darin.
    stands: Option<(Checkpoints, String)>,
}

impl GitWorkspace {
    pub fn open(path: &Path) -> Result<Self, FlowError> {
        let repo = Repo::open(path).map_err(git_err)?;
        let root = repo.info().map_err(git_err)?.root;
        Ok(Self {
            root,
            cancel: Arc::default(),
            stands: None,
        })
    }

    /// Anhalten bricht damit auch einen laufenden Hook ab.
    pub fn stoppable(mut self, cancel: &Arc<AtomicBool>) -> Self {
        self.cancel = Arc::clone(cancel);
        self
    }

    /// Hält nach jedem Schritt die Dateien fest (ADR-0079).
    pub fn with_stands(mut self, stands: Checkpoints, flow: &str) -> Self {
        self.stands = Some((stands, flow.to_string()));
        self
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn repo(&self) -> Result<Repo, FlowError> {
        Repo::open(&self.root)
            .map(|repo| repo.stoppable(&self.cancel))
            .map_err(git_err)
    }
}

impl Workspace for GitWorkspace {
    fn start_branch(&mut self, name: &str) -> Result<(String, Option<String>), FlowError> {
        let repo = self.repo()?;
        if !repo.status().map_err(git_err)?.is_empty() {
            return Err(FlowError::Workspace(
                "Im Projekt gibt es ungespeicherte Änderungen. Committe oder verwirf sie zuerst, \
                 damit der Ablauf sauber auf einem eigenen Branch arbeiten kann."
                    .into(),
            ));
        }
        // Lieber jetzt anhalten als nach getaner Arbeit am Commit scheitern.
        repo.require_committable().map_err(git_err)?;
        let info = repo.info().map_err(git_err)?;
        let existing: Vec<String> = repo
            .branches()
            .map_err(git_err)?
            .into_iter()
            .map(|b| b.name)
            .collect();
        let mut branch = name.to_string();
        let mut n = 2;
        while existing.contains(&branch) {
            branch = format!("{name}-{n}");
            n += 1;
        }
        repo.create_branch(&branch, true).map_err(git_err)?;
        Ok((branch, info.head_branch))
    }

    fn resume(&mut self, progress: &Progress) -> Result<(), FlowError> {
        let repo = self.repo()?;
        let clean = repo.status().map_err(git_err)?.is_empty();
        let elsewhere =
            repo.info().map_err(git_err)?.head_branch.as_ref() != Some(&progress.branch);
        if elsewhere {
            if !clean {
                return Err(FlowError::Workspace(format!(
                    "Im Projekt gibt es ungespeicherte Änderungen, die nicht zu diesem Ablauf \
                     gehören. Committe oder verwirf sie zuerst, dann geht es auf „{}“ weiter.",
                    progress.branch
                )));
            }
            repo.switch_branch(&progress.branch).map_err(git_err)?;
        }
        // Angefangenes auf dem Branch bleibt liegen, der Agent macht damit
        // weiter. Nur wenn dort nichts mehr liegt, kommt der letzte Stand zurück.
        if clean
            && !unpark(&repo, &self.root)?
            && progress.commit.is_none()
            && self.head() == progress.start
            && let (Some((stands, flow)), Some(files)) = (&self.stands, &progress.files)
        {
            stands
                .restore(&self.root, flow, files, now())
                .map_err(|err| FlowError::Workspace(err.to_string()))?;
        }
        Ok(())
    }

    fn head(&self) -> Option<String> {
        Some(self.repo().ok()?.log(1).ok()?.first()?.id.clone())
    }

    fn snapshot(&mut self) -> Option<String> {
        let (stands, flow) = self.stands.as_ref()?;
        stands
            .create(&self.root, flow, now())
            .unwrap_or_else(|err| {
                diagnostics::fault("Stand nach dem Schritt nicht festgehalten", err);
                None
            })
    }

    fn unchanged_since(&self, snapshot: &str) -> bool {
        self.stands.as_ref().is_some_and(|(stands, flow)| {
            stands
                .outlook(&self.root, flow, snapshot)
                .is_ok_and(|outlook| outlook.total == 0)
        })
    }

    fn tests_since(&self, start: &str) -> Option<(Vec<TestFile>, Vec<TestFile>)> {
        match self.repo().and_then(|r| r.since(start).map_err(git_err)) {
            Ok(files) => Some(inventory(&files)),
            Err(err) => {
                diagnostics::fault("Tests nicht verglichen", err);
                None
            }
        }
    }

    fn leftovers_since(&self, start: &str) -> Vec<Leftover> {
        self.repo()
            .and_then(|r| r.leftovers_since(start).map_err(git_err))
            .unwrap_or_else(|err| {
                diagnostics::fault("Konfliktzeichen nicht gesucht", err);
                Vec::new()
            })
    }

    fn changed_files(&self) -> Result<Vec<String>, FlowError> {
        Ok(self
            .repo()?
            .status()
            .map_err(git_err)?
            .into_iter()
            .map(|c| c.path)
            .collect())
    }

    fn read_file(&self, path: &str) -> Option<String> {
        if Path::new(path).is_absolute() || path.split(['/', '\\']).any(|p| p == "..") {
            return None;
        }
        fs::read_to_string(self.root.join(path)).ok()
    }

    fn commit_all(&mut self, message: &str) -> Result<String, FlowError> {
        let repo = self.repo()?;
        let paths = self.changed_files()?;
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        repo.stage(&refs).map_err(git_err)?;
        repo.commit(message).map_err(git_err)
    }

    fn design_brief(&self) -> Option<String> {
        design::brief(&self.root)
    }

    fn refresh_design(&mut self) -> Result<(), FlowError> {
        design::sync(&self.root)
            .map(|_| ())
            .map_err(|err| FlowError::Workspace(err.to_string()))
    }
}

/// Pusht mit dem Git des Systems (nutzt die vorhandene Anmeldung des Nutzers)
/// und öffnet den Pull Request über das verbundene Konto, dessen Host zum
/// Remote `origin` passt.
pub struct ForgeDelivery<'a, S: SecretStore, H: HttpClient> {
    pub root: PathBuf,
    pub accounts: AccountStore<'a, S>,
    pub http: &'a H,
    /// Bricht einen laufenden Push ab.
    pub cancel: Arc<AtomicBool>,
}

impl<S: SecretStore, H: HttpClient> Delivery for ForgeDelivery<'_, S, H> {
    fn publish(
        &mut self,
        branch: &str,
        base: Option<&str>,
        title: &str,
        body: &str,
    ) -> Result<DeliveryReport, FlowError> {
        let repo = Repo::open(&self.root)
            .map_err(git_err)?
            .stoppable(&self.cancel);
        let Some(url) = repo.remote_url("origin") else {
            return Ok(DeliveryReport {
                pr_url: None,
                note: "Kein Remote „origin“: Der Branch bleibt lokal.".into(),
            });
        };
        repo.push_refs(
            "origin",
            &[format!("refs/heads/{branch}:refs/heads/{branch}")],
            true,
            None,
        )
        .map_err(|e| FlowError::Delivery(format!("Push nicht möglich: {e}")))?;
        let Some(remote) = parse_remote(&url) else {
            return Ok(DeliveryReport {
                pr_url: None,
                note: "Branch gepusht. Das Remote gehört zu keinem bekannten Git-Dienst.".into(),
            });
        };
        let accounts = self
            .accounts
            .list()
            .map_err(|e| FlowError::Delivery(e.to_string()))?;
        let Some((account, full_name)) = accounts
            .iter()
            .find_map(|a| repo_for_account(a, &remote).map(|r| (a, r)))
        else {
            return Ok(DeliveryReport {
                pr_url: None,
                note: format!(
                    "Branch gepusht. Für {} ist kein Konto verbunden, daher kein Pull Request.",
                    remote.host
                ),
            });
        };
        let Some(base) = base else {
            return Ok(DeliveryReport {
                pr_url: None,
                note: "Branch gepusht. Kein Basis-Branch bekannt, daher kein Pull Request.".into(),
            });
        };
        let delivery = |e: crate::forge::ForgeError| FlowError::Delivery(e.to_string());
        let token = self.accounts.token(account).map_err(delivery)?;
        let forge = client_for(account, &token, self.http).map_err(delivery)?;
        let pr = forge
            .create_pull_request(
                &full_name,
                &NewPullRequest {
                    title: title.to_string(),
                    head: branch.to_string(),
                    base: base.to_string(),
                    body: body.to_string(),
                },
            )
            .map_err(delivery)?;
        Ok(DeliveryReport {
            pr_url: Some(pr.html_url),
            note: format!("Pull Request #{} geöffnet.", pr.number),
        })
    }
}
