import { Channel, invoke } from "@tauri-apps/api/core";
import type { ForgeKind, PullRequest } from "./forge";
import type { HarnessKind } from "./harness";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/review und src-tauri/src/commands/review.rs
export type Severity = "critical" | "high" | "medium" | "low";
export type Verdict = "approve" | "comment" | "request-changes";

export interface Finding {
  severity: Severity;
  file: string;
  line: number | null;
  message: string;
}

export interface Review {
  number: number;
  title: string;
  head_sha: string;
  harness: HarnessKind;
  verdict: Verdict;
  summary: string;
  findings: Finding[];
  reviewed_at: number;
  posted: boolean;
  truncated: boolean;
}

export interface ReviewSettings {
  auto: boolean;
  post_automatically: boolean;
  harness: HarnessKind;
  include_own: boolean;
}

export interface ReviewItem {
  pr: PullRequest;
  review: Review | null;
  watched: boolean;
  running: boolean;
}

export interface ReviewOverview {
  kind: ForgeKind;
  repo: string;
  settings: ReviewSettings;
  items: ReviewItem[];
}

export type ReviewEvent =
  | { kind: "activity"; tool: string; detail: string }
  | { kind: "finished"; review: Review }
  | { kind: "failed"; message: string };

export const severityLabel: Record<Severity, string> = {
  critical: "Kritisch",
  high: "Hoch",
  medium: "Mittel",
  low: "Hinweis",
};

export const verdictLabel: Record<Verdict, string> = {
  approve: "Sieht gut aus",
  comment: "Hinweise",
  "request-changes": "Nachbessern",
};

export const reviewApi = {
  overview: (repo: string) => invoke<ReviewOverview>("review_overview", { repo }),
  saveSettings: (repo: string, settings: ReviewSettings) =>
    invoke<void>("review_settings_save", { repo, settings }),
  harnesses: () => invoke<HarnessKind[]>("review_harnesses"),
  post: (repo: string, review: Review) => invoke<void>("review_post", { repo, review }),
  start: (repo: string, number: number, hooks: boolean, onEvent: (e: ReviewEvent) => void) => {
    const channel = new Channel<ReviewEvent>();
    channel.onmessage = onEvent;
    return invoke<void>("review_start", { repo, number, hooks, onEvent: channel });
  },
};
