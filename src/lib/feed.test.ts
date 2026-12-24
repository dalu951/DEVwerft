import { beforeEach, describe, expect, it } from "vitest";
import { i18n } from "#lib/i18n/index.svelte";
import type { SessionSummary } from "./companion";
import { caughtUp, missedResult, settleRequests, type Line, type Request } from "./feed";
import { emptyView, type FlowEvent } from "./flow";

const request = (id: string) => ({ kind: "approval", request_id: id, tool: "Bash", detail: "npm test" }) as unknown as Request;
const session = (more: Partial<SessionSummary> = {}): SessionSummary => ({
  id: 1, task: "Suche", running: true, flow: false, open: [], ...more,
});
const phase = (name: string, state: string, detail = "") => ({ kind: "phase", phase: name, state, detail }) as FlowEvent;

describe("Handy nach einer Pause (ADR-0101)", () => {
  beforeEach(() => i18n.set("de"));

  it("schließt nur Rückfragen, die der Rechner nicht mehr offen hat", () => {
    const line = (id: string, answered: string | null = null): Line => ({ type: "request", event: request(id), answered });
    const feeds: Record<number, Line[]> = {
      1: [line("alt"), line("offen"), line("schon", "Erlaubt"), { type: "text", text: "Hallo" }],
      2: [line("weg")],
    };
    settleRequests(feeds, [session({ open: [request("offen")] })]);
    expect(feeds[1].map((l) => (l.type === "request" ? l.answered : l.type))).toEqual(["Nicht mehr nötig", null, "Erlaubt", "text"]);
    expect(feeds[2][0]).toMatchObject({ answered: "Nicht mehr nötig" });
  });

  it("holt verpasste Schritte eines Ablaufs nach", () => {
    const old = { view: emptyView(), activity: "Liest a.ts" };
    old.view.plan.state = "running";
    const progress = [phase("plan", "done"), phase("tests", "running", "Runde 1")];
    const next = caughtUp(old, session({ flow: true, progress }));
    expect(next?.view.plan.state).toBe("done");
    expect(next?.activity).toBe("Runde 1");
    // Im selben Schritt bleibt stehen, was der Agent gerade tut.
    const same = { view: next!.view, activity: "Schreibt b.ts" };
    expect(caughtUp(same, session({ flow: true, progress }))?.activity).toBe("Schreibt b.ts");
    expect(caughtUp(undefined, session({ flow: true, progress: [phase("plan", "running")] }))?.activity).toBeNull();
  });

  it("zeigt das Ergebnis eines Ablaufs, der inzwischen fertig ist, genau einmal", () => {
    const end: FlowEvent = { kind: "finished", success: true, summary: "Fertig", branch: null, commit: null, pr_url: "https://x/1" };
    const done = session({ flow: true, running: false, progress: [phase("deliver", "done"), end] });
    expect(caughtUp(undefined, done)?.activity).toBeNull();
    const line = missedResult([], done);
    expect(line).toEqual({ type: "result", success: true, summary: "Fertig", url: "https://x/1" });
    expect(missedResult([line!], done)).toBeNull();
    expect(missedResult([], session())).toBeNull();
  });

  it("lässt bei einem älteren Rechner alles, wie es ist", () => {
    expect(caughtUp(undefined, session({ flow: true }))).toBeNull();
  });
});
