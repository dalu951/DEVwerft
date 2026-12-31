import { formatNumber, i18n, labels, t } from "#lib/i18n/index.svelte";
import { Channel, invoke } from "#lib/tauri";
import type { HarnessKind, SessionEvent } from "#lib/harness";
import type { Queued, SessionUpdate } from "#lib/queue.svelte";
import type { Limit } from "#lib/resume.svelte";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/history (ADR-0018)

export interface Tokens {
  input: number;
  output: number;
}

export type Entry =
  /** `checkpoint`: Stand der Dateien davor (ADR-0075). */
  | { type: "task"; text: string; files?: string[]; checkpoint?: string | null }
  | { type: "text"; text: string }
  | { type: "tool"; name: string; detail: string; failed: boolean }
  | { type: "notice"; text: string }
  /** Freigabe oder Frage des Agenten mit Antwort (ADR-0026). */
  | { type: "request"; event: SessionEvent; answered: string | null }
  /** Der Mensch hat die Dateien zurückgesetzt. `checkpoint`: der Stand von eben. */
  | { type: "reset"; task: string | null; to: string; checkpoint: string }
  | { type: "result"; success: boolean; summary: string; cost: number | null; tokens: Tokens | null };

export type SessionStatus = "running" | "done" | "failed" | "interrupted";

export interface SessionSummary {
  id: string;
  project: string;
  harness: HarnessKind;
  model: string | null;
  title: string;
  started_at: number;
  updated_at: number;
  status: SessionStatus;
  cost_usd: number | null;
  tokens: Tokens | null;
  turns: number;
  can_resume: boolean;
  /** Die Sitzung steht an einer Nutzungsgrenze (ADR-0079). */
  limit?: Limit | null;
}

export interface SessionRecord extends Omit<SessionSummary, "turns" | "can_resume"> {
  resume_id: string | null;
  /** Ordner mit den Anhängen der Sitzung (ADR-0065). */
  attachments?: string | null;
  entries: Entry[];
  /** Nachrichten, die noch auf den Agenten warten (ADR-0070). */
  queue?: Queued[];
}

export interface UsageTotals {
  runs: number;
  cost_usd: number;
  priced_runs: number;
  input_tokens: number;
  output_tokens: number;
}

export interface UsageGroup {
  key: string | null;
  harness: HarnessKind | null;
  totals: UsageTotals;
}

export interface DailyUsage {
  date: string;
  totals: UsageTotals;
}

export interface UsageSummary {
  total: UsageTotals;
  by_model: UsageGroup[];
  by_project: UsageGroup[];
  by_kind?: UsageGroup[];
  daily?: DailyUsage[];
}

export interface BudgetConfig {
  monthly_usd: number | null;
  warn_percent: number;
  per_project_usd: Record<string, number>;
  /** Ein- und Ausgabe zusammen, für Abos und lokale Modelle (ADR-0049). */
  monthly_tokens: number | null;
  per_project_tokens: Record<string, number>;
}

export type BudgetLevel = "ok" | "warn" | "exceeded";

export interface BudgetStatus {
  spent_usd: number;
  limit_usd: number;
  percent: number;
  level: BudgetLevel;
}

/** Bewertet Dollar oder Tokens gegen eine Grenze. */
export function evaluateBudget(spentUsd: number, limitUsd: number | null, warnPercent: number): BudgetStatus | null {
  if (limitUsd === null || !Number.isFinite(limitUsd) || limitUsd <= 0 || !Number.isFinite(spentUsd)) return null;
  const spent = Math.max(0, spentUsd);
  const percent = (spent / limitUsd) * 100;
  const warn = Math.min(100, Math.max(1, warnPercent || 80));
  const level: BudgetLevel = percent >= 100 ? "exceeded" : percent >= warn ? "warn" : "ok";
  return { spent_usd: spent, limit_usd: limitUsd, percent, level };
}

