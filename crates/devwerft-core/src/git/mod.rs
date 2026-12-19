//! Lokales Git. Umsetzung vorerst mit libgit2 (git2), gekapselt hinter `Repo`,
//! damit ein späterer Wechsel auf gitoxide die Aufrufer nicht berührt (ADR-0004).

mod cleanup;
mod error;
mod history;
mod repo;
mod review;
mod sync;
mod types;
mod worktree;

pub use error::GitError;
pub use history::{CommitMessage, TagRef};
pub use repo::Repo;
pub use review::{
    LineKind, NewReviewNote, RejectUndo, ReviewFile, ReviewHunk, ReviewLine, ReviewNote,
    ReviewSide, feedback_prompt,
};
pub use sync::{
    ConflictFile, Operation, PullMode, Remote, Segment, SyncOutcome, SyncState, parse_conflicts,
};
pub use types::{
    BranchCleanup, BranchInfo, ChangeKind, CleanupReason, CommitInfo, DeletedBranch, FileChange,
    MergeOutcome, RepoInfo, Worktree,
};
pub use worktree::{WORKTREE_BRANCH_PREFIX, slugify};
