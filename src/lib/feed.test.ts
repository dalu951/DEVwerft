import { beforeEach, describe, expect, it } from "vitest";
import { i18n } from "#lib/i18n/index.svelte";
import type { PausedWork, ProjectBrief, SessionSummary } from "./companion";
import { allOnline, caughtUp, dueNow, headlines, headlineText, missedResult, onlineText, pauseOf, pauseText, productPauseText, settleRequests, type Line, type Request } from "./feed";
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

describe("Was ruht und was wartet (ADR-0103)", () => {
  beforeEach(() => i18n.set("de"));
  const now = new Date(2026, 11, 24, 12, 0).getTime() / 1000;
  const pause = (more: Partial<PausedWork> = {}): PausedWork => ({
    id: "s1", session: 1, task: "Suche", project: "Liste", agent: "Claude Code", until: now + 3600, at: now + 3660, ...more,
  });

  it("nennt die Zeit und warnt nur, solange die Grenze noch gilt", () => {
    const planned = pauseText(pause(), true, now);
    expect(planned.title).toBe("Geht um 13:01 von selbst weiter");
    expect(planned.hint).toContain("ab 13:00");
    expect(planned.hint).toContain("Vormerkung");
    expect(pauseText(pause({ until: now - 10 }), true, now).hint).not.toContain("Vormerkung");
    expect(pauseText(pause(), false, now).hint).not.toContain("Vormerkung");
    expect(pauseText(pause({ at: now + 86_400 }), true, now).title).toMatch(/^Geht am 25\./);
    expect(pauseText(pause({ until: now - 90, at: now - 30 }), true, now).title).toBe("Geht gleich von selbst weiter");
  });

  it("verspricht nichts, was nicht vorgemerkt ist", () => {
    const open = pauseText(pause({ at: null }), true, now);
    expect(open.title).toBe("Nutzungsgrenze erreicht");
    expect(open.hint).toBe("Claude Code nimmt ab 13:00 wieder Aufträge an.");
    expect(pauseText(pause({ at: null, until: null }), true, now).hint).toContain("sagt nicht, wann");
  });

  it("findet die Pause über Auftrag oder Unterhaltung, aber nie bei laufender Arbeit", () => {
    const ended = session({ running: false });
    expect(pauseOf([pause()], ended)?.id).toBe("s1");
    expect(pauseOf([pause({ session: null })], { ...ended, conversation: "s1" })?.id).toBe("s1");
    expect(pauseOf([pause({ session: null })], ended)).toBeNull();
    expect(pauseOf([pause()], session())).toBeNull();
  });

  const project = (more: Partial<ProjectBrief> = {}): ProjectBrief => ({
    id: "p1", name: "Zähler", branch: null, dirty: 0, running: 0, product: true, product_waits: false, ...more,
  });

  it("sagt, wann „Mein Produkt“ weitergeht", () => {
    expect(productPauseText(project(), now)).toBeNull();
    expect(productPauseText(project({ product_resumes: now + 3600 }), now)).toBe("„Zähler“ geht um 13:00 von selbst weiter");
    expect(productPauseText(project({ product_resumes: now + 86_400 }), now)).toContain("am 25.");
    expect(productPauseText(project({ product_resumes: now }), now)).toContain("gleich");
  });

  it("meldet ein wartendes Produkt genau einmal und nicht beim Verbinden", () => {
    const waits = project({ product_waits: true });
    const line = { id: "p1", about: "product", name: "Zähler" };
    expect(headlines(null, [waits])).toEqual([]);
    expect(headlines([project()], [waits, project({ id: "p2" })])).toEqual([line]);
    expect(headlines([], [waits])).toEqual([line]);
    expect(headlines([waits], [waits])).toEqual([]);
  });

  const pins = (waits: number) => project({ pins: { open: 3, running: 0, waits } });
  const online = (state: string, checked_at: number | null = now, id = "p1") => project({ id, online: { state, checked_at } });

  it("meldet einen Ausfall und jeden weiteren Pin mit einer Frage (ADR-0144)", () => {
    expect(headlines([online("good")], [online("bad")]).map(headlineText)).toEqual(["„Zähler“ im Netz braucht dich"]);
    expect(headlines([online("bad")], [online("bad")])).toEqual([]);
    expect(headlines([online("good")], [online("unsure")])).toEqual([]);
    expect(headlines([pins(0)], [pins(1)]).map((h) => h.about)).toEqual(["pins"]);
    expect(headlines([pins(1)], [pins(2)])).toHaveLength(1);
    expect(headlines([pins(2)], [pins(1)])).toEqual([]);
    expect(dueNow([project(), pins(2), online("bad")]).map((h) => h.about)).toEqual(["online", "pins"]);
  });

  it("sagt nur dann, dass alles läuft, wenn alles geprüft ist", () => {
    expect(allOnline([project()])).toBeNull();
    expect(allOnline([online("good"), online("good", now - 60, "p2"), project({ id: "p3" })])).toEqual({ count: 2, checked: now - 60 });
    for (const state of ["bad", "unsure", "soon", "neu"]) expect(allOnline([online("good"), online(state, now, "p2")])).toBeNull();
  });

  it("nennt auch einen Zustand, den nur ein neuerer Rechner kennt", () => {
    const texts = ["good", "bad", "soon", "unsure"].map((state) => onlineText({ state, checked_at: now }));
    expect(new Set(texts).size).toBe(4);
    expect(onlineText({ state: "neu", checked_at: now })).toBe(texts[3]);
  });
});
