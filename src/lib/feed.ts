import { t } from "#lib/i18n/index.svelte";
import type { SessionSummary } from "#lib/companion";
import { applyEvent, emptyView, PHASES, type FlowView } from "#lib/flow";
import { toolLabel, type SessionEvent } from "#lib/harness";

// Was das Handy von einem Auftrag zeigt, und wie es nach einer Pause wieder mit
// dem Rechner übereinstimmt (ADR-0101).

export type Request = Extract<SessionEvent, { kind: "approval" } | { kind: "question" }>;

export type Line =
  | { type: "text"; text: string }
  | { type: "tool"; label: string; detail: string; failed: boolean }
  | { type: "notice"; text: string }
  | { type: "request"; event: Request; answered: string | null }
  | { type: "result"; success: boolean; summary: string; url?: string | null };

/** Feature-Ablauf: sieben Schritte und das Ergebnis (ADR-0012). */
export interface FlowState {
  view: FlowView;
  activity: string | null;
}

/**
 * Schließt Rückfragen, die der Rechner nicht mehr offen hat: Jemand hat sie dort
 * beantwortet oder der Auftrag ist zu Ende, während das Handy weg war.
 */
export function settleRequests(feeds: Record<number, Line[]>, sessions: SessionSummary[]): void {
  for (const [id, lines] of Object.entries(feeds)) {
    const session = sessions.find((s) => s.id === Number(id));
    const open = new Set((session?.open ?? []).map((e) => ("request_id" in e ? e.request_id : null)));
    for (const line of lines) {
      if (line.type === "request" && line.answered === null && !open.has(line.event.request_id)) {
        line.answered = t("req.obsolete");
      }
    }
  }
}

const runningPhase = (view: FlowView) => PHASES.find((p) => view[p.id].state === "running")?.id;

/**
 * Bringt die Schritte eines Ablaufs auf den Stand des Rechners. `null`, wenn er
 * keinen mitschickt, etwa weil er älter ist.
 */
export function caughtUp(flow: FlowState | undefined, session: SessionSummary): FlowState | null {
  if (!session.progress?.length) return null;
  const view = emptyView();
  for (const event of session.progress) applyEvent(view, event, toolLabel);
  const now = runningPhase(view);
  // Was der Agent gerade tut, steht nicht im Stand und gilt nur im selben Schritt.
  const same = flow && now && runningPhase(flow.view) === now;
  const activity = !session.running || !now ? null : same ? flow.activity : view[now].detail || null;
  return { view, activity };
}

/** Das Ergebnis eines Ablaufs, der ohne das Handy fertig wurde. */
export function missedResult(lines: Line[], session: SessionSummary): Line | null {
  if (lines.some((l) => l.type === "result")) return null;
  const end = session.progress?.find((e) => e.kind === "finished");
  return end?.kind === "finished" ? { type: "result", success: end.success, summary: end.summary, url: end.pr_url } : null;
}
