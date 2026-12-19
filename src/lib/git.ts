import { invoke } from "@tauri-apps/api/core";
import { t } from "$lib/i18n/index.svelte";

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

export const kindLabel: Record<ChangeKind, string> = {
  added: "neu",
  modified: "geändert",
  deleted: "gelöscht",
  renamed: "umbenannt",
  "type-change": "Typ geändert",
  untracked: "neu",
};

export const git = {
  open: (repo: string) => invoke<RepoInfo>("git_open", { repo }),
  status: (repo: string) => invoke<FileChange[]>("git_status", { repo }),
  diff: (repo: string, file: string, staged: boolean) =>
    invoke<string>("git_diff", { repo, file, staged }),
  stage: (repo: string, files: string[]) => invoke<void>("git_stage", { repo, files }),
  unstage: (repo: string, files: string[]) => invoke<void>("git_unstage", { repo, files }),
  commit: (repo: string, message: string) => invoke<string>("git_commit", { repo, message }),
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

export type SyncOutcome =
  | { outcome: "done"; summary: string }
  | { outcome: "up-to-date" }
  | { outcome: "conflicts"; files: string[] };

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
  merge: (repo: string, target: string) => invoke<SyncOutcome>("git_merge", { repo, target }),
  rebase: (repo: string, onto: string) => invoke<SyncOutcome>("git_rebase", { repo, onto }),
  continue: (repo: string) => invoke<SyncOutcome>("git_continue", { repo }),
  abort: (repo: string) => invoke<void>("git_abort", { repo }),
  conflictFile: (repo: string, path: string) => invoke<ConflictFile>("git_conflict_file", { repo, path }),
  resolve: (repo: string, path: string, content: string | null) =>
    invoke<void>("git_resolve_conflict", { repo, path, content }),
  resolveSide: (repo: string, path: string, theirs: boolean) =>
    invoke<void>("git_resolve_side", { repo, path, theirs }),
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
    return { ours: "Neue Basis", theirs: "Dein Commit" };
  }
  return { ours: "Deine Fassung", theirs: "Eingehend" };
}
