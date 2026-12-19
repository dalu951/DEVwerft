import { Channel, invoke } from "@tauri-apps/api/core";
import type { HarnessKind, SessionEvent } from "$lib/harness";

// Spiegel der Rust-Typen aus crates/devwerft-core/src/history (ADR-0018)

export interface Tokens {
  input: number;
  output: number;
}

export type Entry =
  | { type: "task"; text: string }
  | { type: "text"; text: string }
  | { type: "tool"; name: string; detail: string; failed: boolean }
  | { type: "notice"; text: string }
  /** Freigabe oder Frage des Agenten mit Antwort (ADR-0026). */
  | { type: "request"; event: SessionEvent; answered: string | null }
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
}

export interface SessionRecord extends Omit<SessionSummary, "turns" | "can_resume"> {
  resume_id: string | null;
  entries: Entry[];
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

export interface UsageSummary {
  total: UsageTotals;
  by_model: UsageGroup[];
  by_project: UsageGroup[];
}

export const historyApi = {
  list: (project: string) => invoke<SessionSummary[]>("history_list", { project }),
  get: (id: string) => invoke<SessionRecord>("history_get", { id }),
  remove: (id: string) => invoke<void>("history_delete", { id }),
  attach: (historyId: string, onEvent: Channel<SessionEvent>) =>
    invoke<{ record: SessionRecord; process_id: number } | null>("session_attach", { historyId, onEvent }),
  usage: (since: number | null, project: string | null = null) =>
    invoke<UsageSummary>("usage_summary", { since, project }),
};

/** Neue Verlaufs-ID: nur Buchstaben, Ziffern und Bindestriche. */
export function newHistoryId(): string {
  return globalThis.crypto?.randomUUID?.() ?? `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

export const statusLabel: Record<SessionStatus, string> = {
  running: "Läuft",
  done: "Fertig",
  failed: "Abgebrochen",
  interrupted: "Unterbrochen",
};

export const statusClass: Record<SessionStatus, string> = {
  running: "ui-ok",
  done: "",
  failed: "ui-err",
  interrupted: "ui-warn",
};

const numberFormat = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 1 });

/** Tokens kurz und lesbar: 950, 12,4 Tsd., 3,1 Mio. */
export function formatTokens(n: number): string {
  if (n < 1_000) return String(n);
  if (n < 1_000_000) return `${numberFormat.format(n / 1_000)} Tsd.`;
  return `${numberFormat.format(n / 1_000_000)} Mio.`;
}

const usd = new Intl.NumberFormat("de-DE", { style: "currency", currency: "USD", minimumFractionDigits: 2 });

export function formatCost(value: number): string {
  return usd.format(value);
}

/** Kosten und Tokens in einer Zeile, z. B. „0,42 $ · 12,4 Tsd. Tokens“. */
export function spentLine(cost: number | null, tokens: Tokens | null): string {
  const parts: string[] = [];
  if (cost !== null && cost > 0) parts.push(formatCost(cost));
  if (tokens && tokens.input + tokens.output > 0) parts.push(`${formatTokens(tokens.input + tokens.output)} Tokens`);
  return parts.join(" · ");
}

/** Zeitraum für die Verbrauchsübersicht als Unix-Sekunden, `null`: alles. */
export type Period = "week" | "month" | "all";

export function periodStart(period: Period, now = new Date()): number | null {
  if (period === "all") return null;
  if (period === "week") return Math.floor(now.getTime() / 1000) - 7 * 86_400;
  return Math.floor(new Date(now.getFullYear(), now.getMonth(), 1).getTime() / 1000);
}

/** Datum für den Verlauf: heute nur die Uhrzeit, sonst Tag und Uhrzeit. */
export function when(seconds: number, now = new Date()): string {
  const date = new Date(seconds * 1000);
  const time = date.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" });
  if (date.toDateString() === now.toDateString()) return `Heute, ${time}`;
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (date.toDateString() === yesterday.toDateString()) return `Gestern, ${time}`;
  return `${date.toLocaleDateString("de-DE", { day: "numeric", month: "short" })}, ${time}`;
}
