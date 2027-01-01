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

/// Credential-Helper, der Name und Token nur ausgibt, wenn Protokoll und Host
/// auf `stdin` exakt zum erwarteten Ziel passen. Fehlt das Ziel, bleibt er stumm.
pub(crate) const HELPER: &str = r#"!f() { test "$1" = get || return 0; p=""; h=""; while IFS= read -r l; do l="${l%$(printf '\r')}"; case "$l" in "") break ;; protocol=*) p="${l#protocol=}" ;; host=*) h="${l#host=}" ;; esac; done; test -n "$DEVWERFT_GIT_PROTOCOL" && test -n "$DEVWERFT_GIT_HOST" || return 0; test "$(printf %s "$p" | tr A-Z a-z)" = "$DEVWERFT_GIT_PROTOCOL" && test "$(printf %s "$h" | tr A-Z a-z)" = "$DEVWERFT_GIT_HOST" || return 0; printf 'username=%s\npassword=%s\n' "$DEVWERFT_GIT_USER" "$DEVWERFT_GIT_TOKEN"; }; f"#;

/// Prüft, ob Benutzername und Token keine Zeilenumbrüche oder Nullbytes enthalten.
pub(crate) fn valid_auth(auth: &GitAuth) -> bool {
    !auth.username.contains(['\r', '\n', '\0']) && !auth.token.contains(['\r', '\n', '\0'])
}

/// Liefert `(origin, protocol, host_with_port)` nur für `https://` oder strenges
/// Loopback-`http://` (ohne Userinfo `@` bei `http://`, ohne Steuer-/Leerzeichen/`\`).
pub(crate) fn auth_target(url: &str) -> Option<(String, String, String)> {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "https" | "http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty()
        || authority
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    if scheme == "http" && authority.contains('@') {
        return None;
    }
    let host_port = authority.rsplit('@').next()?;
    if host_port.is_empty() {
        return None;
    }
    let parsed_host = crate::url::url_host_strict(&format!("{scheme}://{host_port}"))?;
    if scheme == "http" && !crate::url::is_loopback_host(&parsed_host) {
        return None;
    }
    let host_port = host_port.to_ascii_lowercase();
    let origin = format!("{scheme}://{host_port}");
    Some((origin, scheme, host_port))
}

/// `https://host[:port]` oder strenges Loopback-`http://` ohne Anmeldung und Pfad.
#[cfg(test)]
pub(crate) fn origin_of(url: &str) -> Option<String> {
    auth_target(url).map(|(origin, _, _)| origin)
}

/// Hängt den Credential-Helper streng auf die Ziel-URL begrenzt an `cmd`.
/// Ohne gültiges Ziel oder bei Zeilenumbrüchen/Nullbytes werden keine Zugangsdaten gesetzt.
pub(crate) fn apply_auth(cmd: &mut Command, auth: &GitAuth, url: Option<&str>) {
    if !valid_auth(auth) {
        return;
    }
    let Some((origin, protocol, host)) = url.and_then(auth_target) else {
        return;
    };
    // Leerer Helper zuerst: vorhandene Helper des Nutzers werden ignoriert.
    // Keine Weiterleitung, sonst bekäme ein fremder Server das Token zu sehen.
    cmd.args([
        "-c",
        "http.followRedirects=false",
        "-c",
        "credential.helper=",
        "-c",
    ])
    .arg(format!("credential.{origin}.helper={HELPER}"))
    .env("DEVWERFT_GIT_PROTOCOL", protocol)
    .env("DEVWERFT_GIT_HOST", host)
    .env("DEVWERFT_GIT_USER", &auth.username)
    .env("DEVWERFT_GIT_TOKEN", &auth.token);
}

/// `git` im Ordner `root`, ohne Rückfragen im Terminal, ohne Hooks und, falls
/// Ziel-URL und Zugangsdaten angegeben sind, mit eng begrenztem Token.
pub(crate) fn git_command_for(root: &Path, url: Option<&str>, auth: Option<&GitAuth>) -> Command {
    let mut cmd = crate::process::command("git");
    cmd.current_dir(root).env("GIT_TERMINAL_PROMPT", "0");
    without_hooks(&mut cmd, root);
    if let Some(auth) = auth {
        apply_auth(&mut cmd, auth, url);
    }
    cmd
}

