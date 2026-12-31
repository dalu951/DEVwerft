import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, listen } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("#lib/trust.svelte", () => ({ ensureTrusted: vi.fn(async () => true) }));

import { ballast, endingText, healthApi, linesText, placeText, trendText, type Find, type HealthView, type Sum, type Tidy } from "./health";
import { i18n } from "./i18n/index.svelte";

const sum = (part: Partial<Sum> = {}): Sum => ({ files: 1, lines: 10, long: 0, excess: 0, doubled: 0, unused: 0, dead: 0, branches: 0, ...part });
const view = (today: Partial<Sum>, past: Partial<Sum>[]): HealthView => ({
  health: { sum: sum(today), finds: [] },
  at: 0,
  past: past.map((p, i) => ({ ...sum(p), at: 1_780_000_000 + i })),
  tidies: [],
  open_from: 0,
  next: 0,
  auto: null,
  running: false,
  stage: null,
});
const tidy = (part: Partial<Tidy>): Tidy => ({
  id: 1,
  harness: "claude",
  alone: false,
  kind: "unused",
  places: [],
  started: 0,
  finished: null,
  before: sum(),
  after: null,
  copy: null,
  ending: null,
  ...part,
});

describe("Codegesundheit", () => {
  beforeEach(() => {
    i18n.locale = "de";
    invoke.mockReset();
    listen.mockReset();
  });

  it("vergleicht mit dem ältesten Stand", () => {
    expect(ballast(sum({ excess: 3, doubled: 4, dead: 5 }))).toBe(12);
    expect(trendText(view({ dead: 5 }, [{ dead: 1 }, { dead: 9 }]))).toMatch(/ist mehr liegen geblieben: vorher 1 Zeile, heute 5 Zeilen\.$/);
    expect(trendText(view({ dead: 1 }, [{ doubled: 1200 }]))).toMatch(/weniger .* vorher 1\.200 Zeilen, heute 1 Zeile\.$/);
    expect(trendText(view({ dead: 1 }, [{ excess: 1 }]))).toMatch(/gleich viel liegen geblieben: 1 Zeile\.$/);
    expect(trendText(view({}, []))).toBeNull();
    i18n.locale = "en";
    expect(linesText(1200)).toBe("1,200 lines");
  });

  it("nennt eine Zeile nur, wo sie weiterhilft", () => {
    const place = { path: "src/a.ts", from: 7, to: 9 };
    const find = (part: Partial<Find>): Find => ({ kind: "unused", places: [place], name: null, lines: 3, ...part });
    expect(placeText(find({ name: "weg" }), place)).toBe("src/a.ts:7");
    expect(placeText(find({ kind: "double" }), place)).toBe("src/a.ts:7");
    expect(placeText(find({}), place)).toBe("src/a.ts");
    expect(placeText(find({ kind: "long" }), place)).toBe("src/a.ts");
  });

  it("sagt, wie es ausging", () => {
    expect(endingText(tidy({}))).toBe("Läuft gerade.");
    expect(endingText(tidy({ ending: { kind: "ready" }, copy: "auf-1" }))).toContain("in der Kopie „auf-1“");
    i18n.locale = "en";
    expect(endingText(tidy({ ending: { kind: "dropped", reason: "Der Code wurde nicht messbar einfacher." } }))).toBe(
      "Discarded. The code did not get measurably simpler.",
    );
    expect(endingText(tidy({ ending: { kind: "dropped", reason: "Der Code wurde nicht kürzer: vorher 5 Zeilen, nachher 7." } }))).toBe(
      "Discarded. The code did not get shorter: 5 lines before, 7 after.",
    );
  });

  it("ruft die Befehle und hört nur auf das eigene Projekt", async () => {
    invoke.mockResolvedValue(null);
    await healthApi.view("/p");
    await healthApi.tidy("/p", "claude");
    await healthApi.stop("/p");
    const calls = invoke.mock.calls.map(([name]) => name).filter((name) => name.startsWith("health_"));
    expect(calls).toEqual(["health_view", "health_tidy", "health_stop"]);
    expect(invoke.mock.calls.find(([name]) => name === "health_tidy")?.[1]).toMatchObject({ project: "/p", harness: "claude" });
    const handler = vi.fn();
    void healthApi.onChanged("/p", handler);
    const heard = listen.mock.calls[0][1];
    heard({ payload: "/anderes" });
    heard({ payload: "/p" });
    expect(handler).toHaveBeenCalledTimes(1);
  });
});
