//! Eigene Paketverzeichnisse, etwa eines Firmennetzes. Was dort liegt, kennt
//! das öffentliche Verzeichnis nicht. Das ist dann kein erfundenes Paket.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Ökosysteme, für die der Rechner oder das Projekt ein eigenes Verzeichnis
/// einträgt.
pub(super) fn own_registries(root: &Path) -> BTreeSet<&'static str> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    find(root, home.as_deref(), |name| std::env::var(name).ok())
}

fn find(
    root: &Path,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<String>,
) -> BTreeSet<&'static str> {
    let near = |file: &str| fs::read_to_string(root.join(file)).unwrap_or_default();
    let far = |file: &str| {
        home.and_then(|home| fs::read_to_string(home.join(file)).ok())
            .unwrap_or_default()
    };
    let set = |names: &[&str], public: &str| {
        names
            .iter()
            .filter_map(|name| env(name))
            .any(|v| !v.trim().is_empty() && !v.contains(public))
    };
    // Eine Zeile, die `key` nennt, aber nicht das öffentliche Verzeichnis.
    let line = |text: &str, key: &str, public: &str| {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.starts_with(['#', ';']))
            .any(|l| l.contains(key) && !l.contains(public))
    };

    let mut out = BTreeSet::new();
    let npm = "registry.npmjs.org";
    if set(&["npm_config_registry", "NPM_CONFIG_REGISTRY"], npm)
        || [near(".npmrc"), far(".npmrc")]
            .iter()
            .any(|t| line(t, "registry=", npm) || line(t, "registry =", npm))
        || line(
            &near(".yarnrc.yml"),
            "npmRegistryServer:",
            "registry.yarnpkg.com",
        )
    {
        out.insert("npm");
    }
    if [
        near(".cargo/config.toml"),
        near(".cargo/config"),
        far(".cargo/config.toml"),
        far(".cargo/config"),
    ]
    .iter()
    .any(|t| t.contains("[source.") || t.contains("[registries."))
    {
        out.insert("crates.io");
    }
    let pypi = "pypi.org";
    if set(
        &[
            "PIP_INDEX_URL",
            "PIP_EXTRA_INDEX_URL",
            "UV_INDEX_URL",
            "UV_EXTRA_INDEX_URL",
            "UV_DEFAULT_INDEX",
            "UV_INDEX",
        ],
        pypi,
    ) || [
        far(".config/pip/pip.conf"),
        far(".pip/pip.conf"),
        far("AppData/Roaming/pip/pip.ini"),
        near("requirements.txt"),
    ]
    .iter()
    .any(|t| line(t, "index-url", pypi))
        || ["[[tool.uv.index]]", "[[tool.poetry.source]]"]
            .iter()
            .any(|key| near("pyproject.toml").contains(key))
    {
        out.insert("PyPI");
    }
    let go = "proxy.golang.org";
    if set(&["GOPROXY"], go)
        || set(&["GOPRIVATE"], "\0")
        || [far(".config/go/env"), far("AppData/Roaming/go/env")]
            .iter()
            .any(|t| line(t, "GOPROXY=", go) || line(t, "GOPRIVATE=", "\0"))
    {
        out.insert("Go");
    }
    if near("composer.json").contains("\"repositories\"") {
        out.insert("Packagist");
    }
    let gems = [near("Gemfile"), near("gems.rb")];
    if gems.iter().any(|t| {
        t.lines()
            .any(|l| l.trim_start().starts_with("source") && !l.contains("rubygems.org"))
    }) {
        out.insert("RubyGems");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_eigene_verzeichnisse() {
        let dir = tempfile::tempdir().unwrap();
        let (root, home) = (dir.path().join("p"), dir.path().join("h"));
        fs::create_dir_all(root.join(".cargo")).unwrap();
        fs::create_dir_all(&home).unwrap();
        let none = |_: &str| None;
        assert!(find(&root, Some(&home), none).is_empty());

        fs::write(
            home.join(".npmrc"),
            "registry=https://registry.npmjs.org/\n",
        )
        .unwrap();
        fs::write(root.join("Gemfile"), "source 'https://rubygems.org'\n").unwrap();
        assert!(find(&root, Some(&home), none).is_empty());

        fs::write(
            root.join(".npmrc"),
            "@firma:registry=https://npm.example.org\n",
        )
        .unwrap();
        fs::write(root.join("Gemfile"), "source 'https://gems.example.org'\n").unwrap();
        fs::write(root.join(".cargo/config.toml"), "[registries.firma]\n").unwrap();
        fs::write(root.join("composer.json"), r#"{"repositories":[]}"#).unwrap();
        fs::write(
            root.join("requirements.txt"),
            "--extra-index-url https://x.org\n",
        )
        .unwrap();
        let env = |name: &str| (name == "GOPRIVATE").then(|| "example.org".to_string());
        assert_eq!(
            find(&root, Some(&home), env),
            ["Go", "Packagist", "PyPI", "RubyGems", "crates.io", "npm"].into()
        );
    }
}
