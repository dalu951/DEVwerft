//! Übertragen nach den Regeln des Repositorys: erst LFS-Dateien, dann der Hook
//! `pre-push` (abgeschottet), dann die Commits (ADR-0045).

use std::path::Path;

use git2::{ObjectType, Oid, Repository, TreeWalkMode, TreeWalkResult};

use super::error::GitError;
use super::hooks::HookCall;
use super::native::{Extra, GitOutput, command_error};
use super::repo::Repo;
use crate::care::GitAuth;
#[cfg(test)]
use crate::care::publish::origin_of;

const NOTHING: &str = "0000000000000000000000000000000000000000";

impl Repo {
    /// Überträgt `refspecs` (`quelle:ziel`) zu `remote` (Name oder Adresse).
    pub fn push_refs(
        &self,
        remote: &str,
        refspecs: &[String],
        set_upstream: bool,
        auth: Option<&GitAuth>,
    ) -> Result<(), GitError> {
        self.send_refs(remote, refspecs, set_upstream, None, auth)
    }

    /// Ersetzt den Stand von `branch` beim Dienst durch `sha`, aber nur, wenn er
    /// dort noch bei `expected` steht. Das prüft der Dienst im selben Zug.
    pub fn replace_remote_branch(
        &self,
        remote: &str,
        branch: &str,
        expected: &str,
        sha: &str,
        auth: Option<&GitAuth>,
    ) -> Result<(), GitError> {
        if branch.is_empty() || branch.starts_with('-') || branch.contains('\0') {
            return Err(GitError::InvalidName(branch.to_string()));
        }
        let known = |id: &str| id.len() >= 40 && id.chars().all(|c| c.is_ascii_hexdigit());
        if let Some(wrong) = [expected, sha].into_iter().find(|id| !known(id)) {
            // Ein leerer Stand hieße für Git: Der Branch darf nicht existieren.
            return Err(GitError::InvalidName(wrong.to_string()));
        }
        let lease = format!("--force-with-lease=refs/heads/{branch}:{expected}");
        let refspec = format!("{sha}:refs/heads/{branch}");
        self.send_refs(remote, &[refspec], false, Some(&lease), auth)
    }

    fn send_refs(
        &self,
        remote: &str,
        refspecs: &[String],
        set_upstream: bool,
        lease: Option<&str>,
        auth: Option<&GitAuth>,
    ) -> Result<(), GitError> {
        if remote.is_empty() || remote.starts_with('-') || remote.contains('\0') {
            return Err(GitError::InvalidName(remote.to_string()));
        }
        if let Some(bad) = refspecs
            .iter()
            .find(|s| s.is_empty() || s.starts_with('-') || s.contains('\0'))
        {
            return Err(GitError::InvalidName(bad.to_string()));
        }
        self.require_pushed_submodules(remote, refspecs)?;
        let input: String = refspecs
            .iter()
            .filter_map(|spec| self.push_line(remote, spec))
            .collect();
        let url = self
            .git(&["remote", "get-url", "--push", "--", remote], None)
            .map(|out| out.stdout.trim().to_string())
            .unwrap_or_else(|_| remote.to_string());
        if url.starts_with('-') || url.contains('\0') {
            return Err(GitError::InvalidName(url));
        }
        self.upload_lfs(remote, &url, &input, auth)?;
        self.run_hook(
            "pre-push",
            &HookCall {
                args: &[remote, &url],
                input: Some(input),
                index: None,
            },
        )?;
        let mut args = vec!["push", "--porcelain"];
        if set_upstream {
            args.push("--set-upstream");
        }
        args.extend(lease);
        args.push("--");
        args.push(remote);
        args.extend(refspecs.iter().map(String::as_str));
        let sent = self.git_with(
            &args,
            &Extra {
                auth,
                url: Some(&url),
                network: true,
                ..Extra::default()
            },
        );
        match sent {
            Ok(_) => Ok(()),
            Err(out) if out.stdout.lines().any(|l| l.starts_with('!')) => Err(rejected(&out)),
            Err(out) => Err(network_error(out)),
        }
    }

