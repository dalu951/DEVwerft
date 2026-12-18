import { invoke } from "@tauri-apps/api/core";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/git/types.rs und src-tauri/src/commands/care.rs
export type CleanupReason = "merged" | "gone" | "stale";

export interface BranchCleanup {
  name: string;
  reason: CleanupReason;
  unique_commits: number;
  last_commit: number;
  summary: string;
}

export interface BranchReport {
  base: string;
  candidates: BranchCleanup[];
}

export interface DeletedBranch {
  name: string;
  tip: string;
  upstream: [string, string] | null;
}

export const reasonLabel: Record<CleanupReason, string> = {
  merged: "zusammengeführt",
  gone: "auf dem Server gelöscht",
  stale: "liegt lange still",
};

export const care = {
  branches: (repo: string, base: string | null, staleDays = 90) =>
    invoke<BranchReport>("care_branches", { repo, base, staleDays }),
  deleteBranches: (repo: string, names: string[], base: string, allowUnmerged: boolean) =>
    invoke<DeletedBranch[]>("care_delete_branches", { repo, names, base, allowUnmerged }),
  restoreBranches: (repo: string, branches: DeletedBranch[]) =>
    invoke<void>("care_restore_branches", { repo, branches }),
};
