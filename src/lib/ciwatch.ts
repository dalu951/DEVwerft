// Spiegel der Rust-Typen aus crates/devwerft-core/src/ciwatch und
// src-tauri/src/commands/ciwatch.rs (CI-Wächter, ADR-0025).
import { invoke } from "#lib/tauri";
import { withBudget } from "#lib/budget.svelte";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Hidden } from "#lib/foreign";
import type { HarnessKind } from "#lib/harness";
import { t } from "#lib/i18n/index.svelte";
import type { CiState, CiStatus } from "#lib/projects.svelte";

export interface CiCheck {
  name: string;
  state: CiState;
  url: string | null;
  log: string | null;
}

export interface FailedCheck {
  name: string;
  url: string | null;
  excerpt: string | null;
  hidden: Hidden[];
}

export type FixTarget =
  | { kind: "same-branch"; branch: string }
  | { kind: "new-branch"; branch: string; base: string };

export type RepairStep = "branch" | "fix" | "verify" | "commit" | "push";
export type StepState = "running" | "done" | "failed" | "skipped";

export interface RepairOutcome {
  success: boolean;
  summary: string;
  branch: string | null;
  commit: string | null;
  pr_url: string | null;
}

export type RepairEvent =
  | { kind: "step"; step: RepairStep; state: StepState; detail: string }
  | { kind: "activity"; tool: string; detail: string }
  | ({ kind: "finished" } & RepairOutcome);

export interface FixView {
  id: number;
  running: boolean;
  manual: boolean;
  target: FixTarget;
  started: number;
  events: RepairEvent[];
  outcome: RepairOutcome | null;
}

/** Ein Test oder eine Prüfung, die ohne Änderung am Code mal rot und mal grün war. */
export interface Shaky {
  name: string;
  check: string;
  times: number;
  last: number;
  excerpt: string | null;
}

export interface CiReport {
  path: string;
  branch: string | null;
  sha: string | null;
  status: CiStatus | null;
  checks: CiCheck[];
  failures: FailedCheck[];
  hold: string | null;
  /** Rote Prüfungen laufen noch einmal oder warten darauf (ADR-0123). */
  undecided: boolean;
  shaky: Shaky[];
  fix: FixView | null;
  problem: string | null;
  checked_at: number;
}

export interface WatchSettings {
  auto_fix: boolean;
  harness: HarnessKind;
  interval_secs: number;
}

export interface WatchOverview {
  settings: WatchSettings;
  reports: CiReport[];
}

export const ciWatchApi = {
  overview: () => invoke<WatchOverview>("ci_watch_overview"),
  saveSettings: (settings: WatchSettings) => invoke<WatchSettings>("ci_watch_settings_save", { settings }),
  check: (path: string) => invoke<CiReport>("ci_watch_check", { path }),
  fix: (path: string) => withBudget(path, (overBudget) => invoke<CiReport>("ci_fix_start", { path, overBudget })),
  stop: (path: string) => invoke("ci_fix_stop", { path }),
  steady: (path: string, name: string) =>
    withBudget(path, (overBudget) => invoke<CiReport>("ci_steady_start", { path, name, overBudget })),
  dismissShaky: (path: string, name: string) => invoke("ci_steady_dismiss", { path, name }),
  dismiss: (path: string) => invoke("ci_fix_dismiss", { path }),
};

/** Neuer Stand eines Projekts. */
export function onReport(handler: (report: CiReport) => void): Promise<UnlistenFn> {
  return listen<CiReport>("ci-watch", (e) => handler(e.payload));
}

/** Fortschritt einer Reparatur. */
export function onFixEvent(
  handler: (e: { path: string; id: number; event: RepairEvent }) => void,
): Promise<UnlistenFn> {
  return listen<{ path: string; id: number; event: RepairEvent }>("ci-fix", (e) => handler(e.payload));
}

/** Name eines Schritts in der Sprache der Oberfläche. */
export const stepLabel = (step: RepairStep) => t(`ciwatch.step.${step}`);

export const STEPS: RepairStep[] = ["branch", "fix", "verify", "commit", "push"];

/** Ab so vielen Malen schlägt DEVwerft eine Reparatur vor, wie `SUGGEST_AFTER` im Kern. */
const SUGGEST_AFTER = 3;

/** Wackelige Tests: für diese ist eine Reparatur dran, die übrigen sind nur gemerkt. */
export function sortShaky(shaky: Shaky[]): { suggested: Shaky[]; noted: Shaky[] } {
  return {
    suggested: shaky.filter((s) => s.times >= SUGGEST_AFTER),
    noted: shaky.filter((s) => s.times < SUGGEST_AFTER),
  };
}

/** Letzter Stand je Schritt aus den Ereignissen. */
export function stepStates(events: RepairEvent[]): Partial<Record<RepairStep, { state: StepState; detail: string }>> {
  const out: Partial<Record<RepairStep, { state: StepState; detail: string }>> = {};
  for (const e of events) {
    if (e.kind === "step") out[e.step] = { state: e.state, detail: e.detail || out[e.step]?.detail || "" };
  }
  return out;
}

/** Letzter Arbeitsschritt des Agenten, z. B. „Bearbeitet src/lib.rs“. */
export function lastActivity(events: RepairEvent[]): { tool: string; detail: string } | null {
  for (let i = events.length - 1; i >= 0; i--) {
    const e = events[i];
    if (e.kind === "activity") return e;
    if (e.kind === "finished") return null;
  }
  return null;
}
