//! Lokales Git. Umsetzung vorerst mit libgit2 (git2), gekapselt hinter `Repo`,
//! damit ein späterer Wechsel auf gitoxide die Aufrufer nicht berührt (ADR-0004).

mod cleanup;
mod clone;
mod error;
mod history;
mod repo;
mod review;
mod stash;
mod sync;
mod types;
mod versions;
mod worktree;

pub use clone::{clone_repo, validate_clone_url};
pub use error::GitError;
pub use history::{CommitMessage, TagRef};
pub use repo::Repo;
pub use review::{
    LineKind, NewReviewNote, RejectUndo, ReviewFile, ReviewHunk, ReviewLine, ReviewNote,
    ReviewSide, feedback_prompt,
};
pub use stash::{stash_apply, stash_drop, stash_list, stash_pop, stash_save};
pub use sync::{
    ConflictFile, Operation, PullMode, Remote, Segment, SyncOutcome, SyncState,
    conflict_agent_brief, parse_conflicts,
};
pub use types::{
    BranchCleanup, BranchInfo, ChangeKind, CleanupReason, CommitDetail, CommitFile, CommitInfo,
    DeletedBranch, FileChange, MergeOutcome, RepoInfo, StashEntry, Worktree,
};
pub use versions::FileVersion;
pub use worktree::{WORKTREE_BRANCH_PREFIX, slugify};
