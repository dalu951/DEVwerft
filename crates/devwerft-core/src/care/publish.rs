//! Releases veröffentlichen: Branch und Tag zum Dienst übertragen. Der Push
//! läuft über das installierte `git`, damit SSH-Schlüssel, Agent und eigene
//! Git-Einstellungen des Nutzers wie gewohnt greifen. Für HTTPS übergibt
//! Devwerft das Token aus dem Schlüsselbund nur für diesen einen Aufruf.

use std::path::Path;
use std::process::Command;

use crate::forge::ForgeKind;
use crate::git::{Repo, without_hooks};

/// Zugangsdaten für einen HTTPS-Push.
#[derive(Clone)]
pub struct GitAuth {
    pub username: String,
    pub token: String,
}

impl std::fmt::Debug for GitAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitAuth")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

impl GitAuth {
    /// Benutzername, den der jeweilige Dienst zusammen mit einem Token erwartet.
    pub fn for_account(kind: ForgeKind, login: &str, token: &str) -> Self {
        let username = match kind {
            ForgeKind::GitHub => "x-access-token",
            ForgeKind::GitLab => "oauth2",
            ForgeKind::Bitbucket => "x-bitbucket-api-token-auth",
            ForgeKind::AzureDevOps => "devwerft",
            // Data Center nimmt das HTTP-Zugangstoken als Passwort zum Benutzernamen.
            ForgeKind::Gitea | ForgeKind::BitbucketServer => login,
        };
        Self {
            username: username.to_string(),
            token: token.to_string(),
        }
    }
}

/// Führt `git push` aus. Austauschbar für Tests.
pub trait GitPush {
    fn push(
        &self,
        root: &Path,
        remote: &str,
        refspecs: &[String],
        auth: Option<&GitAuth>,
    ) -> Result<(), String>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemGit;

/// Credential-Helper, der Name und Token aus Umgebungsvariablen liest. So steht
/// das Token weder in der Befehlszeile noch in einer Datei.
pub(crate) const HELPER: &str = r#"!f() { test "$1" = get && echo "username=$DEVWERFT_GIT_USER" && echo "password=$DEVWERFT_GIT_TOKEN"; }; f"#;

/// `git` im Ordner `root`, ohne Rückfragen im Terminal, ohne Hooks und, falls angegeben,
/// mit dem Token nur für diesen Aufruf.
pub(crate) fn git_command(root: &Path, auth: Option<&GitAuth>) -> Command {
    let mut cmd = crate::process::command("git");
    cmd.current_dir(root).env("GIT_TERMINAL_PROMPT", "0");
    without_hooks(&mut cmd, root);
    if let Some(auth) = auth {
        // Leerer Helper zuerst: vorhandene Helper des Nutzers werden für diesen Aufruf ignoriert.
        cmd.args(["-c", "credential.helper=", "-c"])
            .arg(format!("credential.helper={HELPER}"))
            .env("DEVWERFT_GIT_USER", &auth.username)
            .env("DEVWERFT_GIT_TOKEN", &auth.token);
    }
    cmd
}

impl GitPush for SystemGit {
    fn push(
        &self,
        root: &Path,
        remote: &str,
        refspecs: &[String],
        auth: Option<&GitAuth>,
    ) -> Result<(), String> {
        Repo::open(root)
            .and_then(|repo| repo.push_refs(remote, refspecs, false, auth))
            .map_err(|e| e.to_string())
    }
}

/// Überträgt den aktuellen Branch und den Release-Tag zum Remote.
pub fn push_release<G: GitPush>(
    git: &G,
    root: &Path,
    remote: &str,
    branch: &str,
    tag: &str,
    auth: Option<&GitAuth>,
) -> Result<(), String> {
    let refspecs = vec![
        format!("refs/heads/{branch}:refs/heads/{branch}"),
        format!("refs/tags/{tag}:refs/tags/{tag}"),
    ];
    git.push(root, remote, &refspecs, auth)
}
