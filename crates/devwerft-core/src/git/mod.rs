//! Lokales Git. Umsetzung vorerst mit libgit2 (git2), gekapselt hinter `Repo`,
//! damit ein späterer Wechsel auf gitoxide die Aufrufer nicht berührt (ADR-0004).

mod cleanup;
mod error;
mod history;
mod repo;
mod types;

pub use error::GitError;
pub use history::{CommitMessage, TagRef};
pub use repo::Repo;
pub use types::{
    BranchCleanup, BranchInfo, ChangeKind, CleanupReason, CommitInfo, DeletedBranch, FileChange,
    RepoInfo,
};
