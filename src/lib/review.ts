import { formatCost, formatTokens } from "#lib/history";
import { labels, said, t } from "#lib/i18n/index.svelte";
import { harnessLabels } from "#lib/models";
import { Channel, invoke } from "#lib/tauri";
import { withBudget } from "#lib/budget.svelte";
import type { Hidden } from "./foreign";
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
  /** Nur gesetzt, wenn zwei Agenten geprüft haben. */
  found_by: HarnessKind | null;
  opinion: Opinion | null;
}

/** Was der andere Agent zu einem Befund sagt (ADR-0087). */
export interface Opinion {
  by: HarnessKind;
  stance: "agree" | "disagree" | "unsure";
  reason: string;
}

export type SkipReason = "generated" | "binary" | "too-large" | "long-lines" | "interrupted";

export interface Skipped {
  file: string;
  reason: SkipReason;
}

export interface Reviewer {
  harness: HarnessKind;
  verdict: Verdict | null;
  missed: string[];
  error: string | null;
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
  hidden: Hidden[];
  files: string[];
  skipped: Skipped[];
  parts: number;
  reviewers: Reviewer[];
}

export interface ReviewSettings {
  auto: boolean;
  post_automatically: boolean;
  harness: HarnessKind;
  second: HarnessKind | null;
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

/** Was eine Prüfung umfasst und ungefähr kostet, bevor sie beginnt. */
export interface ReviewPreview {
  parts: number;
  files: string[];
  skipped: Skipped[];
  reviewers: HarnessKind[];
  estimate: { runs: number; tokens: number; cost_usd: number | null };
}

export type ReviewProgress =
  | { step: "part"; harness: HarnessKind; part: number; of: number }
  | { step: "merge" | "compare"; harness: HarnessKind }
  | { step: "tool"; tool: string; detail: string };

export type ReviewEvent =
  | ({ kind: "progress" } & ReviewProgress)
  | { kind: "finished"; review: Review }
  | { kind: "stopped" }
  | { kind: "failed"; message: string };

export const severityLabel = labels<Severity>("review.severity");

export const skipLabel = labels<SkipReason>("review.skip");

export const verdictLabel = labels<Verdict>("review.verdict");

const name = (kind: HarnessKind) => harnessLabels.find((h) => h.kind === kind)?.label ?? kind;

/** Zum Beispiel „Codex prüft Teil 2 von 5“. Werkzeuge stehen nicht hier. */
export function stepText(progress: Exclude<ReviewProgress, { step: "tool" }>): string {
  const agent = name(progress.harness);
  if (progress.step === "part") {
    return progress.of > 1
      ? t("review.step.part", { agent, part: progress.part, of: progress.of })
      : t("review.step.whole", { agent });
  }
  return t(`review.step.${progress.step}`, { agent });
}

/** Erst fragen, wenn mehr als eine Portion ansteht: Dann kostet es spürbar mehr. */
export const asksFirst = (preview: ReviewPreview) => preview.parts > 1;

/** Die geschätzten Kosten in einem Satz. */
export function estimateText({ estimate }: ReviewPreview): string {
  const values = { runs: estimate.runs, tokens: formatTokens(estimate.tokens) };
  return estimate.cost_usd === null
    ? t("review.ask.costUnknown", values)
    : t("review.ask.cost", { ...values, cost: formatCost(estimate.cost_usd) });
}

/** Was der andere Agent zu einem Befund sagt, leer bei nur einem Agenten. */
export function opinionText({ found_by, opinion }: Finding): string {
  if (!found_by) return "";
  if (!opinion) return t("review.opinion.none", { agent: name(found_by) });
  const values = { agent: name(found_by), other: name(opinion.by), reason: opinion.reason };
  return t(`review.opinion.${opinion.stance}`, values).trim();
}

/** Wie einer von zwei Agenten geurteilt hat. */
export function reviewerText(reviewer: Reviewer): string {
  const agent = name(reviewer.harness);
  const verdict = reviewer.verdict;
  if (!verdict) return t("review.by.nothing", { agent, error: said(reviewer.error ?? "") }).trim();
  const values = { agent, verdict: verdictLabel[verdict], count: reviewer.missed.length };
  return t(reviewer.missed.length ? "review.by.partly" : "review.by.all", values);
}

export const reviewApi = {
  preview: (repo: string, number: number) =>
    invoke<ReviewPreview>("review_preview", { repo, number }),
  stop: (repo: string, number: number) => invoke<void>("review_stop", { repo, number }),
  overview: (repo: string) => invoke<ReviewOverview>("review_overview", { repo }),
  saveSettings: (repo: string, settings: ReviewSettings) =>
    invoke<void>("review_settings_save", { repo, settings }),
  harnesses: () => invoke<HarnessKind[]>("review_harnesses"),
  post: (repo: string, review: Review) => invoke<void>("review_post", { repo, review }),
  start: (repo: string, number: number, hooks: boolean, onEvent: (e: ReviewEvent) => void) => {
    const channel = new Channel<ReviewEvent>();
    channel.onmessage = onEvent;
    return withBudget(repo, (overBudget) =>
      invoke<void>("review_start", { repo, number, hooks, onEvent: channel, overBudget }),
    );
  },
};
