//! Sicheres Klonen eines Repositories über das installierte `git`.
//!
//! Es wird nie eine Shell gestartet. Bei HTTPS mit Zugangsdaten läuft das Token
//! über denselben temporären Credential-Helper wie beim Veröffentlichen
//! (`care::publish::HELPER`) und steht weder in der URL noch in Argumenten.

use std::path::Path;

use super::error::GitError;
use crate::care::GitAuth;
use crate::care::publish::apply_auth;

/// Prüft eine Klon-Adresse streng auf erlaubte Protokolle.
pub fn validate_clone_url(url: &str) -> Result<String, GitError> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_whitespace) {
        return Err(GitError::Git(format!("Ungültige Klon-Adresse: {url}")));
    }
    if url.starts_with("ext::") || url.starts_with("fd::") {
        return Err(GitError::Git(
            "Diese Art Adresse ist aus Sicherheitsgründen gesperrt".into(),
        ));
    }
    let allowed_local = ["http://localhost", "http://127.0.0.1", "http://[::1]"]
        .iter()
        .any(|prefix| {
            url == *prefix
                || url.starts_with(&format!("{prefix}:"))
                || url.starts_with(&format!("{prefix}/"))
        });
    let allowed_scp_ssh =
        url.starts_with("git@") && url.contains(':') && !url.contains("://") && !url.contains('\\');
    let allowed = url.starts_with("https://")
        || url.starts_with("ssh://")
        || allowed_local
        || allowed_scp_ssh;
    if !allowed {
        return Err(GitError::Git(format!(
            "Nur https://, ssh:// oder git@ sind zum Klonen erlaubt: {url}"
        )));
    }
    Ok(url.to_string())
}

/// Klont `url` in `dest`. `dest` darf noch nicht existieren oder muss leer sein.
pub fn clone_repo(url: &str, dest: &Path, auth: Option<&GitAuth>) -> Result<(), GitError> {
    let clean = validate_clone_url(url)?;
    clone_checked(&clean, dest, auth)
}

/// Interne Klon-Hilfe nach bereits geprüfter Adresse (auch für lokale Bare-Repo-Tests mit `file://`).
#[cfg(test)]
pub(crate) fn clone_local_for_test(url: &str, dest: &Path) -> Result<(), GitError> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') || !url.starts_with("file://") {
        return Err(GitError::Git(format!("Ungültige Test-Adresse: {url}")));
    }
    clone_checked(url, dest, None)
}

fn clone_checked(url: &str, dest: &Path, auth: Option<&GitAuth>) -> Result<(), GitError> {
    if dest.exists() {
        let non_empty = dest
            .is_dir()
            .then(|| std::fs::read_dir(dest).ok().and_then(|mut r| r.next()))
            .flatten()
            .is_some();
        if dest.is_file() || non_empty {
            return Err(GitError::Git(format!(
                "Der Zielordner ist bereits belegt: {}",
                dest.display()
            )));
        }
    } else if let Some(parent) = dest.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| GitError::Git(e.to_string()))?;
    }

    let mut cmd = clone_command(url, dest, auth);

    let output = crate::process::HeldOutput::held_output(&mut cmd)
        .map_err(|e| GitError::Git(crate::toolbox::ToolboxError::not_started("git", &e)))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("Authentication failed")
            || stderr.contains("could not read Username")
            || stderr.contains("Permission denied")
        {
            return Err(GitError::Git(
                "Anmeldung beim Klonen fehlgeschlagen. Prüfe das verbundene Konto oder deinen SSH-Schlüssel."
                    .into(),
            ));
        }
        let line = stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("hint:"))
            .unwrap_or("git clone ist fehlgeschlagen");
        Err(GitError::Git(line.to_string()))
    }
}

fn clone_command(url: &str, dest: &Path, auth: Option<&GitAuth>) -> std::process::Command {
    let mut cmd = crate::process::command("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0").args([
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "protocol.fd.allow=never",
        "-c",
        "http.followRedirects=false",
    ]);
    if let Some(auth) = auth {
        apply_auth(&mut cmd, auth, Some(url));
    }
    cmd.args(["clone", "--", url]).arg(dest);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn lehnt_unsichere_klon_adressen_ab() {
        assert!(validate_clone_url("").is_err());
        assert!(validate_clone_url("ext::sh -c id").is_err());
        assert!(validate_clone_url("fd::3").is_err());
        assert!(validate_clone_url("--upload-pack=evil").is_err());
        assert!(validate_clone_url("http://evil.example/repo.git").is_err());
        assert!(validate_clone_url("https://example.com/a b.git").is_err());
        assert!(validate_clone_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn erlaubt_gueltige_klon_adressen() {
        assert!(validate_clone_url("https://github.com/dalu951/DEVwerft.git").is_ok());
        assert!(validate_clone_url("http://localhost:3000/user/repo.git").is_ok());
        assert!(validate_clone_url("ssh://git@example.org/team/repo.git").is_ok());
        assert!(validate_clone_url("git@github.com:dalu951/DEVwerft.git").is_ok());
    }

    #[test]
    fn klont_lokales_bare_repo_und_schuetzt_belegten_ordner() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("src");
        let bare = dir.path().join("origin.git");
        let dest = dir.path().join("clone");

        std::fs::create_dir_all(&work).unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-b", "main"])
                .current_dir(&work)
                .output()
                .unwrap()
                .status
                .success()
        );
        std::fs::write(work.join("README.md"), "# Test\n").unwrap();
        for args in [
            vec!["config", "user.name", "Test"],
            vec!["config", "user.email", "test@example.org"],
            vec!["add", "README.md"],
            vec!["commit", "-m", "init"],
        ] {
            assert!(
                Command::new("git")
                    .args(&args)
                    .current_dir(&work)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
        assert!(
            Command::new("git")
                .args([
                    "clone",
                    "--bare",
                    work.to_str().unwrap(),
                    bare.to_str().unwrap(),
                ])
                .output()
                .unwrap()
                .status
                .success()
        );

        let url = format!("file://{}", bare.display());
        clone_local_for_test(&url, &dest).unwrap();
        assert!(dest.join("README.md").is_file());
        assert!(clone_local_for_test(&url, &dest).is_err());
    }

    #[test]
    fn clone_command_begrenzt_helper_und_sperrt_ext_und_redirects() {
        let auth = GitAuth {
            username: "x-access-token".into(),
            token: "secret".into(),
        };
        let cmd = clone_command(
            "https://github.com/dalu/repo.git",
            Path::new("/tmp/ziel"),
            Some(&auth),
        );
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&"protocol.ext.allow=never".to_string()));
        assert!(args.contains(&"http.followRedirects=false".to_string()));
        assert!(
            args.iter()
                .any(|a| a.starts_with("credential.https://github.com.helper="))
        );
        assert!(!args.iter().any(|a| a.starts_with("credential.helper=!f")));
    }
}