/// `git` im Ordner `root`, ohne Rückfragen im Terminal und ohne Hooks.
/// Zugangsdaten ohne Ziel-URL werden nie weitergegeben.
pub(crate) fn git_command(root: &Path, auth: Option<&GitAuth>) -> Command {
    git_command_for(root, None, auth)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn run_helper(stdin: &str, envs: &[(&str, &str)]) -> String {
        let script = format!("{} get", HELPER.strip_prefix('!').unwrap());
        let mut cmd = Command::new("sh");
        cmd.args(["-c", &script])
            .env_remove("DEVWERFT_GIT_PROTOCOL")
            .env_remove("DEVWERFT_GIT_HOST")
            .env_remove("DEVWERFT_GIT_USER")
            .env_remove("DEVWERFT_GIT_TOKEN")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        for (k, v) in envs {
            cmd.env(k, v);
        }
        let mut child = cmd.spawn().unwrap();
        use std::io::Write;
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    #[cfg(unix)]
    fn helper_gibt_token_nur_fuer_passendes_ziel_aus() {
        let envs = [
            ("DEVWERFT_GIT_PROTOCOL", "https"),
            ("DEVWERFT_GIT_HOST", "github.com"),
            ("DEVWERFT_GIT_USER", "x-access-token"),
            ("DEVWERFT_GIT_TOKEN", "geheim"),
        ];
        let matched = run_helper("protocol=https\nhost=github.com\n\n", &envs);
        assert_eq!(matched, "username=x-access-token\npassword=geheim\n");

        let mixed_case = run_helper("protocol=HTTPS\r\nhost=GitHub.COM\r\n\r\n", &envs);
        assert_eq!(mixed_case, "username=x-access-token\npassword=geheim\n");

        let wrong_host = run_helper("protocol=https\nhost=evil.example\n\n", &envs);
        assert!(wrong_host.is_empty(), "{wrong_host:?}");

        let wrong_proto = run_helper("protocol=http\nhost=github.com\n\n", &envs);
        assert!(wrong_proto.is_empty(), "{wrong_proto:?}");

        let missing_target = run_helper(
            "protocol=https\nhost=github.com\n\n",
            &[("DEVWERFT_GIT_USER", "u"), ("DEVWERFT_GIT_TOKEN", "geheim")],
        );
        assert!(missing_target.is_empty(), "{missing_target:?}");
    }

    #[test]
    fn valid_auth_lehnt_zeilenumbrueche_und_nullbytes_ab() {
        let ok = GitAuth {
            username: "alice".into(),
            token: "tok-123".into(),
        };
        assert!(valid_auth(&ok));
        for bad in ["a\nb", "a\rb", "a\0b"] {
            assert!(!valid_auth(&GitAuth {
                username: bad.into(),
                token: "tok".into(),
            }));
            assert!(!valid_auth(&GitAuth {
                username: "alice".into(),
                token: bad.into(),
            }));
        }
    }

    #[test]
    fn auth_target_prueft_https_und_strenges_loopback_http() {
        assert_eq!(
            auth_target("HTTPS://GitHub.com/o/r.git"),
            Some((
                "https://github.com".into(),
                "https".into(),
                "github.com".into()
            ))
        );
        assert_eq!(
            auth_target("http://127.0.0.1:3000/o/r.git"),
            Some((
                "http://127.0.0.1:3000".into(),
                "http".into(),
                "127.0.0.1:3000".into()
            ))
        );
        assert_eq!(
            auth_target("http://[::1]:3000/o/r.git"),
            Some((
                "http://[::1]:3000".into(),
                "http".into(),
                "[::1]:3000".into()
            ))
        );
        assert_eq!(auth_target("http://evil.example/o/r.git"), None);
        assert_eq!(auth_target("http://127.0.0.1@evil.example/o/r.git"), None);
        assert_eq!(auth_target("http://user@127.0.0.1:3000/o/r.git"), None);
        assert_eq!(auth_target("http://127.evil.com/o/r.git"), None);
        assert_eq!(auth_target("ssh://git@github.com/o/r.git"), None);
        assert_eq!(auth_target("https://git.example\\evil/r.git"), None);
    }

    #[test]
    fn apply_auth_setzt_gescopeten_helper_und_keine_weiterleitungen() {
        let auth = GitAuth {
            username: "x-access-token".into(),
            token: "secret".into(),
        };
        let mut cmd = Command::new("git");
        apply_auth(&mut cmd, &auth, Some("https://github.com/dalu/repo.git"));
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"http.followRedirects=false".to_string()));
        assert!(args.contains(&"credential.helper=".to_string()));
        assert!(
            args.iter()
                .any(|a| a.starts_with("credential.https://github.com.helper="))
        );
        assert!(!args.iter().any(|a| a.starts_with("credential.helper=!f")));

        // Ohne Ziel-URL oder mit Zeilenumbruch wird kein Token gesetzt.
        let mut unscoped = Command::new("git");
        apply_auth(&mut unscoped, &auth, None);
        assert_eq!(unscoped.get_args().count(), 0);
        assert_eq!(unscoped.get_envs().count(), 0);

        let mut crlf = Command::new("git");
        let bad = GitAuth {
            username: "u".into(),
            token: "a\nb".into(),
        };
        apply_auth(&mut crlf, &bad, Some("https://github.com/dalu/repo.git"));
        assert_eq!(crlf.get_args().count(), 0);
        assert_eq!(crlf.get_envs().count(), 0);
    }
}
