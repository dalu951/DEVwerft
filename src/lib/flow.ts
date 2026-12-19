// Spiegel der Rust-Typen aus crates/devwerft-core/src/flow
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Autonomy, HarnessKind } from "$lib/harness";
import type { SessionStatus, Tokens } from "$lib/history";

export type Phase = "prepare" | "plan" | "tests" | "implement" | "review" | "verify" | "deliver";
export type PhaseState = "running" | "done" | "failed" | "skipped";
export type CheckOutcome = "passed" | "failed" | "unavailable";

export interface FlowRequest {
  harness: HarnessKind;
  workdir: string;
  goal: string;
  autonomy: Autonomy;
  publish: boolean;
  /** ID einer Roadmap-Aufgabe; dann kommen Ziel und Branch aus der Roadmap. */
  task: string | null;
  /** Ergebnis der Forschung als Kontext für alle Schritte (ADR-0030). */
  research?: string | null;
}

/** Spiegel von devwerft_core::roadmap::NextTask */
export interface NextTask {
  id: string;
  title: string;
  description: string;
  acceptance: string[];
  estimate_hours: number;
  phase_id: string;
  phase_name: string;
  stage: string;
  resume: boolean;
  branch: string;
  brief: string;
}

export type FlowEvent =
  | { kind: "phase"; phase: Phase; state: PhaseState; detail: string }
  | { kind: "activity"; phase: Phase; tool: string; detail: string }
  | { kind: "retry"; phase: Phase; round: number; reason: string }
  | { kind: "check"; phase: Phase; name: string; outcome: CheckOutcome }
  | { kind: "plan"; text: string }
  | {
      kind: "finished";
      success: boolean;
      summary: string;
      branch: string | null;
      commit: string | null;
      pr_url: string | null;
    };

export const PHASES: { id: Phase; title: string; hint: string }[] = [
  { id: "prepare", title: "Vorbereiten", hint: "Eigener Branch, Prüfungen erkennen" },
  { id: "plan", title: "Planen", hint: "Code lesen, Plan ohne Änderungen" },
  { id: "tests", title: "Tests zuerst", hint: "Tests schreiben, die noch scheitern" },
  { id: "implement", title: "Umsetzen", hint: "Bis Tests, Lint und Typen grün sind" },
  { id: "review", title: "Review", hint: "Eigenen Diff prüfen und Befunde beheben" },
  { id: "verify", title: "Abschluss-Prüfung", hint: "Alle Prüfungen und Secret-Scan" },
  { id: "deliver", title: "Übergeben", hint: "Commit, Push und Pull Request" },
];

export interface PhaseView {
  state: PhaseState | "waiting";
  detail: string;
  round: number;
  activity: string | null;
  checks: { name: string; outcome: CheckOutcome }[];
}

export type FlowView = Record<Phase, PhaseView>;

export function emptyView(): FlowView {
  return Object.fromEntries(
    PHASES.map((p) => [p.id, { state: "waiting", detail: "", round: 1, activity: null, checks: [] }]),
  ) as unknown as FlowView;
}

/** Übernimmt ein Ereignis in die Ansicht. Rein, damit es testbar bleibt. */
export function applyEvent(view: FlowView, event: FlowEvent, toolLabel: (name: string) => string): void {
  switch (event.kind) {
    case "phase": {
      const phase = view[event.phase];
      phase.state = event.state;
      if (event.detail || event.state !== "running") phase.detail = event.detail;
      if (event.state !== "running") phase.activity = null;
      break;
    }
    case "activity": {
      const label = toolLabel(event.tool);
      view[event.phase].activity = event.detail ? `${label} ${event.detail}` : label;
      break;
    }
    case "retry":
      view[event.phase].round = event.round;
      view[event.phase].activity = event.reason;
      view[event.phase].checks = [];
      break;
    case "check": {
      const checks = view[event.phase].checks;
      const existing = checks.find((c) => c.name === event.name);
      if (existing) existing.outcome = event.outcome;
      else checks.push({ name: event.name, outcome: event.outcome });
      break;
    }
  }
}

// Verlauf des Ablaufs (ADR-0024), Spiegel von devwerft_core::history::flow

export interface FlowResult {
  success: boolean;
  summary: string;
  branch: string | null;
  commit: string | null;
  pr_url: string | null;
}

export interface FlowSummary {
  id: string;
  project: string;
  harness: HarnessKind;
  model: string | null;
  title: string;
  goal: string;
  task: string | null;
  autonomy: Autonomy;
  publish: boolean;
  started_at: number;
  updated_at: number;
  status: SessionStatus;
  result: FlowResult | null;
  cost_usd: number | null;
  tokens: Tokens | null;
}

export interface FlowRecord extends FlowSummary {
  events: FlowEvent[];
}

export const flowApi = {
  list: (project: string) => invoke<FlowSummary[]>("flow_history_list", { project }),
  get: (id: string) => invoke<FlowRecord>("flow_history_get", { id }),
  remove: (id: string) => invoke<void>("flow_history_delete", { id }),
  attach: (historyId: string, onEvent: Channel<FlowEvent>) =>
    invoke<{ record: FlowRecord; flow_id: number } | null>("flow_attach", { historyId, onEvent }),
};

export interface Replayed {
  view: FlowView;
  plan: string | null;
  result: FlowResult | null;
}

/**
 * Baut die Ansicht aus gespeicherten Meldungen neu auf. Ist der Ablauf
 * unterbrochen worden, gilt die laufende Phase als abgebrochen.
 */
export function replay(events: FlowEvent[], toolLabel: (name: string) => string, interrupted = false): Replayed {
  const view = emptyView();
  let plan: string | null = null;
  let result: FlowResult | null = null;
  for (const event of events) {
    if (event.kind === "plan") plan = event.text;
    else if (event.kind === "finished") {
      const { kind: _, ...rest } = event;
      result = rest;
    } else applyEvent(view, event, toolLabel);
  }
  if (interrupted && !result) {
    for (const p of PHASES) {
      const phase = view[p.id];
      if (phase.state === "running") {
        phase.state = "failed";
        phase.activity = null;
        phase.detail = "Unterbrochen, als DEVwerft beendet wurde.";
      }
    }
  }
  return { view, plan, result };
}
