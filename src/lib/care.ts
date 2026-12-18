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

// Abhängigkeiten (crates/devwerft-core/src/care)
export type Ecosystem = "cargo" | "npm" | "pnpm" | "yarn" | "go" | "python" | "composer" | "bundler";
export type UpdateKind = "compatible" | "major";
export type ForgeFlavor = "git-hub" | "other";

export interface Outdated {
  name: string;
  current: string;
  target: string;
  kind: UpdateKind;
}

export interface ProjectReport {
  project: { ecosystem: Ecosystem; dir: string };
  supported: boolean;
  outdated: Outdated[];
  error: string | null;
}

export interface UpdateOutcome {
  branch: string;
  commit: string;
  files: string[];
}

export interface CiPreview {
  flavor: ForgeFlavor;
  file: { path: string; content: string };
  exists: boolean;
}

export const ecosystemLabel: Record<Ecosystem, string> = {
  cargo: "Rust (Cargo)",
  npm: "JavaScript (npm)",
  pnpm: "JavaScript (pnpm)",
  yarn: "JavaScript (Yarn)",
  go: "Go",
  python: "Python",
  composer: "PHP (Composer)",
  bundler: "Ruby (Bundler)",
};

export const deps = {
  check: (repo: string) => invoke<ProjectReport[]>("care_deps_check", { repo }),
  update: (repo: string) => invoke<UpdateOutcome>("care_deps_update", { repo }),
  ciPreview: (repo: string, flavor: ForgeFlavor | null) =>
    invoke<CiPreview>("care_ci_preview", { repo, flavor }),
  ciWrite: (repo: string, flavor: ForgeFlavor) => invoke<string>("care_ci_write", { repo, flavor }),
};
