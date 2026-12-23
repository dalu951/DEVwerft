//! Aufrufe des installierten `git` aus der App heraus, also außerhalb der
//! Abschottung (ADR-0045).
//!
//! Hooks sind hier immer abgeschaltet: Sie können aus dem Projekt stammen und
//! damit von einem Agenten. Was ein Hook zu sagen hat, fragt [`super::hooks`]
//! abgeschottet ab.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use super::error::GitError;
use super::repo::Repo;
use crate::care::{GitAuth, git_command};

/// Diesen Ordner gibt es nie, also auch keine Hooks darin.
const NO_HOOKS: &str = "core.hooksPath=/dev/null";
/// Seit dieser Fassung können Hooks auch in den Git-Einstellungen stehen.
const CONFIG_HOOKS_SINCE: (u32, u32) = (2, 54);

#[derive(Debug)]
pub(super) struct GitOutput {
    pub stdout: String,
    pub stderr: String,
}

impl GitOutput {
    pub fn failed(message: impl Into<String>) -> Self {
        Self {
            stdout: String::new(),
            stderr: message.into(),
        }
    }

    pub fn all(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }

    pub fn last_line(&self) -> String {
        let pick = |text: &str| {
            text.lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with("hint:"))
                .map(String::from)
        };
        pick(&self.stderr)
            .or_else(|| pick(&self.stdout))
            .unwrap_or_else(|| "git ist fehlgeschlagen".to_string())
    }
}

/// Zusätze für einen einzelnen Aufruf.
#[derive(Default)]
pub(super) struct Extra<'a> {
    pub auth: Option<&'a GitAuth>,
    pub input: Option<&'a [u8]>,
    pub index: Option<&'a Path>,
}

