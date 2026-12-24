import { invoke } from "#lib/tauri";
import { labels, t } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/git/types.rs
export type ChangeKind = "added" | "modified" | "deleted" | "renamed" | "type-change" | "untracked";

export interface FileChange {
  path: string;
  staged: ChangeKind | null;
  unstaged: ChangeKind | null;
}

export interface RepoInfo {
  root: string;
  head_branch: string | null;
  detached: boolean;
}

export interface BranchInfo {
  name: string;
  is_head: boolean;
  upstream: string | null;
  ahead: number;
  behind: number;
}

export interface CommitInfo {
  id: string;
  summary: string;
  author: string;
  time: number;
}

export interface CommitFile {
  path: string;
  kind: ChangeKind;
  additions: number;
  deletions: number;
}

export interface CommitDetail {
  id: string;
  summary: string;
  body: string;
  author: string;
  email: string;
  time: number;
  files: CommitFile[];
  diff: string;
  truncated: boolean;
}

// Spiegel von CommitRules aus crates/devwerft-core/src/git/commit.rs
export type CommitProblem =
  | { kind: "git-missing" }
  | { kind: "lfs-missing" | "dirty-submodule" | "nested-repository"; path: string }
  | { kind: "conflict-markers"; path: string; line: number };

export interface CommitRules {
  hooks: string[];
  signed: boolean;
  lfs: boolean;
  problems: CommitProblem[];
}

/** Was beim nächsten Commit passiert, in kurzen Sätzen. */
export function commitRuleNotes(rules: CommitRules): string[] {
  const notes: string[] = [];
  if (rules.hooks.length) notes.push(t("git.ruleHooks", { hooks: rules.hooks.join(", ") }));
  if (rules.signed) notes.push(t("git.ruleSigned"));
  if (rules.lfs) notes.push(t("git.ruleLfs"));
  return notes;
}

/** Was den nächsten Commit verhindern würde oder nicht hineingehört und wie es weitergeht. */
export function commitProblemText(problem: CommitProblem): string {
  switch (problem.kind) {
    case "git-missing":
      return t("git.problemGitMissing");
    case "lfs-missing":
      return t("git.problemLfsMissing", { path: problem.path });
    case "dirty-submodule":
      return t("git.problemDirtySubmodule", { path: problem.path });
    case "nested-repository":
      return t("git.problemNestedRepository", { path: problem.path });
    case "conflict-markers":
      return t("git.problemConflictMarkers", { path: problem.path, line: problem.line });
  }
}

export interface StashEntry {
  index: number;
  reference: string;
  branch: string;
  message: string;
  time: number;
}

export function diffLineClass(line: string): string {
  if (line.startsWith("@@")) return "hunk";
  if (line.startsWith("+") && !line.startsWith("+++")) return "add";
  if (line.startsWith("-") && !line.startsWith("---")) return "del";
  return "";
}

export const kindLabel = labels<ChangeKind>("change");

export const git = {
  open: (repo: string) => invoke<RepoInfo>("git_open", { repo }),
  status: (repo: string) => invoke<FileChange[]>("git_status", { repo }),
  diff: (repo: string, file: string, staged: boolean) =>
    invoke<string>("git_diff", { repo, file, staged }),
  stage: (repo: string, files: string[]) => invoke<void>("git_stage", { repo, files }),
  unstage: (repo: string, files: string[]) => invoke<void>("git_unstage", { repo, files }),
  commit: (repo: string, message: string) => invoke<string>("git_commit", { repo, message }),
  commitRules: (repo: string) => invoke<CommitRules>("git_commit_rules", { repo }),
  amend: (repo: string, message: string) => invoke<string>("git_amend", { repo, message }),
  discard: (repo: string, file: string) => invoke<void>("git_discard", { repo, file }),
  commitDetail: (repo: string, sha: string) => invoke<CommitDetail>("git_commit_detail", { repo, sha }),
  stashList: (repo: string) => invoke<StashEntry[]>("git_stash_list", { repo }),
  stashSave: (repo: string, message: string | null, includeUntracked: boolean) =>
    invoke<void>("git_stash_save", { repo, message, includeUntracked }),
  stashApply: (repo: string, index: number) => invoke<void>("git_stash_apply", { repo, index }),
  stashPop: (repo: string, index: number) => invoke<void>("git_stash_pop", { repo, index }),
  stashDrop: (repo: string, index: number) => invoke<void>("git_stash_drop", { repo, index }),
  log: (repo: string, limit = 30) => invoke<CommitInfo[]>("git_log", { repo, limit }),
  branches: (repo: string) => invoke<BranchInfo[]>("git_branches", { repo }),
  createBranch: (repo: string, name: string, checkout = true) =>
    invoke<void>("git_create_branch", { repo, name, checkout }),
  switchBranch: (repo: string, name: string) => invoke<void>("git_switch_branch", { repo, name }),
};

