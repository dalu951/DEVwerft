import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { HarnessInfo } from "./harness";
import { i18n } from "./i18n/index.svelte";
import { allowAll, count, doing, fitted, leadApi, shown, sorted, status, summary, tone, type Settings, type Thread, type ThreadState } from "./lead";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock("#lib/trust.svelte", () => ({ ensureTrusted: () => Promise.resolve() }));

const thread = (id: number, state: ThreadState, over: Partial<Thread> = {}): Thread => ({
  id,
  title: `Thread ${id}`,
  task: "",
  area: [],
  state,
  reason: null,
  unsaved: [],
  place: null,
  files: [],
  notes: [],
  report: "",
  checks: [],
  commit: null,
  cost_usd: null,
  again: null,
  ...over,
});
const settings: Settings = { harness: null, autonomy: "careful", at_once: 10, merge: true, push: false, resume: true };
const agent = (kind: string, autonomy: string[]) => ({ kind, label: kind, autonomy, installed: true }) as unknown as HarnessInfo;
const nobody = { waits: {}, at_work: {} };

beforeEach(() => {
  i18n.set("de");
  vi.mocked(invoke).mockClear();
  vi.mocked(listen).mockClear();
});

describe("Threads", () => {
  it("zeigt zuerst, was den Menschen braucht, und Beendetes getrennt", () => {
    const states: ThreadState[] = ["waiting", "done", "running", "stuck", "ready", "dropped", "paused", "running"];
    const { open, ended } = sorted(states.map((state, i) => thread(i + 1, state)));
    expect(open.map((th) => th.id)).toEqual([5, 4, 7, 3, 8, 1]);
    expect(ended.map((th) => th.id)).toEqual([6, 2]);
  });

  it("zählt nach Zustand", () => {
    expect(count([thread(1, "running"), thread(2, "waiting"), thread(3, "done"), thread(4, "dropped")])).toEqual({ running: 1, waiting: 1, done: 1 });
  });

  it("sagt, worauf ein Thread wartet", () => {
    expect(status(thread(3, "waiting"), { waits: { 3: [1, 2] }, at_work: {} })).toBe("Wartet auf #1, #2");
    expect(status(thread(3, "waiting"), nobody)).toBe("Wartet auf einen freien Platz");
  });

  it("sagt, was ein Thread gerade tut", () => {
    const work = { stage: "checking" as const, tool: "", detail: "" };
    expect(status(thread(1, "running"), { waits: {}, at_work: { 1: work } })).toBe("Wird geprüft …");
    expect(doing({ stage: "working", tool: "Unbekannt", detail: "src/a.ts" })).toBe("Unbekannt src/a.ts");
    expect(doing({ stage: null, tool: "", detail: "" })).toBe("Startet …");
    expect(status(thread(1, "running"), nobody)).toBe("Startet …");
  });

  it("sagt, wann es nach einer Nutzungsgrenze weitergeht, und stellt Ruhende nach hinten", () => {
    const today = new Date();
    today.setHours(23, 59, 0, 0);
    const later = new Date(today);
    later.setDate(later.getDate() + 2);
    const at = (date: Date) => thread(1, "paused", { again: date.getTime() / 1000, reason: "You've hit your limit" });
    expect(status(at(today), nobody)).toBe("Nutzungsgrenze erreicht. Geht um 23:59 von selbst weiter.");
    expect(status(at(later), nobody)).toMatch(/^Nutzungsgrenze erreicht\. Geht am .+, 23:59 von selbst weiter\.$/);
    expect(tone(shown(at(today)))).toBe("ui-neutral");
    const { open } = sorted([at(today), thread(2, "running"), thread(3, "paused")]);
    expect(open.map((th) => th.id)).toEqual([3, 2, 1]);
  });

  it("nennt Ergebnis und Grund, auch auf Englisch", () => {
    expect(status(thread(1, "done", { commit: "abc" }), nobody)).toBe("Übernommen");
    expect(status(thread(1, "done"), nobody)).toBe("Ohne Änderung beendet");
    expect(status(thread(1, "ready"), nobody)).toContain("Mit deinem Ja");
    expect(status(thread(1, "paused"), nobody)).toBe("");
    const reason = "Auch nach mehrmaligem Nachbessern sind Prüfungen rot: cargo test";
    expect(status(thread(1, "stuck", { reason }), nobody)).toBe(reason);
    i18n.set("en");
    expect(status(thread(1, "stuck", { reason }), nobody)).toBe("Checks are still failing after several rounds of fixes: cargo test");
    expect(tone("stuck")).toBe("ui-err");
  });
});

