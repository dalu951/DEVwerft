import type { ChangeKind } from "#lib/git";
import type { ReviewHunk } from "#lib/hunks";
import type { CiState, CiStatus } from "#lib/projects.svelte";

// Änderungen, Pull Requests und CI am Handy (ADR-0078). Spiegel der Rust-Typen
// aus crates/devwerft-core/src/git/afar.rs und src-tauri/src/commands/remote.rs.

export interface ChangedFile {
  key: string;
  path: string;
  change: ChangeKind;
  accepted: boolean;
  added: number;
  removed: number;
  binary: boolean;
  /** Enthält wahrscheinlich Zugangsdaten. */
  withheld: boolean;
}

export interface ChangeList {
  files: ChangedFile[];
  total: number;
}

export interface ChangeDetail {
  file: ChangedFile;
  hunks: ReviewHunk[];
  cut: boolean;
}

export interface Checks {
  branch: string | null;
  ci: CiStatus | null;
  failures: { name: string; excerpt: string | null }[];
  hold: string | null;
  fixing: boolean;
  pulls: {
    number: number;
    title: string;
    author: string;
    head: string;
    base: string;
    draft: boolean;
    ci: CiState | null;
  }[];
  total: number;
  problem: string | null;
}