/// Fassung des installierten `git`. `None`, solange keines gefunden wurde.
fn version() -> Option<(u32, u32)> {
    static FOUND: OnceLock<(u32, u32)> = OnceLock::new();
    if let Some(version) = FOUND.get() {
        return Some(*version);
    }
    let out = Command::new("git").arg("--version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let version = parse_version(&String::from_utf8_lossy(&out.stdout));
    Some(*FOUND.get_or_init(|| version))
}

fn parse_version(text: &str) -> (u32, u32) {
    let mut numbers = text
        .split_whitespace()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or_default()
        .split('.')
        .map(|n| n.parse().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
}

/// Ein Hook aus den Git-Einstellungen (`hook.<name>.event` und `.command`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ConfigHook {
    pub name: String,
    pub events: Vec<String>,
    pub command: String,
    pub disabled: bool,
}

pub(super) fn config_hooks(root: &Path) -> Vec<ConfigHook> {
    if version().is_none_or(|v| v < CONFIG_HOOKS_SINCE) {
        return Vec::new();
    }
    let out = Command::new("git")
        .current_dir(root)
        .args(["config", "-z", "--get-regexp", r"^hook\."])
        .output();
    out.map(|o| parse_config_hooks(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

fn parse_config_hooks(text: &str) -> Vec<ConfigHook> {
    let mut hooks: Vec<ConfigHook> = Vec::new();
    for entry in text.split('\0') {
        let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
        let Some((name, field)) = key
            .strip_prefix("hook.")
            .and_then(|rest| rest.rsplit_once('.'))
        else {
            continue;
        };
        let index = hooks
            .iter()
            .position(|h| h.name == name)
            .unwrap_or_else(|| {
                hooks.push(ConfigHook {
                    name: name.to_string(),
                    ..ConfigHook::default()
                });
                hooks.len() - 1
            });
        let hook = &mut hooks[index];
        match field {
            "command" => hook.command = value.to_string(),
            // Ein leerer Wert setzt die Liste zurück.
            "event" if value.is_empty() => hook.events.clear(),
            "event" => hook.events.push(value.to_string()),
            "enabled" => {
                hook.disabled = matches!(
                    value.to_ascii_lowercase().as_str(),
                    "false" | "no" | "off" | "0" | ""
                );
            }
            _ => {}
        }
    }
    hooks
}

/// Schaltet für diesen Aufruf alles ab, was Code aus dem Projekt ausführen würde.
pub(crate) fn without_hooks(cmd: &mut Command, root: &Path) {
    cmd.args(["-c", NO_HOOKS, "-c", "core.fsmonitor=false"]);
    let hooks = config_hooks(root);
    if hooks.is_empty() {
        return;
    }
    // Über die Umgebung, weil Namen auch ein „=“ enthalten dürfen.
    let start: usize = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    for (i, hook) in hooks.iter().enumerate() {
        let n = start + i;
        cmd.env(
            format!("GIT_CONFIG_KEY_{n}"),
            format!("hook.{}.enabled", hook.name),
        )
        .env(format!("GIT_CONFIG_VALUE_{n}"), "false");
    }
    cmd.env("GIT_CONFIG_COUNT", (start + hooks.len()).to_string());
}

impl Repo {
    /// Ob das installierte `git` die Arbeit übernehmen kann.
    pub(super) fn has_git(&self) -> bool {
        !self.without_git && version().is_some()
    }

    /// Ruft `git` im Arbeitsordner auf. Fragen an den Nutzer sind abgeschaltet,
    /// damit nichts im Hintergrund hängen bleibt.
    pub(super) fn git(
        &self,
        args: &[&str],
        auth: Option<&GitAuth>,
    ) -> Result<GitOutput, GitOutput> {
        self.git_with(
            args,
            &Extra {
                auth,
                ..Extra::default()
            },
        )
    }

    pub(super) fn git_with(
        &self,
        args: &[&str],
        extra: &Extra<'_>,
    ) -> Result<GitOutput, GitOutput> {
        self.launch(args, extra, |_| {})
    }

    fn launch(
        &self,
        args: &[&str],
        extra: &Extra<'_>,
        prepare: impl FnOnce(&mut Command),
    ) -> Result<GitOutput, GitOutput> {
        let root = self
            .workdir()
            .map_err(|e| GitOutput::failed(e.to_string()))?;
        let mut cmd = git_command(root, extra.auth);
        cmd.env("GIT_EDITOR", "true")
            .env("GIT_SEQUENCE_EDITOR", "true")
            .env("LC_ALL", "C")
            .args(args)
            .stdin(if extra.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(index) = extra.index {
            cmd.env("GIT_INDEX_FILE", index);
        }
        prepare(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| {
            GitOutput::failed(if e.kind() == std::io::ErrorKind::NotFound {
                "git ist nicht installiert".to_string()
            } else {
                e.to_string()
            })
        })?;
        let writer = child
            .stdin
            .take()
            .zip(extra.input)
            .map(|(mut pipe, bytes)| {
                let bytes = bytes.to_vec();
                std::thread::spawn(move || pipe.write_all(&bytes))
            });
        let output = child
            .wait_with_output()
            .map_err(|e| GitOutput::failed(e.to_string()))?;
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        // libgit2 hält den Index im Speicher und würde den alten Stand sehen.
        if let Ok(mut index) = self.inner.index() {
            let _ = index.read(false);
        }
        let out = GitOutput {
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        };
        if output.status.success() {
            Ok(out)
        } else {
            Err(out)
        }
    }

    /// Wie [`Repo::git_with`], gibt das Token aber nur in die Umgebung. Wer es
    /// bekommt, legt der Aufrufer mit `credential.<adresse>.helper` fest.
    pub(super) fn git_scoped(
        &self,
        args: &[&str],
        extra: &Extra<'_>,
        auth: Option<&GitAuth>,
    ) -> Result<GitOutput, GitOutput> {
        self.launch(args, extra, |cmd| {
            if let Some(auth) = auth {
                cmd.env("DEVWERFT_GIT_USER", &auth.username)
                    .env("DEVWERFT_GIT_TOKEN", &auth.token);
            }
        })
    }

    /// Ein Schalter aus den Git-Einstellungen, so wie `git` ihn sieht.
    pub(super) fn config_flag(&self, key: &str) -> bool {
        if self.has_git() {
            return self
                .git(&["config", "--type=bool", "--get", key], None)
                .is_ok_and(|out| out.stdout.trim() == "true");
        }
        self.inner
            .config()
            .and_then(|c| c.get_bool(key))
            .unwrap_or(false)
    }
}

/// Übersetzt häufige Meldungen von `git` in verständliche Fehler.
pub(super) fn command_error(out: GitOutput) -> GitError {
    let all = out.all();
    let has = |parts: &[&str]| parts.iter().any(|p| all.contains(p));
    if has(&[
        "auto-detection is disabled",
        "Please tell me who you are",
        "empty ident name",
    ]) {
        return GitError::MissingIdentity;
    }
    if has(&[
        "failed to sign the data",
        "failed to write commit object",
        "unable to sign the tag",
        "user.signingkey needs to be set",
        "user.signingKey needs to be set",
    ]) {
        return GitError::Signing(signing_detail(&out));
    }
    if all.contains("git-lfs") && has(&["not found", "No such file", "not a git command"]) {
        return GitError::LfsMissing("Git LFS".into());
    }
    if has(&["would be overwritten", "Your local changes"]) {
        return GitError::Conflict(
            "Ungesicherte Änderungen wären betroffen. Committe sie zuerst.".into(),
        );
    }
    if has(&[
        "cannot rebase: You have unstaged changes",
        "cannot rebase: Your index contains uncommitted changes",
    ]) {
        return GitError::Conflict(
            "Für einen Rebase muss der Arbeitsordner sauber sein. Committe zuerst.".into(),
        );
    }
    if all.contains("refusing to merge unrelated histories") {
        return GitError::Git("Die Branches haben keinen gemeinsamen Ursprung.".into());
    }
    if has(&["not something we can merge", "invalid upstream"]) {
        return GitError::BranchNotFound(out.last_line());
    }
    GitError::Git(out.last_line())
}

/// Die Zeile des Signaturprogramms sagt mehr als die Schlussmeldung von `git`.
fn signing_detail(out: &GitOutput) -> String {
    out.stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("[GNUPG:]"))
        .find(|l| {
            !l.starts_with("fatal: failed to write") && !l.ends_with("failed to sign the data:")
        })
        .map(|l| l.trim_start_matches("error: ").to_string())
        .unwrap_or_else(|| out.last_line())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_die_fassung_von_git() {
        assert_eq!(parse_version("git version 2.43.0\n"), (2, 43));
        assert_eq!(parse_version("git version 2.54.1.windows.1"), (2, 54));
        assert_eq!(parse_version("unsinn"), (0, 0));
    }

    #[test]
    fn liest_hooks_aus_den_einstellungen() {
        let hooks = parse_config_hooks(
            "hook.lint.command\nnpm run lint\0hook.lint.event\npre-push\0hook.lint.event\n\0\
             hook.lint.event\npre-commit\0hook.a.b.command\nx\0hook.a.b.enabled\nfalse\0",
        );
        assert_eq!(hooks.len(), 2);
        assert_eq!(hooks[0].name, "lint");
        assert_eq!(hooks[0].command, "npm run lint");
        assert_eq!(hooks[0].events, ["pre-commit"]);
        assert!(!hooks[0].disabled);
        assert_eq!(hooks[1].name, "a.b");
        assert!(hooks[1].disabled);
    }

    #[test]
    fn signaturfehler_nennt_das_programm() {
        let out = GitOutput::failed(
            "error: gpg failed to sign the data:\ngpg: signing failed: No secret key\n\nfatal: failed to write commit object",
        );
        let err = command_error(out);
        assert!(matches!(err, GitError::Signing(ref d) if d.contains("No secret key")));
    }
}
