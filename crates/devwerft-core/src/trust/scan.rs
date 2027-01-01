//! Findet die Teile eines Projekts, die Agenten oder der Editor von selbst
//! laden, und bildet ihre Fingerabdrücke.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::commands;
use crate::foreign;
use crate::git::{Repo, tracked_below};

/// Ordner, in denen Agenten ihre Einstellungen suchen.
const AGENT_DIRS: [&str; 9] = [
    ".claude",
    ".claude-plugin",
    ".codex",
    ".gemini",
    ".qwen",
    ".kimi",
    ".kimi-code",
    ".opencode",
    ".agents",
];

/// Einzelne Dateien, die Agenten lesen.
const AGENT_FILES: [&str; 3] = [".mcp.json", "opencode.json", "opencode.jsonc"];

/// Hier liegen keine Projekteinstellungen, aber oft sehr viele Dateien. Nur was
/// in Git steht, zählt auch hier (ADR-0096).
const SKIPPED: [&str; 7] = [
    ".git",
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    ".pnpm-store",
];

/// Was Agenten in ihrem Ordner während der Arbeit selbst ablegen.
const RUNTIME: [&str; 17] = [
    "worktrees",
    "plans",
    "prps",
    "prds",
    "agent-memory",
    "agent-memory-local",
    "todos",
    "tasks",
    "logs",
    "cache",
    "tmp",
    "sessions",
    "session-data",
    "shell-snapshots",
    "projects",
    "history",
    "checkpoints",
];

/// OpenCode legt diese Dateien in `.opencode` selbst an. Sie zählen nur, wenn
/// das Projekt sie mitbringt, sie also in Git stehen.
const SELF_MADE: [&str; 6] = [
    "node_modules",
    "package.json",
    "package-lock.json",
    "bun.lock",
    "bun.lockb",
    ".gitignore",
];

/// Reiner Text und Beiwerk, das nichts auslöst.
const PASSIVE: [&str; 11] = [
    "md", "mdx", "txt", "log", "jsonl", "lock", "png", "jpg", "jpeg", "gif", "svg",
];

/// Größer ist keine dieser Dateien; gelesen wird nur so viel Text.
pub(super) const MAX_TEXT: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PartKind {
    /// Einstellungen eines Agenten: Hooks, Rechte, Umgebungsvariablen.
    Settings,
    Hook,
    /// MCP-Server.
    Server,
    /// Programmcode, den ein Agent in sich selbst lädt.
    Plugin,
    /// Datei im Projekt, die eine Einstellung aufruft.
    Script,
    Skill,
    /// Unteragenten, eigene Befehle und Ausgabestile.
    Command,
    /// Startet beim Öffnen des Projekts im Editor.
    Editor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    /// Pfad im Projekt, mit `/` getrennt.
    pub path: String,
    pub kind: PartKind,
    /// Befehle, Plugins und Adressen aus der Datei.
    pub runs: Vec<String>,
    /// Enthält Zeichen, die man beim Lesen nicht sieht.
    pub hidden: bool,
    /// Fingerabdruck des Inhalts.
    pub hash: String,
}

struct Scan<'a> {
    /// Aufgelöster Projektordner.
    root: &'a Path,
    repo: OnceCell<Option<Repo>>,
    parts: BTreeMap<String, Part>,
    /// Schon besuchte Ordner, gegen Verweise im Kreis.
    seen: BTreeSet<(PathBuf, bool)>,
}

/// Alle Teile unter `root`. `root` muss aufgelöst sein. `setup` sind Befehle,
/// die die App dort selbst ausführt; Skripte des Projekts darin zählen mit.
pub(super) fn parts(root: &Path, setup: &[String]) -> Vec<Part> {
    let mut scan = Scan {
        root,
        repo: OnceCell::new(),
        parts: BTreeMap::new(),
        seen: Default::default(),
    };
    scan.project(root);
    scan.tracked_aside();
    for command in setup {
        for word in commands::words(command) {
            scan.reference(root, &word, false);
        }
    }
    scan.parts.into_values().collect()
}

