//! Lokales Git. Umsetzung vorerst mit libgit2 (git2), gekapselt hinter `Repo`,
//! damit ein späterer Wechsel auf gitoxide die Aufrufer nicht berührt (ADR-0004).

mod afar;
mod cleanup;
mod clone;
mod commit;
mod config;
mod error;
mod graph;
mod history;
mod hooks;
mod leftover;
mod locks;
mod native;
mod origin;
mod push;
mod replay;
mod repo;
mod review;
mod since;
mod snapshot;
mod stash;
mod sync;
mod tracked;
mod types;
mod versions;
mod withheld;
mod worktree;

pub use afar::{ChangeDetail, ChangeList, ChangedFile};
#[cfg(test)]
pub(crate) use clone::clone_local_for_test;
pub use clone::{clone_repo, validate_clone_url};
pub use commit::{CommitProblem, CommitRules};
pub use error::GitError;
pub use graph::{Edge, GraphPage, GraphRow, GraphScope, Graphs, RefKind, RefLabel};
pub use history::{CommitMessage, TagRef};
pub use leftover::Leftover;
pub(crate) use native::without_hooks;
pub use origin::{Blame, FileCommit, FileHistory};
pub(crate) use replay::Stage;
pub use repo::Repo;
pub(crate) use repo::{blob_id, contained_path, text_diff};
pub use review::{
    LineKind, NewReviewNote, RejectUndo, ReviewFile, ReviewHunk, ReviewLine, ReviewNote,
    ReviewSide, feedback_prompt,
};
pub use since::{Base, FileSince};
pub use stash::{stash_apply, stash_drop, stash_list, stash_pop, stash_save};
pub use sync::{
    ConflictFile, Operation, PullMode, Remote, Segment, SyncOutcome, SyncState,
    conflict_agent_brief, parse_conflicts,
};
#[cfg(test)]
pub(crate) use tracked::track_all;
pub(crate) use tracked::{overlooked, tracked_below, tracked_entries};
pub use types::{
    BranchCleanup, BranchInfo, ChangeKind, CleanupReason, CommitDetail, CommitFile, CommitInfo,
    DeletedBranch, FileChange, MergeOutcome, RepoInfo, StashEntry, Worktree,
};
pub use versions::FileVersion;
pub use withheld::Withheld;
pub use worktree::{WORKTREE_BRANCH_PREFIX, slugify};