export const historyApi = {
  list: (project: string) => invoke<SessionSummary[]>("history_list", { project }),
  get: (id: string) => invoke<SessionRecord>("history_get", { id }),
  /** Legt die Sitzung in den Papierkorb (ADR-0066). */
  remove: (id: string) => invoke<void>("archive_discard", { item: { kind: "session", id } }),
  attach: (historyId: string, onEvent: Channel<SessionUpdate>) =>
    invoke<{ record: SessionRecord; process_id: number } | null>("session_attach", { historyId, onEvent }),
  usage: (since: number | null, project: string | null = null, until: number | null = null) =>
    invoke<UsageSummary>("usage_summary", { since, until, project }),
  budgetGet: () => invoke<BudgetConfig>("usage_budget_get"),
  budgetSave: (config: BudgetConfig) => invoke<void>("usage_budget_save", { config }),
  exportCsv: (since: number | null, project: string | null = null, until: number | null = null) =>
    invoke<string>("usage_export_csv", { since, until, project }),
};

/** Neue Verlaufs-ID: nur Buchstaben, Ziffern und Bindestriche. */
export function newHistoryId(): string {
  return globalThis.crypto?.randomUUID?.() ?? `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

export const statusLabel = labels<SessionStatus>("history.status");

export const statusClass: Record<SessionStatus, string> = {
  running: "ui-ok",
  done: "",
  failed: "ui-err",
  interrupted: "ui-warn",
};


/** Tokens kurz und lesbar: 950, 12,4 Tsd., 3,1 Mio. */
export function formatTokens(n: number): string {
  if (n < 1_000) return String(n);
  const one = { maximumFractionDigits: 1 };
  if (n < 1_000_000) return t("models.thousand", { n: formatNumber(n / 1_000, one) });
  return t("models.million", { n: formatNumber(n / 1_000_000, one) });
}

export function formatCost(value: number): string {
  return formatNumber(value, { style: "currency", currency: "USD", minimumFractionDigits: 2 });
}

/** Kosten und Tokens in einer Zeile, z. B. „0,42 $ · 12,4 Tsd. Tokens“. */
export function spentLine(cost: number | null, tokens: Tokens | null): string {
  const parts: string[] = [];
  if (cost !== null && cost > 0) parts.push(formatCost(cost));
  if (tokens && tokens.input + tokens.output > 0) parts.push(t("history.tokens", { n: formatTokens(tokens.input + tokens.output) }));
  return parts.join(" · ");
}

/** Zeitraum für die Verbrauchsübersicht als Unix-Sekunden, `null`: alles. */
export type Period = "week" | "last-week" | "month" | "all";

export function periodStart(period: Period, now = new Date()): number | null {
  if (period === "all") return null;
  if (period === "last-week") return monday(now, -1);
  if (period === "week") return Math.floor(now.getTime() / 1000) - 7 * 86_400;
  return Math.floor(new Date(now.getFullYear(), now.getMonth(), 1).getTime() / 1000);
}

/** Ende des Zeitraums, das nicht mehr dazugehört. `null`: bis jetzt. */
export const periodEnd = (period: Period, now = new Date()): number | null => (period === "last-week" ? monday(now, 0) : null);

/** Montag dieser Woche um Mitternacht, um `weeks` Wochen verschoben. Gleiche Regel wie `Span` im Kern. */
function monday(now: Date, weeks: number): number {
  const day = now.getDate() - ((now.getDay() + 6) % 7) + weeks * 7;
  return Math.floor(new Date(now.getFullYear(), now.getMonth(), day).getTime() / 1000);
}

/** Datum für den Verlauf: heute nur die Uhrzeit, sonst Tag und Uhrzeit. */
export function when(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000);
  const time = date.toLocaleTimeString(i18n.locale, { hour: "2-digit", minute: "2-digit" });
  if (date.toDateString() === now.toDateString()) return t("history.today", { time });
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (date.toDateString() === yesterday.toDateString()) return t("history.yesterday", { time });
  return `${date.toLocaleDateString(i18n.locale, { day: "numeric", month: "short" })}, ${time}`;
}