fn entries(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut list: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    list.sort();
    list
}

impl Scan<'_> {
    fn repo(&self) -> Option<&Repo> {
        self.repo
            .get_or_init(|| Repo::open(self.root).ok())
            .as_ref()
    }

    /// Gewöhnlicher Ordner des Projekts: sucht nach Einstellungen, auch in
    /// Unterordnern, denn Agenten lesen sie dort ebenfalls.
    fn project(&mut self, dir: &Path) {
        for path in self.settings(dir) {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if !SKIPPED.contains(&name.to_ascii_lowercase().as_str())
                && path.symlink_metadata().is_ok_and(|m| m.is_dir())
            {
                self.project(&path);
            }
        }
    }

    /// Einstellungen in übergangenen Ordnern, die das Projekt selbst mitbringt.
    fn tracked_aside(&mut self) {
        let is = |list: &[&str], part: &str| list.contains(&part.to_ascii_lowercase().as_str());
        let mut dirs = BTreeSet::new();
        for file in tracked_below(self.root).unwrap_or_default() {
            let parts: Vec<&str> = file.split('/').collect();
            let settings = parts.iter().position(|part| {
                is(&AGENT_DIRS, part) || is(&AGENT_FILES, part) || is(&[".vscode"], part)
            });
            if let Some(at) = settings
                && parts[..at].iter().any(|part| is(&SKIPPED, part))
            {
                dirs.insert(self.root.join(parts[..at].join("/")));
            }
        }
        for dir in dirs {
            self.settings(&dir);
        }
    }

    /// Nimmt die Einstellungen in genau diesem Ordner auf und gibt alles andere
    /// darin zurück.
    fn settings(&mut self, dir: &Path) -> Vec<PathBuf> {
        let mut others = Vec::new();
        for (name, path) in entries(dir) {
            // Manche Dateisysteme unterscheiden Groß und Klein nicht.
            let lower = name.to_ascii_lowercase();
            if AGENT_DIRS.contains(&lower.as_str()) {
                self.agent_dir(&path, None);
            } else if AGENT_FILES.contains(&lower.as_str()) {
                let kind = if lower == ".mcp.json" {
                    PartKind::Server
                } else {
                    PartKind::Settings
                };
                self.file(&path, kind);
            } else if lower == ".vscode" {
                let Some(real) = self.inside(&path) else {
                    self.link(&path, PartKind::Editor);
                    continue;
                };
                if real.is_dir() {
                    for (name, path) in entries(&real) {
                        if name.eq_ignore_ascii_case("tasks.json") {
                            self.file(&path, PartKind::Editor);
                        }
                    }
                }
            } else {
                others.push(path);
            }
        }
        others
    }

    /// Ordner eines Agenten. `area` ist der Bereich darin, z. B. `skills`.
    fn agent_dir(&mut self, dir: &Path, area: Option<PartKind>) {
        let Some(real) = self.inside(dir) else {
            return self.link(dir, area.unwrap_or(PartKind::Settings));
        };
        if real.is_file() {
            return self.file(dir, PartKind::Settings);
        }
        if !self.seen.insert((real.clone(), area.is_some())) {
            return;
        }
        let is_opencode = area.is_none()
            && dir
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(".opencode"));
        for (name, path) in entries(&real) {
            let lower = name.to_ascii_lowercase();
            if is_opencode
                && SELF_MADE.contains(&lower.as_str())
                && self.repo().is_some()
                && !self.tracked(&path)
            {
                continue;
            }
            if lower == ".git" || lower == "__pycache__" || lower == ".ds_store" {
                continue;
            }
            let ext = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
            if path.is_dir() {
                if area.is_none() && RUNTIME.contains(&lower.as_str()) {
                    continue;
                }
                self.agent_dir(&path, area.or_else(|| area_of(&lower)));
            } else if let Some(kind) = area {
                self.file(&path, kind);
            } else if !PASSIVE.contains(&ext) {
                let kind = match lower.as_str() {
                    "hooks.json" => PartKind::Hook,
                    "mcp.json" | ".mcp.json" | "mcp_config.json" => PartKind::Server,
                    _ => PartKind::Settings,
                };
                self.file(&path, kind);
            }
        }
    }

    /// Aufgelöster Pfad, wenn er im Projekt liegt.
    fn inside(&self, path: &Path) -> Option<PathBuf> {
        path.canonicalize()
            .ok()
            .filter(|real| real.starts_with(self.root))
    }

    fn name(&self, path: &Path) -> String {
        let rel = path.strip_prefix(self.root).unwrap_or(path);
        if rel.to_str().is_none() {
            // Eindeutig, sonst verdeckt ein ungültiger Name den nächsten.
            return format!("{rel:?}");
        }
        let parts: Vec<_> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect();
        parts.join("/")
    }

    /// Ob Git diese Datei oder etwas in diesem Ordner verwaltet.
    fn tracked(&self, path: &Path) -> bool {
        self.repo().is_some_and(|r| r.tracks(&self.name(path)))
    }

    /// Ein Verweis nach draußen: Ein Pull kann sein Ziel ändern, aber nicht,
    /// was dort liegt.
    fn link(&mut self, path: &Path, kind: PartKind) {
        let name = self.name(path);
        let target = fs::read_link(path).unwrap_or_default();
        let hash = hex(&Sha256::digest(format!("Verweis:{}", target.display())));
        self.parts.entry(name.clone()).or_insert(Part {
            path: name,
            kind,
            runs: vec![format!("→ {}", target.display())],
            hidden: false,
            hash,
        });
    }

    fn file(&mut self, path: &Path, kind: PartKind) {
        let Some(real) = self.inside(path) else {
            return self.link(path, kind);
        };
        let name = self.name(&real);
        if !real.is_file() || self.parts.contains_key(&name) {
            return;
        }
        let (text, digest) = read_text_and_hash(&real);
        let runs = text
            .as_deref()
            .map(|t| commands::find(&name, t))
            .unwrap_or_default();
        let part = Part {
            path: name.clone(),
            kind,
            runs: runs.shown.clone(),
            hidden: foreign::has_invisible(&name)
                || text.as_deref().is_some_and(foreign::has_invisible),
            hash: digest,
        };
        self.parts.insert(name, part);
        // Der Ordner, von dem aus relative Angaben gelten: das Projekt, der
        // Ordner der Datei oder der, in dem `.claude` & Co. liegen.
        let above: Vec<PathBuf> = real
            .ancestors()
            .skip(1)
            .take_while(|a| a.starts_with(self.root))
            .map(Path::to_path_buf)
            .collect();
        for text in &runs.shown {
            let words = commands::words(text);
            // `cd ordner && node skript.js`
            let mut bases = above.clone();
            for base in &above {
                let dirs = words.iter().filter_map(|w| self.inside(&base.join(w)));
                bases.extend(dirs.filter(|d| d.is_dir()));
            }
            for word in &words {
                for base in &bases {
                    self.reference(base, word, false);
                }
            }
        }
        for path in &runs.paths {
            for base in &above {
                self.reference(base, path, true);
            }
        }
    }

    /// Nimmt eine Datei oder einen Ordner auf, den eine Einstellung nennt.
    /// `is_path`: Die Angabe ist sicher ein Pfad, nicht nur ein Wort aus einem
    /// Befehl, das zufällig wie ein Ordner heißt.
    fn reference(&mut self, base: &Path, word: &str, is_path: bool) {
        let has_folder = is_path || Path::new(word).components().count() > 1;
        // Node & Co. ergänzen fehlende Endungen selbst.
        let found = ["", ".js", ".mjs", ".cjs", ".ts", ".py"]
            .iter()
            .filter(|ext| ext.is_empty() || has_folder)
            .find_map(|ext| self.inside(&base.join(format!("{word}{ext}"))));
        let Some(real) = found else { return };
        if real.is_file() {
            // Bauergebnisse kommen nicht mit einem Pull.
            if !self.repo().is_some_and(|r| r.ignores(&self.name(&real))) {
                self.file(&real, PartKind::Script);
            }
            return;
        }
        if !real.is_dir() || !has_folder {
            return;
        }
        if !base.starts_with(&real) {
            // Lokales Plugin oder ein Ordner als Programm (`node ./hook`).
            self.agent_dir(&real, Some(PartKind::Plugin));
        } else if is_path {
            // Das Projekt ist selbst das Plugin: nur dessen übliche Ordner.
            for (name, path) in entries(&real) {
                if let Some(kind) = area_of(&name).filter(|_| path.is_dir()) {
                    self.agent_dir(&path, Some(kind));
                }
            }
        }
    }
}

