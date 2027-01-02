//! Spiegel: Kopien eines Projekts bei weiteren Git-Diensten. Übertragen werden
//! Branches und Tags, nie ungesicherte Dateien. Ein Spiegel überschreibt nur,
//! was er selbst dorthin gebracht hat, und löscht nichts.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use git2::{ObjectType, Oid, Repository, TreeWalkMode, TreeWalkResult};
use serde::Serialize;

use super::BackupError;
use super::command::{git, git_for, run};
use crate::care::leaks::trace;
use crate::care::{GitAuth, scan_secrets};
use crate::git::WORKTREE_BRANCH_PREFIX;

/// Verweis (`refs/heads/main`) → Objekt.
pub type Refs = BTreeMap<String, String>;

const BATCH: usize = 40;
const MAX_SCAN: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub name: String,
    pub new: String,
    /// Stand im Ziel, `None` wenn es den Verweis dort noch nicht gibt.
    pub old: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MirrorPlan {
    pub updates: Vec<Update>,
    /// Im Ziel von anderer Seite geändert: wird nicht überschrieben.
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct MirrorOutcome {
    /// Stand im Ziel, den DEVwerft übertragen oder gleich vorgefunden hat.
    pub pushed: Refs,
    pub updated: usize,
    pub conflicts: Vec<String>,
}

/// Branches und Tags, die gespiegelt werden. Arbeitskopien paralleler Agenten
/// sind Zwischenstände und bleiben hier.
pub fn local_refs(root: &Path) -> Result<Refs, BackupError> {
    let out = run(
        git(root, None, None).args([
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads",
            "refs/tags",
        ]),
        None,
    )?
    .ok()?;
    let internal = format!("refs/heads/{WORKTREE_BRANCH_PREFIX}");
    Ok(out
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(_, name)| !name.starts_with(&internal))
        .map(|(id, name)| (name.to_string(), id.to_string()))
        .collect())
}

/// Was zu übertragen ist. `contains(alt, neu)` sagt, ob `neu` auf `alt` aufbaut.
pub fn plan_mirror(
    local: &Refs,
    target: &Refs,
    pushed: &Refs,
    contains: impl Fn(&str, &str) -> bool,
) -> MirrorPlan {
    let mut plan = MirrorPlan::default();
    for (name, new) in local {
        let old = target.get(name);
        let ours = old.is_none_or(|old| {
            pushed.get(name) == Some(old) || (name.starts_with("refs/heads/") && contains(old, new))
        });
        if old == Some(new) {
            continue;
        } else if ours {
            plan.updates.push(Update {
                name: name.clone(),
                new: new.clone(),
                old: old.cloned(),
            });
        } else {
            plan.conflicts.push(name.clone());
        }
    }
    plan
}

/// Gleicht das Ziel ab. Beim ersten Mal (`pushed` leer) muss das Ziel leer sein
/// oder zum selben Projekt gehören. `settled` sind die Prüfsummen der Schlüssel,
/// um die sich der Mensch schon gekümmert hat.
pub fn run_mirror(
    root: &Path,
    url: &str,
    auth: Option<&GitAuth>,
    pushed: &Refs,
    settled: &BTreeSet<String>,
) -> Result<MirrorOutcome, BackupError> {
    let local = local_refs(root)?;
    let target = target_refs(root, url, auth)?;
    let repo = Repository::open(root).map_err(git_error)?;
    let plan = plan_mirror(&local, &target, pushed, |old, new| {
        let (Ok(old), Ok(new)) = (Oid::from_str(old), Oid::from_str(new)) else {
            return false;
        };
        repo.graph_descendant_of(new, old).unwrap_or(false)
    });
    if pushed.is_empty() {
        let related = target.iter().any(|(name, id)| {
            local.get(name) == Some(id) || plan.updates.iter().any(|u| u.old.as_ref() == Some(id))
        });
        if let Some(name) = plan
            .conflicts
            .first()
            .or_else(|| target.keys().next().filter(|_| !related))
        {
            return Err(BackupError::ForeignTarget(short(name).to_string()));
        }
    }
    let tips = plan.updates.iter().map(|u| u.new.as_str());
    if let Some(found) = secrets_in(&repo, tips, settled)? {
        return Err(found);
    }
    if let Some(found) = secrets_before(&repo, &plan.updates, pushed, settled)? {
        return Err(found);
    }

    // Was im Ziel gleich steht, gilt als unser Stand.
    let mut outcome = MirrorOutcome {
        conflicts: plan.conflicts,
        pushed: pushed.clone(),
        updated: 0,
    };
    for (name, id) in &local {
        if target.get(name) == Some(id) {
            outcome.pushed.insert(name.clone(), id.clone());
        }
    }

    // Der Hauptbranch zuerst: Viele Dienste machen den ersten zum Standard.
    let main = repo
        .head()
        .ok()
        .and_then(|h| h.name().ok().map(String::from));
    let (first, rest): (Vec<_>, Vec<_>) = plan
        .updates
        .into_iter()
        .partition(|u| Some(&u.name) == main.as_ref());
    for batch in std::iter::once(first.as_slice())
        .chain(rest.chunks(BATCH))
        .filter(|b| !b.is_empty())
    {
        let refused = push(root, url, auth, batch)?;
        for update in batch {
            if refused.contains(&update.name) {
                outcome.conflicts.push(update.name.clone());
            } else {
                outcome.updated += 1;
                outcome
                    .pushed
                    .insert(update.name.clone(), update.new.clone());
            }
        }
    }
    outcome.conflicts = outcome
        .conflicts
        .iter()
        .map(|n| short(n).to_string())
        .collect();
    Ok(outcome)
}

