import { Channel, invoke } from "@tauri-apps/api/core";
import { withBudget } from "#lib/budget.svelte";
import type { HarnessKind } from "#lib/harness";
import { i18n } from "#lib/i18n/index.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/evals
export type TaskId = "plan" | "tdd-red" | "tdd-green" | "build-fix" | "review" | "security" | "rename" | "handoff";

export interface RubricScores {
  correctness: number;
  completeness: number;
  quality: number;
  security: number;
  efficiency: number;
}

export interface RubricAverages {
  correctness: number;
  completeness: number;
  quality: number;
  security: number;
  efficiency: number;
}

export interface TaskInfo {
  id: TaskId;
  title: string;
  description: string;
  read_only: boolean;
}

export interface Contender {
  harness: HarnessKind;
  /** Modell-Profil, `null`: eigene Anmeldung des Agenten. */
  profile: string | null;
  label: string;
}

export interface EvalPlan {
  contenders: Contender[];
  tasks: TaskId[];
  attempts: number;
}

export interface RunResult {
  contender: number;
  task: TaskId;
  attempt: number;
  passed: boolean;
  problems: string[];
  duration_ms: number;
  cost_usd: number | null;
  steps: number;
  failed_steps: number;
  rubric?: RubricScores | null;
}

export interface TaskScore {
  task: TaskId;
  passed: number;
  runs: number;
  pass_at_k: boolean;
  pass_all: boolean;
}

export interface ContenderSummary {
  contender: number;
  passed: number;
  runs: number;
  score: number;
  tasks: TaskScore[];
  avg_duration_ms: number;
  cost_usd: number | null;
  avg_rubric?: RubricAverages | null;
}

export interface EvalReport {
  id: string;
  created_at: string;
  attempts: number;
  contenders: Contender[];
  tasks: TaskId[];
  results: RunResult[];
  cancelled: boolean;
  summary: ContenderSummary[];
}

export interface ReportInfo {
  id: string;
  created_at: string;
  attempts: number;
  tasks: number;
  contenders: string[];
  scores: number[];
  cancelled: boolean;
}

export type EvalEvent =
  | { kind: "run-started"; contender: number; task: TaskId; attempt: number; index: number; total: number }
  | { kind: "activity"; detail: string }
  | { kind: "run-finished"; result: RunResult }
  | { kind: "done"; report: EvalReport }
  | { kind: "failed"; message: string };

export const evals = {
  tasks: () => invoke<TaskInfo[]>("evals_tasks"),
  history: () => invoke<ReportInfo[]>("evals_history"),
  load: (id: string) => invoke<EvalReport>("evals_load", { id }),
  remove: (id: string) => invoke<void>("evals_remove", { id }),
  exportMarkdown: (id: string) => invoke<string>("evals_export_markdown", { id }),
  saveMarkdown: (id: string, path: string) => invoke<void>("evals_save_markdown", { id, path }),
  running: () => invoke<boolean>("evals_running"),
  stop: () => invoke<void>("evals_stop"),
  start(plan: EvalPlan, onEvent: (e: EvalEvent) => void): Promise<string> {
    const channel = new Channel<EvalEvent>();
    channel.onmessage = onEvent;
    return withBudget(null, (overBudget) => invoke<string>("evals_start", { plan, onEvent: channel, overBudget }));
  },
};

/** Ergebnis einer Aufgabe für eine Tabellenzelle, z. B. „2/3“. */
export function cellTone(score: TaskScore | undefined): "healthy" | "needs-setup" | "errors" | "pending" {
  if (!score || score.runs === 0) return "pending";
  if (score.pass_all) return "healthy";
  return score.pass_at_k ? "needs-setup" : "errors";
}

export function percent(score: number): string {
  return `${Math.round(score * 100)} %`;
}

export function formatDuration(ms: number): string {
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s} s`;
  const m = Math.floor(s / 60);
  return `${m} min ${String(s % 60).padStart(2, "0")} s`;
}

export function formatCost(usd: number | null): string {
  if (usd === null) return "–";
  return usd.toLocaleString(i18n.locale, { style: "currency", currency: "USD" });
}

export function formatDate(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(i18n.locale, { dateStyle: "medium", timeStyle: "short" });
}

/** Bester Teilnehmer nach Anteil bestandener Durchgänge, bei Gleichstand der schnellere. */
export function leader(summary: ContenderSummary[]): number | null {
  const ranked = summary
    .filter((s) => s.runs > 0)
    .sort((a, b) => b.score - a.score || a.avg_duration_ms - b.avg_duration_ms);
  if (!ranked.length || ranked[0].score === 0) return null;
  if (ranked.length > 1 && ranked[1].score === ranked[0].score && ranked[1].avg_duration_ms === ranked[0].avg_duration_ms) {
    return null;
  }
  return ranked[0].contender;
}