describe("Berechtigungen", () => {
  const full = agent("claude", ["read-only", "careful", "autonomous"]);
  const modest = agent("kimi", ["read-only", "careful"]);

  it("wählt den ersten Agenten, solange niemand gewählt hat", () => {
    expect(fitted(settings, [modest, full]).harness).toBe("kimi");
    expect(fitted({ ...settings, harness: "claude" }, [modest, full]).harness).toBe("claude");
    expect(fitted(settings, [])).toEqual(settings);
  });

  it("lässt nur zu, was der Agent kann", () => {
    expect(fitted({ ...settings, harness: "kimi", autonomy: "autonomous" }, [modest]).autonomy).toBe("careful");
    expect(allowAll(settings, full)).toMatchObject({ autonomy: "autonomous", merge: true, push: true });
    expect(allowAll(settings, modest).autonomy).toBe("careful");
    expect(allowAll(settings, undefined).autonomy).toBe("careful");
  });

  it("fasst die Einstellungen in einer Zeile zusammen", () => {
    expect(summary(settings, full)).toBe("claude · Vorsichtig: nur Dateien bearbeiten · übernimmt selbst · bis zu 10 zugleich");
    expect(summary({ ...settings, merge: false }, undefined)).toContain("fragt vor dem Übernehmen");
    expect(summary({ ...settings, push: true }, full)).toContain("überträgt zum Git-Dienst");
  });
});

describe("Aufrufe", () => {
  it("reicht Zustimmung zum Budget weiter und trifft den richtigen Befehl", async () => {
    await leadApi.board("/p");
    await leadApi.say("/p", "Hallo");
    await leadApi.configure("/p", settings);
    await leadApi.note("/p", 2, "Hinweis");
    await leadApi.stop("/p");
    await leadApi.stop("/p", 2);
    await leadApi.goOn("/p");
    await leadApi.drop("/p", 2);
    await leadApi.clear("/p");
    const calls = vi.mocked(invoke).mock.calls.filter(([name]) => name.startsWith("lead_"));
    expect(calls).toEqual([
      ["lead_board", { project: "/p" }],
      ["lead_say", { project: "/p", text: "Hallo", overBudget: false }],
      ["lead_settings", { project: "/p", settings }],
      ["lead_note", { project: "/p", id: 2, text: "Hinweis", overBudget: false }],
      ["lead_stop", { project: "/p", id: null }],
      ["lead_stop", { project: "/p", id: 2 }],
      ["lead_go_on", { project: "/p", id: null, overBudget: false }],
      ["lead_drop", { project: "/p", id: 2 }],
      ["lead_clear", { project: "/p" }],
    ]);
  });

  it("hört nur auf das eigene Projekt", async () => {
    const changed = vi.fn();
    const active = vi.fn();
    await leadApi.onChanged("/p", changed);
    await leadApi.onActivity("/p", active);
    const [[, first], [, second]] = vi.mocked(listen).mock.calls as unknown as [string, (e: { payload: unknown }) => void][];
    first({ payload: "/anders" });
    first({ payload: "/p" });
    second({ payload: ["/anders", 1, "Read", "a"] });
    second({ payload: ["/p", 1, "Read", "a"] });
    expect(changed).toHaveBeenCalledTimes(1);
    expect(active.mock.calls).toEqual([[1, "Read", "a"]]);
  });
});