fn area_of(name: &str) -> Option<PartKind> {
    Some(match name {
        "hooks" | "hook" => PartKind::Hook,
        "plugin" | "plugins" | "tool" | "tools" | "extension" | "extensions" => PartKind::Plugin,
        "skill" | "skills" => PartKind::Skill,
        "agent" | "agents" | "command" | "commands" | "prompts" | "workflows" | "output-styles"
        | "mode" | "modes" => PartKind::Command,
        _ => return None,
    })
}

/// Inhalt als Text. `None` bei Verweisen, Binärdateien, zu großen und unlesbaren.
pub(super) fn read_text(path: &Path) -> Option<String> {
    if !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_TEXT {
        return None;
    }
    let mut content = Vec::with_capacity(meta.len() as usize);
    file.by_ref()
        .take(MAX_TEXT + 1)
        .read_to_end(&mut content)
        .ok()?;
    if content.len() as u64 > MAX_TEXT {
        return None;
    }
    String::from_utf8(content).ok()
}

/// Liest Inhalt und Fingerabdruck über denselben Dateideskriptor, damit beide
/// sicher zur selben Fassung gehören (kein TOCTOU). Unlesbares bekommt einen
/// eigenen Wert, damit es nicht für geprüft gilt, sobald es lesbar wird.
pub(super) fn read_text_and_hash(path: &Path) -> (Option<String>, String) {
    let read = || -> std::io::Result<(Option<String>, String)> {
        if !path.symlink_metadata()?.is_file() {
            return Err(std::io::Error::other("keine reguläre Datei"));
        }
        let mut file = fs::File::open(path)?;
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::other("keine reguläre Datei"));
        }
        let mut sha = Sha256::new();
        let mut buffer = vec![0; 64 * 1024];
        let mut content = Vec::new();
        let mut keep_text = true;
        loop {
            match file.read(&mut buffer)? {
                0 => break,
                n => {
                    let chunk = &buffer[..n];
                    sha.update(chunk);
                    if keep_text {
                        if content.len().saturating_add(n) as u64 <= MAX_TEXT {
                            content.extend_from_slice(chunk);
                        } else {
                            keep_text = false;
                            content.clear();
                        }
                    }
                }
            }
        }
        let text = keep_text.then(|| String::from_utf8(content).ok()).flatten();
        Ok((text, hex(&sha.finalize())))
    };
    read().unwrap_or_else(|_| (None, "unlesbar".into()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_text_und_hash_zusammen() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        fs::write(&file, "{}").unwrap();
        let (text, digest) = read_text_and_hash(&file);
        assert_eq!(text.as_deref(), Some("{}"));
        assert_eq!(digest, hex(&Sha256::digest(b"{}")));
        assert_eq!(read_text(&file).as_deref(), Some("{}"));
    }

    #[cfg(unix)]
    #[test]
    fn verweigert_verweise_und_fifos() {
        use std::os::unix::fs::symlink;
        use std::process::Command;

        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("ziel.txt");
        fs::write(&target, "geheim").unwrap();
        let link = dir.path().join("link.txt");
        symlink(&target, &link).unwrap();
        assert_eq!(read_text(&link), None);
        assert_eq!(read_text_and_hash(&link), (None, "unlesbar".into()));

        let fifo = dir.path().join("pipe");
        if Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success())
        {
            assert_eq!(read_text(&fifo), None);
            assert_eq!(read_text_and_hash(&fifo), (None, "unlesbar".into()));
        }
    }
}
