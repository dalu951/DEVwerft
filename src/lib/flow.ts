import { mergeHidden, type Hidden } from "#lib/foreign";
import { t } from "#lib/i18n/index.svelte";
// Spiegel der Rust-Typen aus crates/devwerft-core/src/flow
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Selection } from "#lib/attachments.svelte";
import type { Autonomy, HarnessKind } from "#lib/harness";
import type { SessionStatus, Tokens } from "#lib/history";
import type { Alarm, ProofState } from "#lib/proof.svelte";
import type { Limit } from "#lib/resume.svelte";

export type Phase = "prepare" | "plan" | "tests" | "implement" | "review" | "verify" | "deliver";
export type PhaseState = "running" | "done" | "failed" | "skipped";
export type CheckOutcome = "passed" | "failed" | "unavailable" | "timed-out";

export interface LinkedIssue {
  number: number;
  title: string;
  url: string;
  labels: string[];
  /** Beschreibung vom Dienst. In Aufträge kommt sie nur bereinigt (ADR-0046). */
  body?: string;
}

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
  /** Verknüpftes Issue (ADR-0032). */
  issue: LinkedIssue | null;
  /** Bilder und Dateien zum Ziel (ADR-0065). */
  attachments?: Selection | null;
  /** Am Ende kleine Fehler in eine Kopie einbauen (ADR-0083). */
  prove?: boolean;
}

/** Branch-Vorschau für ein verknüpftes Issue (wie im Rust-Kern). */
export function issueLabel(issue: LinkedIssue): string {
  return `#${issue.number}: ${issue.title}`;
}

/**
 * Das Ziel für Forschung und Ablauf: nur Worte des Nutzers. Der Titel eines
 * Issues ist fremder Text und geht allein über `issue` (ADR-0046).
 */
export function ownGoal(goal: string, issue: LinkedIssue | null, task: string | null = null): string {
  return task || issue ? "" : goal;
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
  | { kind: "hidden"; items: Hidden[] }
  /** Verlorene Tests (ADR-0083). Ersetzt die vorige Liste. */
  | { kind: "alarms"; items: Alarm[] }
  | { kind: "proof"; state: ProofState }
  /** Nutzungsgrenze, direkt vor dem Ende (ADR-0079). */
  | { kind: "limit"; until: number | null }
  /** Ein unterbrochener Ablauf geht mit diesem Schritt weiter. */
  | { kind: "resumed"; phase: Phase }
  | {
      kind: "finished";
      success: boolean;
      summary: string;
      branch: string | null;
      commit: string | null;
      pr_url: string | null;
    };

export const PHASES: { id: Phase; readonly title: string; readonly hint: string }[] = (
  ["prepare", "plan", "tests", "implement", "review", "verify", "deliver"] as const
).map((id) => ({
  id,
  get title() {
    return t(`phase.${id}`);
  },
  get hint() {
    return t(`phase.${id}.hint`);
  },
}));

export interface PhaseView {
  state: PhaseState | "waiting";
  detail: string;
  round: number;
  activity: string | null;
  checks: { name: string; outcome: CheckOutcome }[];
}

export type FlowView = Record<Phase, PhaseView>;

const waiting = (): PhaseView => ({ state: "waiting", detail: "", round: 1, activity: null, checks: [] });

export function emptyView(): FlowView {
  return Object.fromEntries(PHASES.map((p) => [p.id, waiting()])) as unknown as FlowView;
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
    case "resumed": {
      const from = PHASES.findIndex((p) => p.id === event.phase);
      for (const p of PHASES.slice(from)) view[p.id] = waiting();
      break;
    }
    case "retry":
      view[event.phase].round = event.round;
      view[event.phase].activity = event.reason;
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
  issue: LinkedIssue | null;
  attachments?: Selection | null;
  autonomy: Autonomy;
  publish: boolean;
  prove?: boolean;
  started_at: number;
  updated_at: number;
  status: SessionStatus;
  result: FlowResult | null;
  cost_usd: number | null;
  tokens: Tokens | null;
  limit?: Limit | null;
  /** Mit diesem Schritt ginge es weiter (ADR-0079). */
  resume?: Phase | null;
}

export interface FlowRecord extends Omit<FlowSummary, "resume"> {
  events: FlowEvent[];
}

export const flowApi = {
  list: (project: string) => invoke<FlowSummary[]>("flow_history_list", { project }),
  get: (id: string) => invoke<FlowRecord>("flow_history_get", { id }),
  /** Legt den Ablauf in den Papierkorb (ADR-0066). */
  remove: (id: string) => invoke<void>("archive_discard", { item: { kind: "flow", id } }),
  openIssues: (repo: string) => invoke<LinkedIssue[]>("flow_open_issues", { repo }),
  attach: (historyId: string, onEvent: Channel<FlowEvent>) =>
    invoke<{ record: FlowRecord; flow_id: number } | null>("flow_attach", { historyId, onEvent }),
};

export interface Replayed {
  view: FlowView;
  plan: string | null;
  result: FlowResult | null;
  hidden: Hidden[];
  alarms: Alarm[];
  proof: ProofState | null;
}

/**
 * Baut die Ansicht aus gespeicherten Meldungen neu auf. Ist der Ablauf
 * unterbrochen worden, gilt die laufende Phase als abgebrochen.
 */
export function replay(events: FlowEvent[], toolLabel: (name: string) => string, interrupted = false): Replayed {
  const view = emptyView();
  let plan: string | null = null;
  let result: FlowResult | null = null;
  let hidden: Hidden[] = [];
  let alarms: Alarm[] = [];
  let proof: ProofState | null = null;
  for (const event of events) {
    if (event.kind === "plan") plan = event.text;
    else if (event.kind === "hidden") hidden = mergeHidden(hidden, event.items);
    else if (event.kind === "alarms") alarms = event.items;
    else if (event.kind === "proof") proof = event.state;
    else if (event.kind === "finished") {
      const { kind: _, ...rest } = event;
      result = rest;
    } else {
      if (event.kind === "resumed") result = null;
      applyEvent(view, event, toolLabel);
    }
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
  return { view, plan, result, hidden, alarms, proof };
}
