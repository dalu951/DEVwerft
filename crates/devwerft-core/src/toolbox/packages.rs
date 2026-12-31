//! Feste Fassungen mit Prüfsummen. Beim Anheben: Node.js aus `SHASUMS256.txt`
//! der Fassung, Git für Windows aus der Tabelle der Veröffentlichung, das Git
//! für macOS und Linux aus `script/embedded-git.json` im npm-Paket `dugite`.
//! `tests/toolbox.rs` lädt sie mit `-- echt` wirklich.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::harness::{HarnessKind, checked_package};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    Git,
    Node,
}

impl Tool {
    pub fn program(self) -> &'static str {
        match self {
            Tool::Git => "git",
            Tool::Node => "node",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tool::Git => "Git",
            Tool::Node => "Node.js",
        }
    }

    /// Wo das Programm in seinem ausgepackten Ordner liegt.
    pub(super) fn file(self, home: &Path) -> PathBuf {
        match self {
            Tool::Git if cfg!(windows) => home.join("cmd").join("git.exe"),
            Tool::Git => home.join("cmd").join("git"),
            Tool::Node if cfg!(windows) => home.join("node.exe"),
            Tool::Node => home.join("bin").join("node"),
        }
    }

    /// Die Fassung aus der Ausgabe von `--version`.
    pub(super) fn version_in(self, output: &str) -> Option<String> {
        let line = output.lines().next()?.trim();
        let version = line.trim_start_matches("git version ");
        (!version.is_empty()).then(|| version.trim_start_matches('v').to_string())
    }

    /// Seite des Herstellers für alle, die selbst installieren.
    pub fn page(self) -> &'static str {
        match self {
            Tool::Git => "https://git-scm.com/downloads",
            Tool::Node => "https://nodejs.org/en/download",
        }
    }
}

/// Ein Download für ein System.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Bundle {
    pub tool: Tool,
    /// Wie `--version` sie nennt.
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    /// Platz nach dem Auspacken, großzügig gerechnet.
    pub unpacked: u64,
}

const NODE: &str = "26.15.1";
const GIT: &str = "2.56.1";
/// Git für Windows zählt eigene Ausgaben derselben Fassung.
const GIT_WINDOWS: u32 = 2;

impl Bundle {
    pub fn here() -> Vec<Self> {
        Self::of(std::env::consts::OS, std::env::consts::ARCH)
    }

    pub fn file(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or(&self.url)
    }

    fn of(os: &str, arch: &str) -> Vec<Self> {
        let node = match (os, arch) {
            ("linux", "x86_64") => (
                "linux-x64.tar.gz",
                "1866b4e5a0116e006cdffd40c32980429760613406df18fa5e8900efd0a662cd",
                64_168_271,
            ),
            ("linux", "aarch64") => (
                "linux-arm64.tar.gz",
                "445cbe20f8dd106dabd470c81bcb0f7758684dac81dc2b68dffcb8af6de927b5",
                63_387_939,
            ),
            ("macos", "x86_64") => (
                "darwin-x64.tar.gz",
                "e03baed9ebdf74d98987bff133984d3546458ace517fe6669c6e995ff0c61a32",
                60_010_689,
            ),
            ("macos", "aarch64") => (
                "darwin-arm64.tar.gz",
                "61736b6519adcc3142aba5a7cffe0763cd750f96b58a27ea4c95f109d9fe6515",
                58_495_756,
            ),
            ("windows", "x86_64") => (
                "win-x64.zip",
                "d2547f11d5f9b9d227c73ae32ce7c47ea9acfdf1fe77421268909c5e0c37de1e",
                41_382_715,
            ),
            ("windows", "aarch64") => (
                "win-arm64.zip",
                "41319cc1ed09ff2ec785fcc23343867d03e9479c5ebed3546a7fa50fb220729a",
                36_992_411,
            ),
            _ => return Vec::new(),
        };
        let desktop = |file: &str| {
            format!(
                "https://github.com/desktop/dugite-native/releases/download/v{GIT}-1/dugite-native-v{GIT}-43cd244-{file}.tar.gz"
            )
        };
        let windows = |file: &str| {
            format!(
                "https://github.com/git-for-windows/git/releases/download/v{GIT}.windows.{GIT_WINDOWS}/PortableGit-{GIT}.{GIT_WINDOWS}-{file}.7z.exe"
            )
        };
        let git = match (os, arch) {
            ("linux", "x86_64") => (
                desktop("ubuntu-x64"),
                "ec5d29407d0cf0a0cbd00bbd89b79a91a8213c03581893fcc5e3709387c9ca19",
                67_478_414,
            ),
            ("linux", _) => (
                desktop("ubuntu-arm64"),
                "6b6ee4dd181bc513d4a5b63be9ddfd11c629c870a6bcd4fa5485ab9348f6e8be",
                25_260_990,
            ),
            ("macos", "x86_64") => (
                desktop("macOS-x64"),
                "4522e2bdcc52c8f205f5fe561d337a24fa0a16d190ac47eb85fcc09a5fdb9da4",
                67_474_483,
            ),
            ("macos", _) => (
                desktop("macOS-arm64"),
                "50d3cc0c2370304a137f52083912607b458fd05b2e1fed323379a8d264b5582a",
                63_505_301,
            ),
            (_, "x86_64") => (
                windows("64-bit"),
                "61c3b2828a05e801c8b0f70abfd6df3d8af8c25dfd117d96aadb28f6f326f391",
                69_576_064,
            ),
            _ => (
                windows("arm64"),
                "6f417e0941afd7fb2db81ffea2984bb77b8df23e595cb183bc38fb3b6d43e30e",
                66_947_504,
            ),
        };
        vec![
            Self {
                tool: Tool::Git,
                version: if os == "windows" {
                    format!("{GIT}.windows.{GIT_WINDOWS}")
                } else {
                    GIT.into()
                },
                url: git.0,
                sha256: git.1.into(),
                size: git.2,
                unpacked: 450_000_000,
            },
            Self {
                tool: Tool::Node,
                version: NODE.into(),
                url: format!("https://nodejs.org/dist/v{NODE}/node-v{NODE}-{}", node.0),
                sha256: node.1.into(),
                size: node.2,
                unpacked: 300_000_000,
            },
        ]
    }
}

