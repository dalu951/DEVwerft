//! Änderungen eines PRs lokal holen. Devwerft nutzt das installierte `git`
//! (wie beim Veröffentlichen), damit SSH-Schlüssel und Einstellungen des
//! Nutzers greifen; für HTTPS gibt es das Token nur für diesen Aufruf.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::care::{GitAuth, git_command};
use crate::forge::{ForgeKind, PullRequest};
use crate::process::HeldOutput;

/// Dateien, deren Diff für ein Review nichts bringt, aber viel Platz kostet.
const EXCLUDED: &[&str] = &[
    ":(exclude,glob)**/package-lock.json",
    ":(exclude,glob)**/pnpm-lock.yaml",
    ":(exclude,glob)**/yarn.lock",
    ":(exclude,glob)**/Cargo.lock",
    ":(exclude,glob)**/composer.lock",
    ":(exclude,glob)**/Gemfile.lock",
    ":(exclude,glob)**/poetry.lock",
    ":(exclude,glob)**/uv.lock",
    ":(exclude,glob)**/go.sum",
    ":(exclude,glob)**/*.min.js",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrDiff {
    pub head_sha: String,
    /// Geänderte Sperrdateien und verkleinerter Code. Sie fehlen in `diff`.
    pub generated: Vec<String>,
    pub diff: String,
}

/// Liefert den Diff eines PRs. Austauschbar für Tests.
pub trait PrSource {
    fn fetch(&self, kind: ForgeKind, pr: &PullRequest) -> Result<PrDiff, String>;
}

/// Ref, unter der ein Dienst den Stand eines PRs bereitstellt. GitHub, Gitea
/// GitLab und Bitbucket Data Center haben eigene Refs, die auch für PRs aus Forks funktionieren; bei
/// Bitbucket und Azure DevOps wird der Quell-Branch geholt.
pub fn pr_ref(kind: ForgeKind, pr: &PullRequest) -> String {
    match kind {
        ForgeKind::GitHub | ForgeKind::Gitea => format!("refs/pull/{}/head", pr.number),
        ForgeKind::GitLab => format!("refs/merge-requests/{}/head", pr.number),
        ForgeKind::BitbucketServer => format!("refs/pull-requests/{}/from", pr.number),
        ForgeKind::Bitbucket | ForgeKind::AzureDevOps => format!("refs/heads/{}", pr.head),
    }
}

/// Holt PR-Stand und Ziel-Branch nach `refs/devwerft/review/<nr>` und
/// `refs/devwerft/review/<nr>-base`. Der Arbeitsordner bleibt unberührt.
pub struct GitPrSource {
    pub root: PathBuf,
    pub remote: String,
    pub auth: Option<GitAuth>,
}

impl GitPrSource {
    fn git(&self, args: &[&str], auth: bool) -> Result<String, String> {
        let auth = if auth { self.auth.as_ref() } else { None };
        let url = auth
            .is_some()
            .then(|| {
                crate::git::Repo::open(&self.root)
                    .ok()?
                    .remote_fetch_url(&self.remote)
            })
            .flatten();
        let output = crate::care::git_command_for(&self.root, url.as_deref(), auth)
            .args(args)
            .held_output()
            .map_err(|e| crate::toolbox::ToolboxError::not_started("git", &e))?;
        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).into_owned())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("git ist fehlgeschlagen")
                .trim()
                .to_string())
        }
    }
}

/// Branch-Namen dürfen weder mit `-` beginnen noch Leer- oder Steuerzeichen
/// enthalten, damit sie nicht als Option an `git` gehen.
fn safe_branch(name: &str) -> Result<&str, String> {
    let ok = !name.is_empty()
        && !name.starts_with('-')
        && !name.contains("..")
        && !name.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, ':' | '~' | '^' | '?' | '*' | '[' | '\\')
        });
    if ok {
        Ok(name)
    } else {
        Err(format!("Ungültiger Branch-Name: {name}"))
    }
}

impl PrSource for GitPrSource {
    fn fetch(&self, kind: ForgeKind, pr: &PullRequest) -> Result<PrDiff, String> {
        safe_branch(&pr.base)?;
        if matches!(kind, ForgeKind::Bitbucket | ForgeKind::AzureDevOps) {
            safe_branch(&pr.head)?;
        }
        let head = format!("refs/devwerft/review/{}", pr.number);
        let base = format!("{head}-base");
        let specs = [
            format!("+{}:{head}", pr_ref(kind, pr)),
            format!("+refs/heads/{}:{base}", pr.base),
        ];
        let mut args = vec!["fetch", "--quiet", "--no-tags", "--", self.remote.as_str()];
        args.extend(specs.iter().map(String::as_str));
        self.git(&args, true)?;

        let head_sha = self
            .git(&["rev-parse", "--verify", &head], false)?
            .trim()
            .to_string();
        let range = format!("{base}...{head}");
        let names = |paths: &[&str]| -> Result<Vec<String>, String> {
            let mut args = vec!["diff", "--name-only", "-z", &range, "--", "."];
            args.extend(paths);
            let list = self.git(&args, false)?;
            Ok(list
                .split('\0')
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect())
        };
        let checked: HashSet<String> = names(EXCLUDED)?.into_iter().collect();
        let mut generated = names(&[])?;
        generated.retain(|name| !checked.contains(name));
        // Feste Form, egal was der Nutzer für `git diff` eingestellt hat.
        let mut diff_args = vec![
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "-U5",
            &range,
            "--",
            ".",
        ];
        diff_args.extend(EXCLUDED);
        Ok(PrDiff {
            head_sha,
            generated,
            diff: self.git(&diff_args, false)?,
        })
    }
}

/// Gemeinsames Git-Verzeichnis (auch aus einem Worktree heraus).
pub(crate) fn git_dir(root: &Path) -> Option<PathBuf> {
    let output = git_command(root, None)
        .args(["rev-parse", "--git-common-dir"])
        .held_output()
        .ok()
        .filter(|o| o.status.success())?;
    let dir = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    Some(if dir.is_absolute() {
        dir
    } else {
        root.join(dir)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_namen_werden_geprueft() {
        assert!(safe_branch("feature/suche").is_ok());
        assert!(safe_branch("--upload-pack=x").is_err());
        assert!(safe_branch("a b").is_err());
        assert!(safe_branch("a..b").is_err());
        assert!(safe_branch("").is_err());
    }
}