fn network(root: &Path, url: &str, auth: Option<&GitAuth>) -> std::process::Command {
    let mut cmd = git_for(root, None, Some(url), auth);
    // Keine Weiterleitung, sonst bekäme ein fremder Server das Token zu sehen.
    // Gefährliche Protokolle ausdrücklich sperren. Verbindungen ohne Fortschritt
    // enden nach einer Minute.
    cmd.args([
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "protocol.fd.allow=never",
        "-c",
        "http.followRedirects=false",
        "-c",
        "http.lowSpeedLimit=1000",
        "-c",
        "http.lowSpeedTime=60",
    ]);
    cmd
}

fn target_refs(root: &Path, url: &str, auth: Option<&GitAuth>) -> Result<Refs, BackupError> {
    let out = run(
        network(root, url, auth).args(["ls-remote", "--heads", "--tags", "--refs", "--", url]),
        None,
    )?
    .ok()?;
    Ok(out
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(id, name)| (name.to_string(), id.to_string()))
        .collect())
}

/// Überträgt und gibt die Verweise zurück, die der Dienst abgelehnt hat.
fn push(
    root: &Path,
    url: &str,
    auth: Option<&GitAuth>,
    updates: &[Update],
) -> Result<HashSet<String>, BackupError> {
    let mut cmd = network(root, url, auth);
    cmd.args(["push", "--porcelain", "--no-verify", "--no-follow-tags"]);
    for u in updates {
        // Nur schreiben, wenn das Ziel noch genau so steht wie eben gelesen.
        cmd.arg(format!(
            "--force-with-lease={}:{}",
            u.name,
            u.old.as_deref().unwrap_or_default()
        ));
    }
    cmd.args(["--", url]);
    cmd.args(updates.iter().map(|u| format!("{}:{}", u.new, u.name)));
    let out = run(&mut cmd, None)?;
    let refused: HashSet<String> = out
        .stdout
        .lines()
        .filter(|l| l.starts_with('!'))
        .filter_map(|l| l.split('\t').nth(1)?.split_once(':'))
        .map(|(_, name)| name.to_string())
        .collect();
    if refused.is_empty() {
        out.ok()?;
    }
    Ok(refused)
}

/// Sucht in den Commits, die zum ersten Mal ins Ziel kämen. Beim ersten Spiegeln
/// ist das der ganze Verlauf.
fn secrets_before(
    repo: &Repository,
    updates: &[Update],
    pushed: &Refs,
    settled: &BTreeSet<String>,
) -> Result<Option<BackupError>, BackupError> {
    // Ein Tag kann auf einen Commit oder auf etwas anderes zeigen.
    let commit = |id: &String| {
        let object = Oid::from_str(id).and_then(|id| repo.find_object(id, None));
        object.and_then(|o| o.peel_to_commit()).ok().map(|c| c.id())
    };
    let tips: Vec<Oid> = updates.iter().filter_map(|u| commit(&u.new)).collect();
    let known: Vec<Oid> = pushed.values().filter_map(commit).collect();
    let traced = trace(repo, &tips, &known).map_err(git_error)?;
    Ok(traced
        .found
        .into_iter()
        .filter(|(finding, _)| {
            !settled.contains(&finding.id)
                && !traced
                    .marked
                    .contains(&crate::care::leaks::mark_id(finding))
        })
        .map(|(_, origin)| origin)
        .min_by_key(|origin| origin.at)
        .map(|origin| BackupError::OldSecrets {
            file: origin.file,
            commit: origin.commit,
        }))
}