/// Die Zahlen einer Fassung zum Vergleichen. Aus `2.56.1.windows.2` wird
/// `[2, 56, 1, 2]`, eine Vorabversion zählt wie ihre fertige Fassung.
pub(super) fn version_of(text: &str) -> Vec<u64> {
    let word = text
        .split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
        .unwrap_or_default();
    let word = word.split(['-', '+']).next().unwrap_or_default();
    word.split('.').filter_map(|n| n.parse().ok()).collect()
}

/// Paket samt Fassung, mit der DEVwerft geprüft ist (ADR-0059).
pub fn agent_package(agent: HarnessKind) -> Option<String> {
    super::AGENTS
        .contains(&agent)
        .then(|| checked_package(agent))
        .flatten()
}

/// Anleitung des Herstellers für alle, die den Agenten selbst installieren.
pub fn agent_page(agent: HarnessKind) -> Option<&'static str> {
    match agent {
        HarnessKind::Claude => Some("https://code.claude.com/docs/en/setup"),
        HarnessKind::Codex => Some("https://learn.chatgpt.com/docs/codex/cli"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jedes_system_bekommt_git_und_node() {
        for os in ["linux", "macos", "windows"] {
            for arch in ["x86_64", "aarch64"] {
                let bundles = Bundle::of(os, arch);
                assert_eq!(bundles.len(), 2, "{os} {arch}");
                for bundle in bundles {
                    assert!(bundle.url.starts_with("https://"));
                    assert_eq!(bundle.sha256.len(), 64);
                    assert!(bundle.unpacked > bundle.size);
                }
            }
        }
        assert!(Bundle::of("freebsd", "x86_64").is_empty());
        assert!(Bundle::of("linux", "riscv64").is_empty());
    }

    #[test]
    fn fassungen_werden_als_zahlen_verglichen() {
        let newer = |a: &str, b: &str| version_of(a) > version_of(b);
        assert!(newer("26.15.1", "26.9.3"));
        assert!(newer("git version 2.56.1.windows.2", "2.56.1.windows.1"));
        assert!(newer("codex-cli 0.180.0", "0.99.9"));
        assert!(!newer("v26.15.1", "26.15.1"));
        assert_eq!(version_of("2.1.358 (Claude Code)"), [2, 1, 358]);
        assert_eq!(version_of("unlesbar"), Vec::<u64>::new());
    }

    #[test]
    fn agenten_kommen_in_geprueften_fassungen() {
        let claude = agent_package(HarnessKind::Claude).unwrap();
        assert!(
            claude.starts_with("@anthropic-ai/claude-code@2."),
            "{claude}"
        );
        let codex = agent_package(HarnessKind::Codex).unwrap();
        assert!(codex.starts_with("@openai/codex@"), "{codex}");
        assert_eq!(agent_package(HarnessKind::Gemini), None);
    }
}