    /// Eine Zeile, wie `pre-push` sie auf der Eingabe erwartet.
    fn push_line(&self, remote: &str, spec: &str) -> Option<String> {
        let spec = spec.trim_start_matches('+');
        let (source, target) = spec.split_once(':').unwrap_or((spec, spec));
        let known = target
            .strip_prefix("refs/heads/")
            .and_then(|b| {
                self.inner
                    .refname_to_id(&format!("refs/remotes/{remote}/{b}"))
                    .ok()
            })
            .map_or_else(|| NOTHING.to_string(), |id| id.to_string());
        if source.is_empty() {
            return Some(format!("(delete) {NOTHING} {target} {known}\n"));
        }
        let id = self.inner.revparse_single(source).ok()?.id();
        Some(format!("{source} {id} {target} {known}\n"))
    }

    /// Überträgt die Inhalte hinter den Zeigern. Ohne sie wäre der Branch auf
    /// dem Server unvollständig. Das macht sonst der Hook von Git LFS, dem
    /// abgeschottet aber die Anmeldung fehlt.
    fn upload_lfs(
        &self,
        remote: &str,
        url: &str,
        input: &str,
        auth: Option<&GitAuth>,
    ) -> Result<(), GitError> {
        let stored = self.inner.commondir().join("lfs/objects").is_dir()
            || self.git(&["config", "--get", "lfs.storage"], None).is_ok();
        if !stored || input.is_empty() {
            return Ok(());
        }
        if self.git(&["lfs", "version"], None).is_err() {
            return Err(GitError::LfsMissing("Git LFS".into()));
        }
        // `.lfsconfig` aus dem Projekt darf eine andere Adresse nennen. Das
        // Token bekommt deshalb nur der Server, zu dem auch gepusht wird.
        self.git_with(
            &["lfs", "pre-push", "--", remote, url],
            &Extra {
                auth,
                url: Some(url),
                input: Some(input.as_bytes()),
                network: true,
                ..Extra::default()
            },
        )
        .map(drop)
        .map_err(|out| match network_error(out) {
            GitError::Git(detail) => {
                GitError::Git(format!("LFS-Dateien nicht übertragen: {detail}"))
            }
            other => other,
        })
    }

    /// Ein Submodul, dessen neuer Stand nur auf diesem Rechner liegt, könnte
    /// niemand sonst auschecken.
    fn require_pushed_submodules(&self, remote: &str, specs: &[String]) -> Result<(), GitError> {
        for spec in specs {
            let source = spec.trim_start_matches('+').split(':').next();
            let Some(commit) = source
                .filter(|s| !s.is_empty())
                .and_then(|s| self.inner.revparse_single(s).ok())
                .and_then(|o| o.peel_to_commit().ok())
            else {
                continue;
            };
            let modules = gitlinks(&commit.tree()?);
            if modules.is_empty() {
                continue;
            }
            let published = self.published_gitlinks(remote);
            for (path, id) in modules {
                if published.contains(&(path.clone(), id)) {
                    continue;
                }
                let Ok(module) = Repository::open(self.workdir()?.join(&path)) else {
                    continue;
                };
                if module.find_commit(id).is_ok() && !on_a_remote(&module, id) {
                    return Err(GitError::UnpushedSubmodule(path));
                }
            }
        }
        Ok(())
    }

    /// Submodul-Stände, die das Remote schon kennt.
    fn published_gitlinks(&self, remote: &str) -> Vec<(String, Oid)> {
        remote_refs(&self.inner, &format!("refs/remotes/{remote}/*"))
            .into_iter()
            .filter_map(|id| self.inner.find_commit(id).ok()?.tree().ok())
            .flat_map(|tree| gitlinks(&tree))
            .collect()
    }
}

fn remote_refs(repo: &Repository, glob: &str) -> Vec<Oid> {
    repo.references_glob(glob)
        .map(|refs| {
            refs.flatten()
                .filter_map(|r| Some(r.peel_to_commit().ok()?.id()))
                .collect()
        })
        .unwrap_or_default()
}

fn on_a_remote(module: &Repository, id: Oid) -> bool {
    remote_refs(module, "refs/remotes/*")
        .into_iter()
        .any(|tip| tip == id || module.graph_descendant_of(tip, id).unwrap_or(false))
}