/// Sucht in den Dateien der zu übertragenden Stände nach Zugangsdaten.
fn secrets_in<'a>(
    repo: &Repository,
    tips: impl Iterator<Item = &'a str>,
    settled: &BTreeSet<String>,
) -> Result<Option<BackupError>, BackupError> {
    let mut seen = HashSet::new();
    for tip in tips {
        let Ok(tree) = Oid::from_str(tip)
            .and_then(|id| repo.find_object(id, None))
            .and_then(|o| o.peel_to_tree())
        else {
            continue;
        };
        let mut found = None;
        let walked = tree.walk(TreeWalkMode::PreOrder, |dir, entry| {
            if !seen.insert(entry.id()) {
                return TreeWalkResult::Skip;
            }
            if entry.kind() == Some(ObjectType::Blob)
                && let Ok(blob) = repo.find_blob(entry.id())
                && blob.size() <= MAX_SCAN
                && let Ok(text) = std::str::from_utf8(blob.content())
            {
                let path = format!("{dir}{}", String::from_utf8_lossy(entry.name_bytes()));
                let mut hits = scan_secrets(&path, text).into_iter();
                if let Some(hit) = hits.find(|h| !settled.contains(&h.id)) {
                    found = Some(BackupError::Secrets {
                        file: hit.file,
                        line: hit.line,
                    });
                    return TreeWalkResult::Abort;
                }
            }
            TreeWalkResult::Ok
        });
        if found.is_some() {
            return Ok(found);
        }
        walked.map_err(git_error)?;
    }
    Ok(None)
}

fn short(name: &str) -> &str {
    name.strip_prefix("refs/heads/")
        .or_else(|| name.strip_prefix("refs/tags/"))
        .unwrap_or(name)
}

fn git_error(err: git2::Error) -> BackupError {
    BackupError::Git(err.message().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(list: &[(&str, &str)]) -> Refs {
        list.iter()
            .map(|(n, i)| (n.to_string(), i.to_string()))
            .collect()
    }

    #[test]
    fn plant_neu_vorwaerts_umgeschrieben_und_fremd() {
        let local = refs(&[
            ("refs/heads/fremd", "2"),
            ("refs/heads/gleich", "1"),
            ("refs/heads/neu", "1"),
            ("refs/heads/umgeschrieben", "9"),
            ("refs/heads/vorwaerts", "2"),
            ("refs/tags/v1", "2"),
        ]);
        let target = refs(&[
            ("refs/heads/fremd", "7"),
            ("refs/heads/gleich", "1"),
            ("refs/heads/nur-im-ziel", "5"),
            ("refs/heads/umgeschrieben", "3"),
            ("refs/heads/vorwaerts", "1"),
            ("refs/tags/v1", "1"),
        ]);
        let pushed = refs(&[("refs/heads/fremd", "1"), ("refs/heads/umgeschrieben", "3")]);
        let plan = plan_mirror(&local, &target, &pushed, |old, new| {
            (old, new) == ("1", "2")
        });
        let names: Vec<_> = plan
            .updates
            .iter()
            .map(|u| (short(&u.name), u.old.as_deref()))
            .collect();
        assert_eq!(
            names,
            [
                ("neu", None),
                ("umgeschrieben", Some("3")),
                ("vorwaerts", Some("1"))
            ]
        );
        // Ein verschobener Tag im Ziel wird nie still ersetzt.
        assert_eq!(plan.conflicts, ["refs/heads/fremd", "refs/tags/v1"]);
    }

    #[test]
    fn network_begrenzt_helper_und_sperrt_ext_und_redirects() {
        let dir = tempfile::tempdir().unwrap();
        let auth = GitAuth {
            username: "oauth2".into(),
            token: "secret".into(),
        };
        let cmd = network(dir.path(), "https://gitlab.com/team/repo.git", Some(&auth));
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"protocol.ext.allow=never".to_string()));
        assert!(args.contains(&"protocol.fd.allow=never".to_string()));
        assert!(args.contains(&"http.followRedirects=false".to_string()));
        assert!(
            args.iter()
                .any(|a| a.starts_with("credential.https://gitlab.com.helper="))
        );
        assert!(!args.iter().any(|a| a.starts_with("credential.helper=!f")));
    }
}
