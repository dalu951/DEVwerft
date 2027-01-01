//! Eigene Paketverzeichnisse, etwa eines Firmennetzes. Was dort liegt, kennt
//! das öffentliche Verzeichnis nicht. Das ist dann kein erfundenes Paket.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Eigene Paketverzeichnisse und ihre Geltungsbereiche.
///
/// Wo ein Scope oder Präfix eindeutig erkennbar ist (z. B. `@firma:registry=`
/// in `.npmrc`, `npmScopes` in `.yarnrc.yml` oder `GOPRIVATE`), gilt die
/// Ausnahme nur für passende Pakete. Ungescopte globale Einträge (z. B.
/// `registry=` ohne Scope, Cargo `[source.]`/`[registries.]`, PyPI-Index,
/// Packagist `repositories`, RubyGems `source`) gelten nur für echte
/// „unbekannt“-Antworten des öffentlichen Verzeichnisses, niemals für
/// Netz-, Timeout-, 5xx- oder JSON-Fehler.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct PrivateRegistries {
    ecosystems: BTreeSet<&'static str>,
    /// Scoped npm-Präfixe kleingeschrieben inklusive `/` (z. B. `@firma/`).
    npm_scopes: BTreeSet<String>,
    /// Private Go-Modulmuster aus `GOPRIVATE`.
    go_private: BTreeSet<String>,
}

impl PrivateRegistries {
    pub(super) fn covers(&self, ecosystem: &str, name: &str) -> bool {
        if self.ecosystems.contains(ecosystem) {
            return true;
        }
        match ecosystem {
            "npm" => {
                let lower = name.to_ascii_lowercase();
                self.npm_scopes
                    .iter()
                    .any(|prefix| lower.starts_with(prefix))
            }
            "Go" => self
                .go_private
                .iter()
                .any(|pattern| go_private_matches(pattern, name)),
            _ => false,
        }
    }
}

/// Ökosysteme bzw. Scopes, für die der Rechner oder das Projekt ein eigenes
/// Verzeichnis einträgt.
pub(super) fn own_registries(root: &Path) -> PrivateRegistries {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    find(root, home.as_deref(), |name| std::env::var(name).ok())
}

fn is_public_url(raw: &str, public_hosts: &[&str]) -> bool {
    let trimmed = raw.trim().trim_matches(['"', '\'']);
    let Some(host) = crate::url::url_host_strict(trimmed) else {
        return false;
    };
    public_hosts.iter().any(|public| host == *public)
}

fn parse_npmrc(text: &str, out: &mut PrivateRegistries) {
    let npm_hosts = ["registry.npmjs.org"];
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if value.is_empty() || is_public_url(value, &npm_hosts) {
            continue;
        }
        if key == "registry" {
            out.ecosystems.insert("npm");
        } else if let Some(scope) = key.strip_suffix(":registry")
            && scope.starts_with('@')
            && scope.len() > 1
            && !scope.contains('/')
        {
            out.npm_scopes
                .insert(format!("{}/", scope.to_ascii_lowercase()));
        }
    }
}

fn parse_yarnrc(text: &str, out: &mut PrivateRegistries) {
    let yarn_hosts = ["registry.yarnpkg.com", "registry.npmjs.org"];
    let mut in_scopes = false;
    let mut scopes_indent = 0usize;
    let mut current_scope: Option<(usize, String)> = None;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if in_scopes && indent <= scopes_indent {
            in_scopes = false;
            current_scope = None;
        }
        if in_scopes {
            if let Some((scope_indent, _)) = &current_scope
                && indent <= *scope_indent
            {
                current_scope = None;
            }
            if let Some(rest) = trimmed.strip_prefix("npmRegistryServer:") {
                let value = rest.trim();
                if !value.is_empty() && !is_public_url(value, &yarn_hosts) {
                    if let Some((_, scope)) = &current_scope {
                        out.npm_scopes.insert(format!("@{scope}/"));
                    } else {
                        out.ecosystems.insert("npm");
                    }
                }
            } else if current_scope.is_none()
                && let Some(scope) = trimmed.strip_suffix(':')
            {
                let scope = scope
                    .trim()
                    .trim_matches(['"', '\''])
                    .trim_start_matches('@');
                if !scope.is_empty() && !scope.contains('/') {
                    current_scope = Some((indent, scope.to_ascii_lowercase()));
                }
            }
            continue;
        }
        if trimmed == "npmScopes:" {
            in_scopes = true;
            scopes_indent = indent;
            current_scope = None;
            continue;
        }
        if indent == 0
            && let Some(rest) = trimmed.strip_prefix("npmRegistryServer:")
        {
            let value = rest.trim();
            if !value.is_empty() && !is_public_url(value, &yarn_hosts) {
                out.ecosystems.insert("npm");
            }
        }
    }
}

