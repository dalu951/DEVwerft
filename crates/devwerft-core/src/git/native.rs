//! Aufrufe des installierten `git` aus der App heraus, also außerhalb der
//! Abschottung (ADR-0045).
//!
//! Hooks sind hier immer abgeschaltet: Sie können aus dem Projekt stammen und
//! damit von einem Agenten. Was ein Hook zu sagen hat, fragt [`super::hooks`]
//! abgeschottet ab.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;

use super::error::GitError;
use super::repo::Repo;
use crate::care::{GitAuth, git_command_for};
use crate::process::HeldOutput;
use crate::sandbox::finish_gently;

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
    /// Ziel-URL für Zugangsdaten. Ohne sie wird kein Token übergeben.
    pub url: Option<&'a str>,
    pub input: Option<&'a [u8]>,
    pub index: Option<&'a Path>,
    /// Überträgt über das Netz. Nur das kann lange dauern und lässt sich
    /// gefahrlos abbrechen; lokale Schritte laufen immer zu Ende.
    pub network: bool,
    /// Schaltet alle konfigurierten Git-Filter (`clean`/`smudge`/`process`) ab.
    pub no_filters: bool,
}

/// Fassung des installierten `git`. `None`, solange keines gefunden wurde.
fn version() -> Option<(u32, u32)> {
    static FOUND: OnceLock<(u32, u32)> = OnceLock::new();
    if let Some(version) = FOUND.get() {
        return Some(*version);
    }
    let out = crate::process::command("git")
        .arg("--version")
        .held_output()
        .ok()?;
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
    let out = crate::process::command("git")
        .current_dir(root)
        .args(["config", "-z", "--get-regexp", r"^hook\."])
        .held_output();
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

/// Ein Hook-Ordner, den es nicht gibt und den niemand anlegen kann, weil dort
/// eine Datei liegt. Unter Windows wäre `/dev/null` ein Ordner im Projekt: Git
/// LFS legte dort Hooks an, und Git führte aus, was ein Agent hineinschreibt.
fn no_hooks() -> OsString {
    let file = if cfg!(windows) {
        std::env::current_exe().unwrap_or_else(|_| "//./NUL".into())
    } else {
        "/dev/null".into()
    };
    let mut setting = OsString::from("core.hooksPath=");
    setting.push(file);
    setting
}

/// Schaltet für diesen Aufruf alles ab, was Code aus dem Projekt ausführen würde.
pub(crate) fn without_hooks(cmd: &mut Command, root: &Path) {
    cmd.arg("-c").arg(no_hooks()).args([
        "-c",
        "core.fsmonitor=false",
        "-c",
        "protocol.ext.allow=never",
        "-c",
        "protocol.fd.allow=never",
        "-c",
        "core.pager=cat",
        "-c",
        "core.askPass=",
        "-c",
        "diff.external=",
    ]);
    let hooks = config_hooks(root);
    let pairs: Vec<(String, String)> = hooks
        .into_iter()
        .map(|hook| (format!("hook.{}.enabled", hook.name), "false".to_string()))
        .collect();
    push_git_config(cmd, &pairs);
}

/// Schaltet alle konfigurierten Git-Filter (`clean`/`smudge`/`process`/`required`) ab.
fn disable_filters(cmd: &mut Command, root: &Path) {
    let out = crate::process::command("git")
        .current_dir(root)
        .args(["config", "-z", "--get-regexp", r"^filter\."])
        .held_output();
    let Ok(out) = out else {
        return;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut pairs = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for entry in text.split('\0') {
        let key = entry.split_once('\n').map_or(entry, |(k, _)| k);
        let Some(name) = key
            .strip_prefix("filter.")
            .and_then(|rest| rest.rsplit_once('.').map(|(n, _)| n))
        else {
            continue;
        };
        if !name.is_empty() && seen.insert(name.to_string()) {
            pairs.push((format!("filter.{name}.clean"), String::new()));
            pairs.push((format!("filter.{name}.smudge"), String::new()));
            pairs.push((format!("filter.{name}.process"), String::new()));
            pairs.push((format!("filter.{name}.required"), "false".to_string()));
        }
    }
    push_git_config(cmd, &pairs);
}

/// Hängt Git-Einstellungen über `GIT_CONFIG_*` an, ohne bereits gesetzte zu überschreiben.
fn push_git_config(cmd: &mut Command, pairs: &[(String, String)]) {
    if pairs.is_empty() {
        return;
    }
    let from_cmd = cmd
        .get_envs()
        .find(|(k, _)| *k == "GIT_CONFIG_COUNT")
        .and_then(|(_, v)| v?.to_str()?.parse::<usize>().ok());
    let start = from_cmd.unwrap_or_else(|| {
        std::env::var("GIT_CONFIG_COUNT")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    });
    for (i, (key, value)) in pairs.iter().enumerate() {
        let n = start + i;
        cmd.env(format!("GIT_CONFIG_KEY_{n}"), key)
            .env(format!("GIT_CONFIG_VALUE_{n}"), value);
    }
    cmd.env("GIT_CONFIG_COUNT", (start + pairs.len()).to_string());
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

    pub(super) fn launch(
        &self,
        args: &[&str],
        extra: &Extra<'_>,
        prepare: impl FnOnce(&mut Command),
    ) -> Result<GitOutput, GitOutput> {
        let root = self
            .workdir()
            .map_err(|e| GitOutput::failed(e.to_string()))?;
        let mut cmd = git_command_for(root, extra.url, extra.auth);
        if extra.no_filters {
            disable_filters(&mut cmd, root);
        }
        cmd.env("GIT_EDITOR", "true")
            .env("GIT_SEQUENCE_EDITOR", "true")
            .env("LC_ALL", "C")
            .args(args);
        if let Some(index) = extra.index {
            cmd.env("GIT_INDEX_FILE", index);
        }
        prepare(&mut cmd);
        let never = AtomicBool::new(false);
        let cancel = if extra.network { &*self.cancel } else { &never };
        let output = finish_gently(cmd, extra.input.map(<[u8]>::to_vec), cancel)
            .map_err(|e| GitOutput::failed(crate::toolbox::ToolboxError::not_started("git", &e)))?;
        // libgit2 hält den Index im Speicher und würde den alten Stand sehen.
        if let Ok(mut index) = self.inner.index() {
            let _ = index.read(false);
        }
        let out = GitOutput {
            stdout: output.stdout,
            stderr: output.stderr,
        };
        if output.success { Ok(out) } else { Err(out) }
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

    #[test]
    fn without_hooks_setzt_schutzschalter() {
        let dir = tempfile::tempdir().unwrap();
        let mut cmd = Command::new("git");
        without_hooks(&mut cmd, dir.path());
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for expected in [
            "core.fsmonitor=false",
            "protocol.ext.allow=never",
            "protocol.fd.allow=never",
            "core.pager=cat",
            "core.askPass=",
            "diff.external=",
        ] {
            assert!(
                args.contains(&expected.to_string()),
                "fehlt: {expected} in {args:?}"
            );
        }
    }
}
