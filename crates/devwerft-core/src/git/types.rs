use std::path::PathBuf;

use serde::Serialize;

use super::leftover::Leftover;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    TypeChange,
    Untracked,
}

/// Eine Datei mit Änderungen, getrennt nach Index (bereitgestellt) und Arbeitsverzeichnis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub path: String,
    pub staged: Option<ChangeKind>,
    pub unstaged: Option<ChangeKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RepoInfo {
    pub root: PathBuf,
    pub head_branch: Option<String>,
    pub detached: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BranchInfo {
    pub name: String,
    pub is_head: bool,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitInfo {
    pub id: String,
    pub summary: String,
    pub author: String,
    /// Sekunden seit 1970-01-01 UTC.
    pub time: i64,
}

/// Eine geänderte Datei innerhalb eines Commits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitFile {
    pub path: String,
    pub kind: ChangeKind,
    pub additions: usize,
    pub deletions: usize,
}

/// Vollständige Ansicht eines Commits inklusive (begrenztem) Unified Diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitDetail {
    pub id: String,
    pub summary: String,
    pub body: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub files: Vec<CommitFile>,
    pub diff: String,
    pub truncated: bool,
}

/// Ein Eintrag aus `git stash list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StashEntry {
    pub index: usize,
    pub reference: String,
    pub branch: String,
    pub message: String,
    pub time: i64,
}

/// Warum ein Branch zum Aufräumen vorgeschlagen wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CleanupReason {
    /// Alle Commits sind schon im Basis-Branch.
    Merged,
    /// Der Branch auf dem Server wurde gelöscht (meist nach einem Squash-Merge).
    Gone,
    /// Lange keine Commits mehr und nicht zusammengeführt.
    Stale,
}

/// Ein lokaler Branch, der aufgeräumt werden kann.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BranchCleanup {
    pub name: String,
    pub reason: CleanupReason,
    /// Commits, die nur auf diesem Branch liegen und im Basis-Branch fehlen.
    pub unique_commits: usize,
    /// Zeit des letzten Commits, Sekunden seit 1970-01-01 UTC.
    pub last_commit: i64,
    pub summary: String,
}

/// Ein gelöschter Branch mit seinem letzten Commit, damit er sich wiederherstellen lässt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct DeletedBranch {
    pub name: String,
    pub tip: String,
    /// Eingetragener Upstream (`branch.<name>.remote` und `.merge`), wird mit wiederhergestellt.
    #[serde(default)]
    pub upstream: Option<(String, String)>,
}

/// Eine Arbeitskopie (Git-Worktree) für einen parallel arbeitenden Agenten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Worktree {
    /// Kurzname, zugleich Ordnername.
    pub name: String,
    pub path: PathBuf,
    /// Erste Zeile der Aufgabe.
    pub task: String,
    /// Agent, der hier arbeitet (`claude`, `codex` …).
    pub agent: Option<String>,
    pub branch: String,
    /// Branch, in den die Arbeit zurückfließt.
    pub base: Option<String>,
    /// Offene, noch nicht gesicherte Dateien.
    pub changes: Vec<String>,
    /// Commits nur in der Arbeitskopie.
    pub ahead: usize,
    /// Commits, die der Basis-Branch seit dem Start dazubekommen hat.
    pub behind: usize,
    /// Der Ordner fehlt (z. B. von Hand gelöscht).
    pub missing: bool,
}

/// Ergebnis beim Zusammenführen einer Arbeitskopie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum MergeOutcome {
    Merged {
        commit: String,
        files: Vec<String>,
        fast_forward: bool,
    },
    /// Nichts zu tun, alles ist schon im Basis-Branch.
    UpToDate,
    /// Konflikte: nichts wurde verändert.
    Conflicts { files: Vec<String> },
    /// Der Agent hat Geheimdateien committet: nichts wurde verändert.
    Secrets { files: Vec<String> },
    /// In der Arbeit stehen noch Konfliktzeichen: nichts wurde verändert.
    Markers { found: Vec<Leftover> },
    /// Im Projektordner liegt Ungesichertes: nichts wurde verändert.
    Unsaved {
        files: Vec<String>,
        /// Es stammt ganz vom Zurückgehen in einer Sitzung (ADR-0075).
        rewound: bool,
    },
}
