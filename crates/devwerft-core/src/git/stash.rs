//! Stash-Verwaltung über das installierte `git` ohne Shell (ADR-0033).

use std::path::Path;
use std::process::Command;

use super::error::GitError;
use super::types::StashEntry;

fn git_cmd(root: &Path, args: &[&str]) -> Result<String, GitError> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| GitError::Git(format!("Git konnte nicht gestartet werden: {e}")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let msg = if stderr.is_empty() { stdout } else { stderr };
        Err(GitError::Git(if msg.is_empty() {
            format!(
                "git {} fehlgeschlagen.",
                args.first().copied().unwrap_or("")
            )
        } else {
            msg
        }))
    }
}

/// Parst die Ausgabe von `git stash list --format=%gd%x00%ct%x00%gs`.
pub(crate) fn parse_stash_list(output: &str) -> Vec<StashEntry> {
    output
        .lines()
        .enumerate()
        .filter_map(|(fallback_idx, line)| {
            let mut parts = line.splitn(3, '\0');
            let reference = parts.next()?.trim();
            if reference.is_empty() {
                return None;
            }
            let time = parts.next()?.trim().parse::<i64>().unwrap_or(0);
            let subject = parts.next().unwrap_or("").trim();
            let index = reference
                .strip_prefix("stash@{")
                .and_then(|s| s.strip_suffix('}'))
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(fallback_idx);
            let (branch, message) = split_stash_subject(subject);
            Some(StashEntry {
                index,
                reference: reference.to_string(),
                branch,
                message,
                time,
            })
        })
        .collect()
}

fn split_stash_subject(subject: &str) -> (String, String) {
    if let Some(rest) = subject
        .strip_prefix("On ")
        .or_else(|| subject.strip_prefix("WIP on "))
        && let Some((branch, msg)) = rest.split_once(':')
    {
        return (branch.trim().to_string(), msg.trim().to_string());
    }
    (String::new(), subject.to_string())
}

pub fn stash_list(root: &Path) -> Result<Vec<StashEntry>, GitError> {
    let out = git_cmd(root, &["stash", "list", "--format=%gd%x00%ct%x00%gs"])?;
    Ok(parse_stash_list(&out))
}

pub fn stash_save(
    root: &Path,
    message: Option<&str>,
    include_untracked: bool,
) -> Result<(), GitError> {
    let mut args = vec!["stash", "push"];
    if include_untracked {
        args.push("--include-untracked");
    }
    let owned_msg = message
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(|m| format!("--message={m}"));
    if let Some(ref msg) = owned_msg {
        args.push(msg);
    }
    git_cmd(root, &args)?;
    Ok(())
}

fn stash_ref(index: usize) -> String {
    format!("stash@{{{index}}}")
}

pub fn stash_apply(root: &Path, index: usize) -> Result<(), GitError> {
    let target = stash_ref(index);
    git_cmd(root, &["stash", "apply", &target])?;
    Ok(())
}

pub fn stash_pop(root: &Path, index: usize) -> Result<(), GitError> {
    let target = stash_ref(index);
    git_cmd(root, &["stash", "pop", &target])?;
    Ok(())
}

pub fn stash_drop(root: &Path, index: usize) -> Result<(), GitError> {
    let target = stash_ref(index);
    git_cmd(root, &["stash", "drop", &target])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parst_stash_zeilen() {
        let raw = "stash@{0}\x001766000000\x00On main: Arbeit sichern\nstash@{1}\x001765999000\x00WIP on feat/x: abc Commit\n";
        let list = parse_stash_list(raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].index, 0);
        assert_eq!(list[0].branch, "main");
        assert_eq!(list[0].message, "Arbeit sichern");
        assert_eq!(list[1].index, 1);
        assert_eq!(list[1].branch, "feat/x");
    }
}
