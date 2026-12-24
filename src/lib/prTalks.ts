// Spiegel der Rust-Typen aus crates/devwerft-core/src/talks und
// src-tauri/src/commands/talks.rs (Gespräche in Pull Requests, ADR-0088).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { withBudget } from "#lib/budget.svelte";
import type { CheckOutcome } from "#lib/flow";
import type { Hidden } from "#lib/foreign";
import type { HarnessKind } from "#lib/harness";
import type { CiStatus } from "#lib/projects.svelte";

export interface TalkComment {
  id: string;
  author: string;
  mine: boolean;
  body: string;
  created_at: string;
}

export interface Talk {
  id: string;
  spot: { path: string; line: number | null; old: boolean } | null;
  resolved: boolean;
  can_resolve: boolean;
  outdated: boolean;
  comments: TalkComment[];
  url: string | null;
}

export interface TalkView extends Talk {
  open: boolean;
  chosen: boolean;
}

export interface Draft {
  talk: Talk;
  reply: string;
  done: boolean;
  sent: boolean;
}

export interface Round {
  number: number;
  branch: string;
  harness: HarnessKind;
  stage: "working" | "ready" | "failed";
  at: number;
  /** Nach einem Fehlschlag steht hier der Grund. */
  summary: string;
  drafts: Draft[];
  commit: string | null;
  pushed: boolean;
  files: string[];
  checks: { name: string; outcome: CheckOutcome }[];
  hidden: Hidden[];
}

export interface TalksOverview {
  talks: TalkView[];
  truncated: boolean;
  sha: string | null;
  ci: CiStatus | null;
  can_rerun: boolean;
  harness: HarnessKind;
  round: Round | null;
  running: boolean;
  at_once: number;
}

export interface Approval {
  talk: string;
  reply: string;
  resolve: boolean;
}

/** Eine Antwort, wie der Mensch sie gerade bearbeitet. */
export interface Reply {
  text: string;
  send: boolean;
  resolve: boolean;
}

export interface TalksProgress {
  repo: string;
  number: number;
  /** `null`: Der Durchgang ist zu Ende. */
  tool: string | null;
  detail: string;
}

export const prTalksApi = {
  load: (repo: string, number: number) => invoke<TalksOverview>("talks_load", { repo, number }),
  start: (repo: string, number: number, talks: string[], harness: HarnessKind, hooks: boolean) =>
    withBudget(repo, (overBudget) =>
      invoke<void>("talks_start", { repo, number, talks, harness, hooks, overBudget }),
    ),
  stop: (repo: string, number: number) => invoke<void>("talks_stop", { repo, number }),
  diff: (repo: string, number: number) => invoke<{ text: string; truncated: boolean }>("talks_diff", { repo, number }),
  send: (repo: string, number: number, approvals: Approval[]) =>
    invoke<string[]>("talks_send", { repo, number, approvals }),
  discard: (repo: string, number: number) => invoke<void>("talks_discard", { repo, number }),
  answer: (repo: string, number: number, approval: Approval) =>
    invoke<string | null>("talks_answer", { repo, number, approval }),
  canRerunCi: (repo: string) => invoke<boolean>("ci_can_rerun", { repo }),
  /** Startet neu, was zu diesem Commit fehlgeschlagen ist. */
  rerunCi: (repo: string, sha: string) => invoke<number>("ci_rerun", { repo, sha }),
};

export function onTalks(handler: (progress: TalksProgress) => void): Promise<UnlistenFn> {
  return listen<TalksProgress>("talks", (e) => handler(e.payload));
}

/** `src/suche.rs:12` */
export const place = (talk: Talk): string | null =>
  talk.spot && (talk.spot.line ? `${talk.spot.path}:${talk.spot.line}` : talk.spot.path);

/** Vorschlag für die Auswahl, höchstens so viele, wie in einen Durchgang passen. */
export const suggested = (overview: TalksOverview): string[] =>
  overview.talks
    .filter((t) => t.chosen)
    .slice(0, overview.at_once)
    .map((t) => t.id);

/** Ausgangspunkt für die Freigabe. Ohne Text gibt es nichts zu senden. */
export function replies(round: Round): Record<string, Reply> {
  return Object.fromEntries(
    round.drafts
      .filter((d) => !d.sent)
      .map((d) => [d.talk.id, { text: d.reply, send: !!d.reply.trim(), resolve: d.done && d.talk.can_resolve }]),
  );
}

/** Was nach „Freigeben und senden“ hinausgeht. */
export function approvals(replies: Record<string, Reply>): Approval[] {
  return Object.entries(replies)
    .filter(([, r]) => r.send && (r.text.trim() || r.resolve))
    .map(([talk, r]) => ({ talk, reply: r.text.trim(), resolve: r.resolve }));
}

/** Zugangsdaten in den Änderungen: Dann überträgt DEVwerft nichts. */
export const leaks = (round: Round): boolean =>
  !!round.commit && round.checks.some((c) => c.name === "Secret-Scan" && c.outcome === "failed");

export type DiffLine = { kind: "added" | "removed" | "hunk" | "file" | "same"; text: string };

/** Zeilen eines Diffs mit ihrer Bedeutung, ohne die Verwaltungszeilen von Git. */
export function diffLines(diff: string): DiffLine[] {
  const lines: DiffLine[] = [];
  let head = false;
  for (const text of diff.replace(/\n$/, "").split("\n")) {
    if (text.startsWith("diff --git ")) {
      head = true;
      lines.push({ kind: "file", text: text.replace(/^diff --git .* b\//, "") });
    } else if (text.startsWith("@@")) {
      head = false;
      lines.push({ kind: "hunk", text });
    } else if (!head && text) {
      const kind = text[0] === "+" ? "added" : text[0] === "-" ? "removed" : "same";
      lines.push({ kind, text });
    }
  }
  return lines;
}
