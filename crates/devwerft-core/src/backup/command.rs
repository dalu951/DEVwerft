//! Aufrufe des installierten `git` für Sicherung und Spiegel: ohne Shell, ohne
//! Rückfragen, ohne Hooks und unabhängig von Git-Variablen der Umgebung.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use super::BackupError;
use crate::care::{GitAuth, git_command_for};

pub(crate) struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn ok(self) -> Result<String, BackupError> {
        if self.code == Some(0) {
            Ok(self.stdout)
        } else {
            Err(BackupError::Git(explain(&self.stderr)))
        }
    }
}

/// Bereitet `git` im Ordner `dir` vor. `git_dir` zeigt auf ein anderes
/// Repository als das im Ordner, z. B. auf die Sicherung.
pub(crate) fn git(dir: &Path, git_dir: Option<&Path>, auth: Option<&GitAuth>) -> Command {
    git_for(dir, git_dir, None, auth)
}

/// Wie [`git`], begrenzt Zugangsdaten jedoch streng auf `url`.
pub(crate) fn git_for(
    dir: &Path,
    git_dir: Option<&Path>,
    url: Option<&str>,
    auth: Option<&GitAuth>,
) -> Command {
    let mut cmd = git_command_for(dir, url, auth);
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
    ] {
        cmd.env_remove(var);
    }
    if let Some(git_dir) = git_dir {
        cmd.env("GIT_DIR", git_dir);
    }
    cmd.env("LC_ALL", "C").args([
        "-c",
        "gc.autoDetach=false",
        "-c",
        "maintenance.autoDetach=false",
        // Git LFS umgehen: In die Sicherung gehört der echte Inhalt der Datei.
        // Sonst stünde dort nur ein Verweis, den beim Wiederherstellen niemand
        // auflösen kann. Ein leeres `process` schaltet auch `clean` und `smudge` ab.
        "-c",
        "filter.lfs.process=",
        "-c",
        "filter.lfs.required=false",
    ]);
    cmd
}

pub(crate) fn run(cmd: &mut Command, input: Option<&[u8]>) -> Result<Output, BackupError> {
    let start =
        |e: std::io::Error| BackupError::Git(crate::toolbox::ToolboxError::not_started("git", &e));
    let _busy = crate::process::in_use();
    let output = match input {
        None => cmd.stdin(Stdio::null()).output().map_err(start)?,
        Some(input) => {
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(start)?;
            let mut stdin = child.stdin.take();
            // Getrennt schreiben, damit volle Pipes nicht beide Seiten blockieren.
            std::thread::scope(|scope| {
                scope.spawn(move || {
                    if let Some(stdin) = stdin.as_mut() {
                        // Bricht git vorher ab, steht der Grund in dessen Ausgabe.
                        let _ = stdin.write_all(input);
                    }
                });
                child.wait_with_output()
            })
            .map_err(start)?
        }
    };
    Ok(Output {
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

const NO_SPACE: &str = "Auf dem Laufwerk ist kein Platz mehr.";

pub(super) fn out_of_space(stderr: &str) -> bool {
    ["No space left on device", "Disk quota exceeded"]
        .iter()
        .any(|text| stderr.contains(text))
}

/// Erkennt den Satz wieder, den [`explain`] daraus macht.
pub(super) fn is_out_of_space(text: &str) -> bool {
    text == NO_SPACE
}

/// Fehlermeldung von git in Worten, die ohne Git-Wissen verständlich sind.
pub(super) fn explain(stderr: &str) -> String {
    let has = |needles: &[&str]| needles.iter().any(|n| stderr.contains(n));
    if has(&[
        "Authentication failed",
        "could not read Username",
        "Permission denied (publickey",
        "error: 401",
        "error: 403",
    ]) {
        return "Anmeldung beim Dienst fehlgeschlagen. Prüfe das Konto unter „Dienste“.".into();
    }
    if has(&["Repository not found", "not found", "error: 404"]) && stderr.contains("http") {
        return "Das Ziel-Repository gibt es nicht (mehr) oder das Konto darf es nicht sehen."
            .into();
    }
    if out_of_space(stderr) {
        return NO_SPACE.into();
    }
    if has(&["Could not resolve host", "unable to access"]) {
        return "Der Dienst ist gerade nicht erreichbar.".into();
    }
    stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("hint:"))
        .unwrap_or("git ist fehlgeschlagen")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::explain;

    #[test]
    fn erklaert_haeufige_fehler() {
        assert!(explain("fatal: Authentication failed for 'https://x/'").contains("Anmeldung"));
        assert!(explain("remote: Repository not found.\nfatal: https://x").contains("gibt es"));
        assert!(explain("fatal: write error: No space left on device").contains("Platz"));
        assert!(
            explain("fatal: unable to access 'https://x/': Could not resolve host: x")
                .contains("nicht erreichbar")
        );
        assert_eq!(
            explain("hint: a\nfatal: kaputt\nhint: b\n"),
            "fatal: kaputt"
        );
        assert_eq!(explain(""), "git ist fehlgeschlagen");
    }
}
