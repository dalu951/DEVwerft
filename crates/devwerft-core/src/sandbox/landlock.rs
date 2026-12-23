//! Linux ohne nutzbares bubblewrap (z. B. Ubuntu 24.04 mit AppArmor-Sperre):
//! Landlock begrenzt die Dateien, ein seccomp-Filter sperrt Unix-Sockets, weil
//! Landlock sie erst ab ABI 9 kennt. Ohne den Filter käme der Agent über
//! D-Bus an den Schlüsselbund und über Docker an alles.
//!
//! Landlock kann nur erlauben, nicht ausnehmen. Liegt in einem erlaubten
//! Ordner etwas Verborgenes, werden deshalb seine übrigen Einträge einzeln
//! freigegeben. Schreibschutz innerhalb des Projekts gibt es hier nicht.

use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use landlock::{
    ABI, Access as _, AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreatedAttr,
    path_beneath_rules,
};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule,
};

use super::policy::{Access, Policy, SYSTEM};

const HANDLED: ABI = ABI::V3;

fn error(err: impl std::fmt::Display) -> io::Error {
    io::Error::other(err.to_string())
}

/// Ob der Kernel Landlock anbietet.
pub(super) fn available() -> bool {
    Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(ABI::V1))
        .and_then(|r| r.create())
        .is_ok()
        && socket_filter().is_ok()
}

/// Freigaben, bei denen Ordner mit Verborgenem in ihre Einträge zerlegt sind.
fn open_up(grants: &BTreeMap<PathBuf, Access>, hide: &[PathBuf]) -> Vec<(PathBuf, Access)> {
    let mut todo: Vec<(PathBuf, Access)> = grants.iter().map(|(p, a)| (p.clone(), *a)).collect();
    let mut done = Vec::new();
    while let Some((path, access)) = todo.pop() {
        if hide.iter().any(|h| path.starts_with(h)) && !grants.contains_key(&path) {
            continue;
        }
        if hide.iter().any(|h| h.starts_with(&path)) {
            let entries = std::fs::read_dir(&path).into_iter().flatten().flatten();
            // Verweise nicht auflösen: Sie könnten auf Verborgenes zeigen.
            todo.extend(
                entries
                    .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
                    .map(|e| (e.path(), access)),
            );
        } else {
            done.push((path, access));
        }
    }
    done
}

fn ruleset(policy: &Policy) -> io::Result<OwnedFd> {
    let read = AccessFs::from_read(HANDLED);
    let all = AccessFs::from_all(HANDLED);
    let system = SYSTEM
        .iter()
        .chain(&["/proc", "/run", "/var", "/mnt/wsl/resolv.conf"])
        .map(Path::new)
        // Liegt der Benutzerordner darin (`/var/home`), wäre er mit offen.
        .filter(|p| p.exists() && !policy.home.starts_with(p));
    let shared = ["/dev", "/tmp", "/var/tmp"].map(Path::new);
    let grants = open_up(&policy.grants, &policy.hide);
    let pick = |wanted: Access| {
        grants
            .iter()
            .filter(move |(_, a)| *a == wanted)
            .map(|(p, _)| p.as_path())
    };
    // `path_beneath_rules` lässt Rechte weg, die für Dateien nicht gelten.
    Ruleset::default()
        .handle_access(all)
        .and_then(|r| r.create())
        .and_then(|r| r.add_rules(path_beneath_rules(system, read)))
        .and_then(|r| r.add_rules(path_beneath_rules(shared, all)))
        .and_then(|r| r.add_rules(path_beneath_rules(pick(Access::Read), read)))
        .and_then(|r| r.add_rules(path_beneath_rules(pick(Access::Write), all)))
        .map_err(error)
        .and_then(|r| Option::<OwnedFd>::from(r).ok_or_else(|| error("Landlock fehlt")))
}

/// Verbietet neue Unix-Sockets. `socketpair` bleibt erlaubt, darüber sprechen
/// Programme mit ihren eigenen Kindprozessen. io_uring könnte den Filter
/// umgehen und ist deshalb ebenfalls gesperrt.
fn socket_filter() -> io::Result<BpfProgram> {
    let unix = SeccompCondition::new(
        0,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::Eq,
        libc::AF_UNIX as u64,
    )
    .and_then(|c| SeccompRule::new(vec![c]))
    .map_err(error)?;
    let arch = std::env::consts::ARCH.try_into().map_err(error)?;
    SeccompFilter::new(
        BTreeMap::from([
            (libc::SYS_socket, vec![unix]),
            (libc::SYS_io_uring_setup, vec![]),
        ]),
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EPERM as u32),
        arch,
    )
    .and_then(BpfProgram::try_from)
    .map_err(error)
}

/// Sperrt den Prozess ein, den `command` startet.
pub(super) fn confine(command: &mut Command, policy: &Policy) -> io::Result<()> {
    let rules = ruleset(policy)?;
    let filter = socket_filter()?;
    // SAFETY: Läuft zwischen fork und exec. Es gibt dort nur Systemaufrufe auf
    // vorher fertig angelegte Daten, keine Speicheranforderung und keine Sperren.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                || libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0) != 0
            {
                return Err(io::Error::last_os_error());
            }
            seccompiler::apply_filter(&filter)
                .map_err(|_| io::Error::from_raw_os_error(libc::EPERM))
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn zerlegt_ordner_mit_verborgenem() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/geheim"), "x").unwrap();
        fs::write(root.join("frei"), "x").unwrap();
        std::os::unix::fs::symlink(root.join("a/geheim"), root.join("verweis")).unwrap();
        let grants = BTreeMap::from([(root.clone(), Access::Write)]);
        let mut open = open_up(&grants, &[root.join("a/geheim")]);
        open.sort();
        assert_eq!(
            open,
            [
                (root.join("a/b"), Access::Write),
                (root.join("frei"), Access::Write)
            ]
        );
        assert_eq!(open_up(&grants, &[]).len(), 1);
    }
}
