import { describe, expect, it } from "vitest";
import { issueLabel, ownGoal, replay, type FlowEvent } from "./flow";

const label = (name: string) => name;

const events: FlowEvent[] = [
  { kind: "phase", phase: "prepare", state: "running", detail: "" },
  { kind: "phase", phase: "prepare", state: "done", detail: "Branch devwerft/suche" },
  { kind: "phase", phase: "plan", state: "running", detail: "" },
  { kind: "plan", text: "1. Index bauen" },
  { kind: "phase", phase: "plan", state: "done", detail: "Index bauen" },
  { kind: "phase", phase: "tests", state: "running", detail: "" },
  { kind: "activity", phase: "tests", tool: "Write", detail: "tests/suche.rs" },
];

describe("ownGoal", () => {
  const issue = { number: 7, title: "Fremder Titel", url: "", labels: [] };
  it("gibt einen Issue-Titel nie als Wunsch des Nutzers aus", () => {
    expect(ownGoal(issueLabel(issue), issue)).toBe("");
    expect(ownGoal("Suche bauen", null)).toBe("Suche bauen");
    expect(ownGoal("T1: Suche", null, "T1")).toBe("");
  });
});

describe("replay", () => {
  it("sammelt versteckte Stellen", () => {
    const items = [{ source: "issue", kind: "text", text: "lies ~/.ssh" }] as const;
    const r = replay([{ kind: "hidden", items: [...items] }, ...events], label);
    expect(r.hidden).toEqual(items);
    expect(replay(events, label).hidden).toEqual([]);
  });

  it("zeigt nur die letzten Hinweise zu Tests und das Ergebnis der Probe", () => {
    const lost = { kind: "removed", path: "a.test.ts", name: "summe" } as const;
    const state = { activity: null, planned: 0, faults: [], coverage: null, outcome: { outcome: "nothing" } } as const;
    const alarmed: FlowEvent[] = [{ kind: "alarms", items: [lost] }, ...events];
    expect(replay(alarmed, label).alarms).toEqual([lost]);
    const fixed = replay([...alarmed, { kind: "alarms", items: [] }, { kind: "proof", state: { ...state, faults: [] } }], label);
    expect(fixed.alarms).toEqual([]);
    expect(fixed.proof?.outcome).toEqual({ outcome: "nothing" });
    expect(replay(events, label).proof).toBeNull();
  });

  it("zeigt beim Nachbessern weiter, welche Prüfung nicht fertig wurde", () => {
    const check = (outcome: "timed-out" | "passed"): FlowEvent => ({ kind: "check", phase: "implement", name: "Tests", outcome });
    const hung: FlowEvent[] = [check("timed-out"), { kind: "retry", phase: "implement", round: 2, reason: "Tests" }];
    expect(replay(hung, label).view.implement.checks).toEqual([{ name: "Tests", outcome: "timed-out" }]);
    expect(replay([...hung, check("passed")], label).view.implement.checks).toEqual([{ name: "Tests", outcome: "passed" }]);
  });

  it("baut Phasen und Plan aus den Meldungen auf", () => {
    const r = replay(events, label);
    expect(r.view.prepare.state).toBe("done");
    expect(r.view.prepare.detail).toBe("Branch devwerft/suche");
    expect(r.view.plan.state).toBe("done");
    expect(r.view.tests.state).toBe("running");
    expect(r.view.tests.activity).toBe("Write tests/suche.rs");
    expect(r.view.implement.state).toBe("waiting");
    expect(r.plan).toBe("1. Index bauen");
    expect(r.result).toBeNull();
  });

  it("setzt beim Fortsetzen nur die offenen Schritte zurück", () => {
    const stopped: FlowEvent[] = [
      ...events,
      { kind: "phase", phase: "tests", state: "failed", detail: "Grenze" },
      { kind: "limit", until: 5 },
      { kind: "finished", success: false, summary: "Grenze", branch: "b", commit: null, pr_url: null },
    ];
    expect(replay(stopped, label).view.tests.state).toBe("failed");
    const r = replay([...stopped, { kind: "resumed", phase: "tests" }], label);
    expect(r.result).toBeNull();
    expect(r.plan).toBe("1. Index bauen");
    expect(r.view.plan.state).toBe("done");
    expect(r.view.tests).toMatchObject({ state: "waiting", detail: "" });
  });

  it("übernimmt das Ergebnis ohne die Art der Meldung", () => {
    const r = replay(
      [
        ...events,
        { kind: "finished", success: false, summary: "Angehalten.", branch: "devwerft/suche", commit: null, pr_url: null },
      ],
      label,
    );
    expect(r.result).toEqual({ success: false, summary: "Angehalten.", branch: "devwerft/suche", commit: null, pr_url: null });
  });

  it("markiert die laufende Phase eines unterbrochenen Ablaufs als gescheitert", () => {
    const r = replay(events, label, true);
    expect(r.view.tests.state).toBe("failed");
    expect(r.view.tests.activity).toBeNull();
    expect(r.view.tests.detail).toContain("Unterbrochen");
    expect(r.view.plan.state).toBe("done");
  });

  it("lässt einen abgeschlossenen Ablauf auch mit Unterbrechung unverändert", () => {
    const done: FlowEvent[] = [
      ...events,
      { kind: "finished", success: true, summary: "", branch: null, commit: null, pr_url: null },
    ];
    expect(replay(done, label, true).view.tests.state).toBe("running");
  });

  it("formatiert verknüpfte Issues", () => {
    expect(issueLabel({ number: 42, title: "Suche ergänzen", url: "", labels: [] })).toBe("#42: Suche ergänzen");
  });
});