fn add_goprivate(raw: &str, out: &mut PrivateRegistries) {
    for part in raw.trim().trim_matches(['"', '\'']).split(',') {
        let pattern = part.trim().trim_end_matches('/');
        if !pattern.is_empty() {
            out.go_private.insert(pattern.to_string());
        }
    }
}

fn has_custom_goproxy(raw: &str) -> bool {
    let go_hosts = ["proxy.golang.org"];
    raw.trim()
        .trim_matches(['"', '\''])
        .split([',', '|'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && *entry != "direct" && *entry != "off")
        .any(|entry| !is_public_url(entry, &go_hosts))
}

fn go_private_matches(pattern: &str, name: &str) -> bool {
    fn seg_match(pat: &str, val: &str) -> bool {
        if !pat.contains('*') {
            return pat == val;
        }
        let mut parts = pat.split('*');
        let Some(first) = parts.next() else {
            return false;
        };
        let Some(mut rest) = val.strip_prefix(first) else {
            return false;
        };
        let tail: Vec<&str> = parts.collect();
        let Some((last, middle)) = tail.split_last() else {
            return rest.is_empty();
        };
        for part in middle {
            let Some(idx) = rest.find(part) else {
                return false;
            };
            rest = &rest[idx + part.len()..];
        }
        rest.ends_with(last)
    }

    let pattern = pattern.trim().trim_end_matches('/');
    if pattern.is_empty() {
        return false;
    }
    let pat_segs: Vec<&str> = pattern.split('/').collect();
    let name_segs: Vec<&str> = name.split('/').collect();
    if name_segs.len() < pat_segs.len() {
        return false;
    }
    pat_segs
        .iter()
        .zip(&name_segs)
        .all(|(pat, seg)| seg_match(pat, seg))
}

fn find(
    root: &Path,
    home: Option<&Path>,
    env: impl Fn(&str) -> Option<String>,
) -> PrivateRegistries {
    let near = |file: &str| fs::read_to_string(root.join(file)).unwrap_or_default();
    let far = |file: &str| {
        home.and_then(|home| fs::read_to_string(home.join(file)).ok())
            .unwrap_or_default()
    };
    let set = |names: &[&str], public_hosts: &[&str]| {
        names
            .iter()
            .filter_map(|name| env(name))
            .any(|v| !v.trim().is_empty() && !is_public_url(&v, public_hosts))
    };
    let custom_index_line = |text: &str, public_hosts: &[&str], pip_flags: bool| {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with(['#', ';']))
            .any(|line| {
                let url = if pip_flags {
                    line.strip_prefix("--index-url")
                        .or_else(|| line.strip_prefix("--extra-index-url"))
                        .or_else(|| line.strip_prefix("-i "))
                        .map(str::trim_start)
                } else {
                    line.strip_prefix("index-url")
                        .or_else(|| line.strip_prefix("extra-index-url"))
                        .map(str::trim_start)
                };
                url.and_then(|rest| {
                    rest.strip_prefix('=')
                        .unwrap_or(rest)
                        .split_whitespace()
                        .next()
                })
                .is_some_and(|val| !val.is_empty() && !is_public_url(val, public_hosts))
            })
    };

    let mut out = PrivateRegistries::default();
    if set(
        &["npm_config_registry", "NPM_CONFIG_REGISTRY"],
        &["registry.npmjs.org"],
    ) {
        out.ecosystems.insert("npm");
    }
    parse_npmrc(&near(".npmrc"), &mut out);
    parse_npmrc(&far(".npmrc"), &mut out);
    parse_yarnrc(&near(".yarnrc.yml"), &mut out);

    if [
        near(".cargo/config.toml"),
        near(".cargo/config"),
        far(".cargo/config.toml"),
        far(".cargo/config"),
    ]
    .iter()
    .any(|t| t.contains("[source.") || t.contains("[registries."))
    {
        out.ecosystems.insert("crates.io");
    }

    let pypi_hosts = ["pypi.org"];
    if set(
        &[
            "PIP_INDEX_URL",
            "PIP_EXTRA_INDEX_URL",
            "UV_INDEX_URL",
            "UV_EXTRA_INDEX_URL",
            "UV_DEFAULT_INDEX",
            "UV_INDEX",
        ],
        &pypi_hosts,
    ) || [
        far(".config/pip/pip.conf"),
        far(".pip/pip.conf"),
        far("AppData/Roaming/pip/pip.ini"),
    ]
    .iter()
    .any(|t| custom_index_line(t, &pypi_hosts, false))
        || custom_index_line(&near("requirements.txt"), &pypi_hosts, true)
        || ["[[tool.uv.index]]", "[[tool.poetry.source]]"]
            .iter()
            .any(|key| near("pyproject.toml").contains(key))
    {
        out.ecosystems.insert("PyPI");
    }

    if env("GOPROXY").is_some_and(|v| has_custom_goproxy(&v)) {
        out.ecosystems.insert("Go");
    }
    if let Some(value) = env("GOPRIVATE") {
        add_goprivate(&value, &mut out);
    }
    for text in [far(".config/go/env"), far("AppData/Roaming/go/env")] {
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(value) = line.strip_prefix("GOPROXY=")
                && has_custom_goproxy(value)
            {
                out.ecosystems.insert("Go");
            } else if let Some(value) = line.strip_prefix("GOPRIVATE=") {
                add_goprivate(value, &mut out);
            }
        }
    }

    if near("composer.json").contains("\"repositories\"") {
        out.ecosystems.insert("Packagist");
    }
    let gems = [near("Gemfile"), near("gems.rb")];
    if gems.iter().any(|t| {
        t.lines().any(|raw| {
            let line = raw.trim_start();
            let Some(rest) = line.strip_prefix("source") else {
                return false;
            };
            if !rest.starts_with(|c: char| c.is_whitespace() || c == '(') {
                return false;
            }
            let url = rest
                .trim_start_matches(|c: char| c.is_whitespace() || c == '(')
                .split([',', ')', ' ', '\t'])
                .next()
                .unwrap_or_default();
            !url.is_empty() && !is_public_url(url, &["rubygems.org"])
        })
    }) {
        out.ecosystems.insert("RubyGems");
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
        let empty = find(&root, Some(&home), none);
        assert!(!empty.covers("npm", "lodash"));
        assert!(!empty.covers("Go", "example.org/mod"));

        fs::write(
            home.join(".npmrc"),
            "registry=https://registry.npmjs.org/\n",
        )
        .unwrap();
        fs::write(root.join("Gemfile"), "source 'https://rubygems.org'\n").unwrap();
        let public = find(&root, Some(&home), none);
        assert!(!public.covers("npm", "lodash"));
        assert!(!public.covers("RubyGems", "rails"));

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
        let env = |name: &str| (name == "GOPRIVATE").then(|| "example.org,*.corp.intern".into());
        let found = find(&root, Some(&home), env);
        // Scoped npm-Registry gilt nur für den eigenen Scope.
        assert!(found.covers("npm", "@firma/intern"));
        assert!(!found.covers("npm", "@firmab/evil"));
        assert!(!found.covers("npm", "@fremd/paket"));
        assert!(!found.covers("npm", "lodash"));
        // GOPRIVATE gilt nur für passende Modulpräfixe.
        assert!(found.covers("Go", "example.org/team/mod"));
        assert!(found.covers("Go", "git.corp.intern/a/b"));
        assert!(!found.covers("Go", "example.org.evil.com/a"));
        assert!(!found.covers("Go", "github.com/fremd/mod"));
        assert!(found.covers("Packagist", "firma/paket"));
        assert!(found.covers("PyPI", "intern"));
        assert!(found.covers("RubyGems", "intern"));
        assert!(found.covers("crates.io", "intern"));
    }

    #[test]
    fn yarn_scopes_und_url_spoofing() {
        let dir = tempfile::tempdir().unwrap();
        let (root, home) = (dir.path().join("p"), dir.path().join("h"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(
            root.join(".yarnrc.yml"),
            "npmRegistryServer: https://registry.yarnpkg.com\n\
             npmScopes:\n\
               firma:\n\
                 npmRegistryServer: https://npm.example.org\n",
        )
        .unwrap();
        fs::write(root.join("requirements.txt"), "my-index-url==1.0.0\n").unwrap();
        let env = |name: &str| match name {
            "GOPROXY" => Some("https://proxy.golang.org,direct".into()),
            "PIP_INDEX_URL" => Some("https://evil.example/?ref=pypi.org".into()),
            _ => None,
        };
        let found = find(&root, Some(&home), env);
        assert!(found.covers("npm", "@firma/ui"));
        assert!(!found.covers("npm", "lodash"));
        assert!(!found.covers("Go", "github.com/fremd/mod"));
        // Host-Prüfung verhindert Query-Bypass gegen pypi.org.
        assert!(found.covers("PyPI", "intern"));
    }
}
