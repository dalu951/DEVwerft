import { beforeEach, describe, expect, it, vi } from "vitest";
import { i18n } from "./i18n/index.svelte";
import { clock, outlook, plans, restartAt, resumeApi } from "./resume.svelte";

const invoke = vi.hoisted(() => vi.fn());
const handlers = vi.hoisted(() => [] as ((event: { payload: unknown }) => void)[]);
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: class {} }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, handler: (event: { payload: unknown }) => void) => {
    handlers.push(handler);
    return () => {};
  },
}));

beforeEach(() => {
  i18n.set("de");
  invoke.mockReset();
});

describe("Zeit nach der Nutzungsgrenze", () => {
  it("unterscheidet später, vorbei und unbekannt", () => {
    expect(outlook({ until: 200 }, 100)).toBe("at");
    expect(outlook({ until: 100 }, 100)).toBe("now");
    expect(outlook({ until: null }, 100)).toBe("unknown");
  });

  it("wartet etwas länger als angesagt, ohne Ansage eine Stunde", () => {
    expect(restartAt({ until: 200 }, 100)).toBe(260);
    expect(restartAt({ until: null }, 100.4)).toBe(3700);
  });

  it("nennt den Tag nur, wenn es nicht heute ist", () => {
    const now = new Date(2026, 11, 23, 12, 0);
    const at = (day: number) => new Date(2026, 11, day, 23, 5).getTime() / 1000;
    expect(clock(at(23), now)).toEqual({ time: "23:05", today: true });
    expect(clock(at(28), now)).toEqual({ time: "28. Dez., 23:05", today: false });
  });
});

describe("Vormerkungen", () => {
  it("übernimmt die Liste aus jeder Antwort", async () => {
    const planned = { work: "flow", id: "a", workdir: "/p", harness: "claude", at: 9 };
    invoke.mockResolvedValue([planned]);
    await plans.load();
    expect(plans.of("a")).toEqual(planned);
    expect(plans.of(null)).toBeUndefined();
    await plans.set("flow", "a", 9, { autonomy: "careful", ask: false });
    expect(invoke).toHaveBeenLastCalledWith(
      "resume_plan",
      expect.objectContaining({ work: "flow", id: "a", at: 9, text: expect.stringContaining("Mach dort weiter") }),
    );
    invoke.mockResolvedValue([]);
    await plans.cancel("a");
    expect(plans.of("a")).toBeUndefined();
  });

  it("sagt, was von selbst weiterging", async () => {
    const seen = vi.fn();
    await resumeApi.onResumed(seen);
    handlers[0]({ payload: { work: "session", id: "x" } });
    expect(seen).toHaveBeenCalledWith({ work: "session", id: "x" });
  });

  it("setzt einen Ablauf sofort fort", async () => {
    invoke.mockResolvedValue(5);
    expect(await resumeApi.flow("a", {} as never, true)).toBe(5);
    expect(invoke).toHaveBeenCalledWith("resume_flow", expect.objectContaining({ historyId: "a", overBudget: true }));
  });
});
