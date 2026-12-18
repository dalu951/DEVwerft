import { invoke } from "@tauri-apps/api/core";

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
  if (diff < 60) return "gerade eben";
  if (diff < 3600) return `vor ${Math.floor(diff / 60)} Min.`;
  if (diff < 86400) return `vor ${Math.floor(diff / 3600)} Std.`;
  return `vor ${Math.floor(diff / 86400)} Tagen`;
}