fn gitlinks(tree: &git2::Tree<'_>) -> Vec<(String, Oid)> {
    let mut found = Vec::new();
    if tree.get_path(Path::new(".gitmodules")).is_err() {
        return found;
    }
    let _ = tree.walk(TreeWalkMode::PreOrder, |dir, entry| {
        if entry.kind() == Some(ObjectType::Commit) {
            found.push((
                format!("{dir}{}", entry.name().unwrap_or_default()),
                entry.id(),
            ));
        }
        TreeWalkResult::Ok
    });
    found
}

fn rejected(out: &GitOutput) -> GitError {
    let all = out.all();
    if ["non-fast-forward", "fetch first", "stale info"]
        .iter()
        .any(|p| all.contains(p))
    {
        return GitError::Git(
            "Auf dem Server gibt es neuere Commits. Hole sie zuerst (Pull) und pushe dann erneut."
                .into(),
        );
    }
    // Sonst hat eine Regel des Servers abgelehnt, z. B. Signaturpflicht.
    let said: Vec<&str> = out
        .stderr
        .lines()
        .filter_map(|l| l.strip_prefix("remote:"))
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let detail = if said.is_empty() {
        out.stdout
            .lines()
            .find(|l| l.starts_with('!'))
            .unwrap_or_default()
            .trim_start_matches('!')
            .trim()
            .to_string()
    } else {
        said.join("\n")
    };
    GitError::Git(format!("Der Server hat den Push abgelehnt: {detail}"))
}

pub(super) fn network_error(out: GitOutput) -> GitError {
    let all = out.all();
    if all.contains("Authentication failed")
        || all.contains("could not read Username")
        || all.contains("Permission denied (publickey")
        || all.contains("403")
    {
        return GitError::Git(
            "Anmeldung beim Dienst fehlgeschlagen. Prüfe das Konto unter „Dienste“ oder deinen SSH-Schlüssel."
                .into(),
        );
    }
    if all.contains("Could not resolve host") || all.contains("unable to access") {
        return GitError::Git(format!("Dienst nicht erreichbar: {}", out.last_line()));
    }
    command_error(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_gilt_nur_fuer_den_server_des_remotes() {
        assert_eq!(
            origin_of("https://ich:x@git.example.org:8443/a/b.git").as_deref(),
            Some("https://git.example.org:8443")
        );
        assert_eq!(
            origin_of("http://127.0.0.1:3000/a/b.git").as_deref(),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(
            origin_of("http://[::1]:3000/a/b.git").as_deref(),
            Some("http://[::1]:3000")
        );
        assert_eq!(origin_of("http://evil.example/a/b.git"), None);
        assert_eq!(origin_of("http://127.0.0.1@evil.example/a/b.git"), None);
        assert_eq!(origin_of("http://user@127.0.0.1:3000/a/b.git"), None);
        assert_eq!(origin_of("git@github.com:a/b.git"), None);
        assert_eq!(origin_of("ssh://git@github.com/a"), None);
        assert_eq!(origin_of("/tmp/server.git"), None);
    }

    #[test]
    fn regeln_des_servers_werden_zitiert() {
        let out = GitOutput {
            stdout: "!\trefs/heads/a:refs/heads/a\t[remote rejected] (pre-receive hook declined)"
                .into(),
            stderr: "remote: error: GH006: Commits must have verified signatures.\nerror: failed"
                .into(),
        };
        let text = rejected(&out).to_string();
        assert!(text.contains("verified signatures"), "{text}");
        let old = GitOutput {
            stdout: "!\ta:a\t[rejected] (fetch first)".into(),
            stderr: String::new(),
        };
        assert!(rejected(&old).to_string().contains("neuere Commits"));
    }

    #[test]
    fn lehnt_schalter_als_remote_branch_oder_refspec_ab() {
        let dir = tempfile::tempdir().unwrap();
        let repo = Repo::init(dir.path()).unwrap();
        let sha = "a".repeat(40);
        assert!(matches!(
            repo.replace_remote_branch("origin", "--delete", &sha, &sha, None),
            Err(GitError::InvalidName(_))
        ));
        assert!(matches!(
            repo.push_refs("--upload-pack=x", &["main:main".into()], false, None),
            Err(GitError::InvalidName(_))
        ));
        assert!(matches!(
            repo.push_refs("origin", &["--force".into()], false, None),
            Err(GitError::InvalidName(_))
        ));
    }
}
