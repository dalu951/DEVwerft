//! Linux: Umsetzung mit bubblewrap. Der Agent bekommt ein eigenes, leeres
//! Dateisystem, in das nur Erlaubtes eingehängt wird. bubblewrap kommt als
//! Abhängigkeit von WebKitGTK mit, ohne das die App nicht läuft.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::policy::{Access, Policy, SYSTEM};

/// Teile von `/run` für Namensauflösung (auch unter WSL2) und NixOS. Der Rest (Schlüsselbund,
/// Docker, D-Bus) fehlt im Agenten.
const RUN: [&str; 7] = [
    "/run/systemd/resolve",
    "/run/resolvconf",
    "/run/NetworkManager/resolv.conf",
    "/run/current-system",
    "/run/wrappers",
    "/run/opengl-driver",
    "/mnt/wsl/resolv.conf",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mount {
    Empty(PathBuf),
    Hidden(PathBuf),
    Guard(PathBuf),
    Bind(PathBuf, Access),
}

impl Mount {
    fn path(&self) -> &Path {
        match self {
            Mount::Empty(p) | Mount::Hidden(p) | Mount::Guard(p) | Mount::Bind(p, _) => p,
        }
    }
}

/// Argumente für `bwrap`, einschließlich `--` und ohne das Programm.
/// `links` sind Verweise direkt unter `/` (z. B. `/bin` → `usr/bin`).
pub(super) fn arguments(policy: &Policy, links: &[(PathBuf, PathBuf)]) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["--unshare-pid".into(), "--unshare-ipc".into()];
    let mut add = |parts: &[&dyn AsRef<std::ffi::OsStr>]| {
        args.extend(parts.iter().map(|p| p.as_ref().to_os_string()));
    };
    for (link, target) in links {
        add(&[&"--symlink", target, link]);
    }
    let linked = |dir: &str| links.iter().any(|(link, _)| link == Path::new(dir));
    for dir in SYSTEM.iter().chain(["/var"].iter()).filter(|d| !linked(d)) {
        add(&[&"--ro-bind-try", dir, dir]);
    }
    add(&[&"--proc", &"/proc", &"--dev", &"/dev"]);
    for dir in ["/tmp", "/run", "/var/tmp"] {
        add(&[&"--tmpfs", &dir]);
    }
    for dir in RUN {
        add(&[&"--ro-bind-try", &dir, &dir]);
    }

    // Übergeordnete Ordner zuerst; an gleicher Stelle zählt der letzte Eintrag.
    let mut mounts = Vec::new();
    if let Some(users) = policy.home.parent().filter(|p| p.parent().is_some()) {
        // Andere Benutzer, auch wenn sie unter einem Systemordner liegen.
        mounts.push(Mount::Empty(users.to_path_buf()));
    }
    mounts.push(Mount::Empty(policy.home.clone()));
    for (path, access) in &policy.grants {
        let system = SYSTEM.iter().any(|s| path.starts_with(s)) && !path.starts_with(&policy.home);
        if !(system && *access == Access::Read) {
            mounts.push(Mount::Bind(path.clone(), *access));
        }
    }
    for path in &policy.protect {
        mounts.push(Mount::Bind(path.clone(), Access::Read));
    }
    for path in &policy.guard {
        mounts.push(Mount::Guard(path.clone()));
    }
    for path in &policy.scratch {
        mounts.push(Mount::Empty(path.clone()));
    }
    for path in policy.hide.iter().chain(&policy.veil) {
        mounts.push(Mount::Hidden(path.clone()));
    }
    mounts.sort_by_key(|m| m.path().components().count());
    for mount in &mounts {
        match mount {
            Mount::Empty(path) => add(&[&"--tmpfs", path]),
            Mount::Hidden(path) if path.symlink_metadata().is_ok_and(|m| m.is_dir()) => {
                add(&[&"--tmpfs", path])
            }
            Mount::Hidden(path) | Mount::Guard(path) => add(&[&"--ro-bind", &"/dev/null", path]),
            Mount::Bind(path, Access::Read) => add(&[&"--ro-bind", path, path]),
            Mount::Bind(path, Access::Write) => add(&[&"--bind", path, path]),
        }
    }
    add(&[&"--chdir", &policy.workdir, &"--"]);
    args
}

/// Verweise direkt unter `/`.
#[cfg(target_os = "linux")]
pub(super) fn root_links() -> Vec<(PathBuf, PathBuf)> {
    let Ok(entries) = std::fs::read_dir("/") else {
        return Vec::new();
    };
    let mut links: Vec<_> = entries
        .flatten()
        .filter_map(|e| Some((e.path(), std::fs::read_link(e.path()).ok()?)))
        .collect();
    links.sort();
    links
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn text(policy: &Policy) -> String {
        arguments(policy, &[("/bin".into(), "usr/bin".into())])
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn haengt_uebergeordnetes_zuerst_ein_und_verbirgt_danach() {
        let policy = Policy {
            home: "/home/u".into(),
            workdir: "/home/u/go/proj".into(),
            grants: BTreeMap::from([
                ("/home/u/go".into(), Access::Read),
                ("/home/u/go/proj".into(), Access::Write),
                ("/usr/bin".into(), Access::Read),
            ]),
            protect: vec!["/home/u/go/proj/.git/hooks".into()],
            guard: vec!["/home/u/go/proj/.git/config".into()],
            hide: vec!["/home/u/go/geheim".into()],
            scratch: vec![],
            veil: None,
        };
        let args = text(&policy);
        let at = |needle: &str| {
            args.find(needle)
                .unwrap_or_else(|| panic!("{needle}: {args}"))
        };
        assert!(args.starts_with("--unshare-pid --unshare-ipc "));
        assert!(at("--tmpfs /home ") < at("--tmpfs /home/u "));
        assert!(at("--tmpfs /home/u ") < at("--ro-bind /home/u/go "));
        assert!(at("--ro-bind /home/u/go ") < at("--bind /home/u/go/proj "));
        assert!(at("--bind /home/u/go/proj ") < at("--ro-bind /home/u/go/proj/.git/hooks "));
        assert!(
            at("--bind /home/u/go/proj ") < at("--ro-bind /dev/null /home/u/go/proj/.git/config")
        );
        assert!(args.contains("--ro-bind /dev/null /home/u/go/geheim"));
        assert!(args.contains("--symlink usr/bin /bin"));
        assert!(!args.contains("--ro-bind-try /bin"));
        assert!(!args.contains("/usr/bin /usr/bin"));
        assert!(args.ends_with("--chdir /home/u/go/proj --"));
    }

    #[test]
    fn benutzerordner_direkt_unter_der_wurzel() {
        let policy = Policy {
            home: "/root".into(),
            workdir: "/root/p".into(),
            grants: BTreeMap::new(),
            protect: vec![],
            guard: vec![],
            hide: vec![],
            scratch: vec![],
            veil: None,
        };
        let args = text(&policy);
        assert!(args.contains("--tmpfs /root "));
        assert!(!args.contains("--tmpfs / "));
    }

    #[cfg(unix)]
    #[test]
    fn verweis_auf_ordner_wird_als_dev_null_verborgen() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("echt");
        let link = dir.path().join("verweis");
        std::fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let policy = Policy {
            home: dir.path().to_path_buf(),
            workdir: dir.path().to_path_buf(),
            grants: BTreeMap::new(),
            protect: vec![],
            guard: vec![],
            hide: vec![link.clone()],
            scratch: vec![],
            veil: None,
        };
        let args = text(&policy);
        assert!(
            args.contains(&format!("--ro-bind /dev/null {}", link.display())),
            "{args}"
        );
    }
}
