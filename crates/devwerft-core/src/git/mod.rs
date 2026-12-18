//! Lokales Git. Umsetzung vorerst mit libgit2 (git2), gekapselt hinter `Repo`,
//! damit ein späterer Wechsel auf gitoxide die Aufrufer nicht berührt (ADR-0004).

mod error;
mod repo;
mod types;

pub use error::GitError;
pub use repo::Repo;
pub use types::{BranchInfo, ChangeKind, CommitInfo, FileChange, RepoInfo};
