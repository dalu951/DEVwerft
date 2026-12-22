import { invoke } from "@tauri-apps/api/core";
import type { ChangeKind } from "#lib/git";
import { t } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/git/review.rs (ADR-0020)
export type ReviewSide = "open" | "accepted";
export type LineKind = "context" | "added" | "removed";

export interface ReviewLine {
  kind: LineKind;
  old_line: number | null;
  new_line: number | null;
  text: string;
}

export interface ReviewHunk {
  id: string;
  section: string;
  old_start: number;
  new_start: number;
  added: number;
  removed: number;
  lines: ReviewLine[];
}

export interface ReviewFile {
  path: string;
  change: ChangeKind;
  whole_file: boolean;
  binary: boolean;
  hunks: ReviewHunk[];
}

export interface RejectUndo {
  path: string;
  content: number[] | null;
}

export interface ReviewNote {
  id: string;
  path: string;
  hunk: string | null;
  line: number | null;
  excerpt: string;
  text: string;
  created: number;
}

export interface NewReviewNote {
  path: string;
  hunk: string | null;
  line: number | null;
  excerpt: string;
  text: string;
}

export const hunks = {
  list: (repo: string, side: ReviewSide) => invoke<ReviewFile[]>("hunks_list", { repo, side }),
  accept: (repo: string, file: string, hunk: string) => invoke<void>("hunks_accept", { repo, file, hunk }),
  reject: (repo: string, file: string, hunk: string) => invoke<RejectUndo>("hunks_reject", { repo, file, hunk }),
  unaccept: (repo: string, file: string, hunk: string) => invoke<void>("hunks_unaccept", { repo, file, hunk }),
  undoReject: (repo: string, undo: RejectUndo) => invoke<void>("hunks_undo_reject", { repo, undo }),
  notes: (repo: string) => invoke<ReviewNote[]>("hunks_notes", { repo }),
  addNote: (repo: string, note: NewReviewNote) => invoke<ReviewNote>("hunks_add_note", { repo, note }),
  removeNote: (repo: string, id: string) => invoke<void>("hunks_remove_note", { repo, id }),
  /** Rückmeldung für den Agenten; die Kommentare sind danach geleert. */
  takeFeedback: (repo: string) => invoke<string>("hunks_take_feedback", { repo }),
};

/** Zeile, auf die sich ein Kommentar bezieht: neue Nummer, sonst die alte. */
export function lineNumber(line: ReviewLine): number | null {
  return line.new_line ?? line.old_line;
}

export function countHunks(files: ReviewFile[]): number {
  return files.reduce((sum, f) => sum + f.hunks.length, 0);
}

export const changeLabel: Record<ChangeKind, string> = {
  get added() {
    return t("hunks.change.added");
  },
  get untracked() {
    return t("hunks.change.untracked");
  },
  get modified() {
    return t("hunks.change.modified");
  },
  get deleted() {
    return t("hunks.change.deleted");
  },
  get renamed() {
    return t("hunks.change.renamed");
  },
  get "type-change"() {
    return t("hunks.change.typeChange");
  },
};