export function relativeTime(seconds: number): string {
  const diff = Math.max(0, Date.now() / 1000 - seconds);
  if (diff < 60) return t("time.justNow");
  if (diff < 3600) return t("time.minutesAgo", { n: Math.floor(diff / 60) });
  if (diff < 86400) return t("time.hoursAgo", { n: Math.floor(diff / 3600) });
  return t("time.daysAgo", { count: Math.floor(diff / 86400) });
}

// Abgleich mit Remotes und Konfliktlösung (crates/devwerft-core/src/git/sync.rs)
export interface Remote {
  name: string;
  url: string;
  push_url: string | null;
}

export type Operation = "none" | "merge" | "rebase" | "cherry-pick" | "revert" | "other";

export interface SyncState {
  branch: string | null;
  upstream: string | null;
  remote: string | null;
  ahead: number;
  behind: number;
  operation: Operation;
  conflicts: string[];
  step: [number, number] | null;
  incoming: string | null;
  last_fetch: number | null;
}

export type PullMode = "merge" | "rebase";

/** Eine Stelle mit übrig gebliebenen Konfliktzeichen (ADR-0102). */
export interface Leftover {
  path: string;
  line: number;
  text: string;
}

export type SyncOutcome =
  | { outcome: "done"; summary: string }
  | { outcome: "up-to-date" }
  | { outcome: "conflicts"; files: string[] }
  | { outcome: "markers"; found: Leftover[] };

export type Segment =
  | { kind: "text"; text: string }
  | { kind: "conflict"; ours: string; base: string | null; theirs: string };

export interface ConflictFile {
  path: string;
  segments: Segment[];
  ours: string | null;
  theirs: string | null;
  base: string | null;
  binary: boolean;
}

export const sync = {
  state: (repo: string) => invoke<SyncState>("git_sync_state", { repo }),
  fetch: (repo: string, remote: string | null = null) => invoke<void>("git_fetch", { repo, remote }),
  pull: (repo: string, mode: PullMode) => invoke<SyncOutcome>("git_pull", { repo, mode }),
  push: (repo: string) => invoke<string>("git_push", { repo }),
  /** `accepted` sind Konfliktzeichen, die so sein sollen. `null` prüft nicht danach. */
  merge: (repo: string, target: string, accepted: Leftover[] | null) =>
    invoke<SyncOutcome>("git_merge", { repo, target, accepted }),
  rebase: (repo: string, onto: string) => invoke<SyncOutcome>("git_rebase", { repo, onto }),
  cherryPick: (repo: string, commit: string, accepted: Leftover[]) =>
    invoke<SyncOutcome>("git_cherry_pick", { repo, commit, accepted }),
  continue: (repo: string, accepted: Leftover[]) => invoke<SyncOutcome>("git_continue", { repo, accepted }),
  abort: (repo: string) => invoke<void>("git_abort", { repo }),
  conflictFile: (repo: string, path: string) => invoke<ConflictFile>("git_conflict_file", { repo, path }),
  resolve: (repo: string, path: string, content: string | null) =>
    invoke<void>("git_resolve_conflict", { repo, path, content }),
  resolveSide: (repo: string, path: string, theirs: boolean) =>
    invoke<void>("git_resolve_side", { repo, path, theirs }),
  conflictBrief: (repo: string) => invoke<string>("git_conflict_brief", { repo }),
  remotes: (repo: string) => invoke<Remote[]>("git_remotes", { repo }),
  addRemote: (repo: string, name: string, url: string) => invoke<void>("git_add_remote", { repo, name, url }),
  setRemoteUrl: (repo: string, name: string, url: string) =>
    invoke<void>("git_set_remote_url", { repo, name, url }),
  renameRemote: (repo: string, name: string, newName: string) =>
    invoke<void>("git_rename_remote", { repo, name, newName }),
  removeRemote: (repo: string, name: string) => invoke<void>("git_remove_remote", { repo, name }),
};

/**
 * Beschriftung der beiden Seiten. Beim Rebase ist „ours“ der Stand, auf den
 * aufgesetzt wird, und „theirs“ der eigene Commit.
 */
export function sideLabels(state: SyncState | null): { ours: string; theirs: string } {
  if (state?.operation === "rebase") {
    return { ours: t("conflict.newBase"), theirs: t("conflict.yourCommit") };
  }
  return { ours: t("conflict.yours"), theirs: t("conflict.incoming") };
}
