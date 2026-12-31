import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invoke, listen, ensureTrusted } = vi.hoisted(() => ({ invoke: vi.fn(), listen: vi.fn(), ensureTrusted: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen }));
vi.mock("#lib/trust.svelte", () => ({ ensureTrusted }));

import type { Outdated, ProjectReport } from "./care";
import type { HarnessInfo } from "./harness";
import { i18n } from "./i18n/index.svelte";
import {
  canJump,
  checks,
  endingText,
  jumpText,
  levels,
  placeText,
  stageText,
  upgradeApi,
  usable,
  type Stage,
  type Upgrade,
  type UpgradeState,
} from "./upgrade.svelte";

const state = (part: Partial<UpgradeState> = {}): UpgradeState => ({
  stage: null,
  finds: { hits: [], total: 0, files: 0 },
  origins: [],
  left_out: 0,
  hidden: [],
  summary: "",
  companions: [],
  steps: [],
  old: [],
  old_total: 0,
  before: [],
  after: [],
  untested: false,
  fixes: 0,
  leftovers: [],
  kept: [],
  alarms: [],
  muted: [],
  ending: null,
  restarted: false,
  resumable: false,
  ...part,
});
const jump = { project: { ecosystem: "npm" as const, dir: "" }, name: "zod", current: "3.25.0", target: "4.1.0" };
const upgrade = (part: Partial<Upgrade>): Upgrade => ({
  id: 1,
  project: "/p",
  jump,
  harness: "claude",
  autonomy: "careful",
  started: 0,
  finished: null,
  copy: "zod",
  path: "/k/zod",
  branch: "agent/zod",
  base: "main",
  published: false,
  pr_url: null,
  state: state(),
  ...part,
});

beforeEach(() => {
  i18n.set("de");
  invoke.mockReset().mockResolvedValue(null);
  listen.mockReset().mockResolvedValue(() => {});
  ensureTrusted.mockReset().mockResolvedValue(undefined);
});
afterEach(() => i18n.set("de"));

describe("Umstellung", () => {
  it("startet nach Freigabe und Budgetfrage", async () => {
    const order = { project: "/p", jump, harness: "claude" as const, autonomy: "careful" as const };
    await upgradeApi.start(order);
    expect(ensureTrusted).toHaveBeenCalledWith("/p");
    expect(invoke).toHaveBeenLastCalledWith("upgrade_start", { order, answer: "de", overBudget: false });

    invoke.mockClear();
    ensureTrusted.mockRejectedValue("abgelehnt");
    await expect(upgradeApi.start(order)).rejects.toBe("abgelehnt");
    expect(invoke).not.toHaveBeenCalled();
  });

  it("setzt nach denselben Fragen fort", async () => {
    await upgradeApi.resume("/p", 3);
    expect(ensureTrusted).toHaveBeenCalledWith("/p");
    expect(invoke).toHaveBeenLastCalledWith("upgrade_resume", { id: 3, answer: "de", overBudget: false });
  });

  it("reicht die übrigen Aufrufe weiter und hört nur auf das eigene Projekt", async () => {
    await upgradeApi.list("/p");
    await upgradeApi.stop(3);
    await upgradeApi.publish(3);
    await upgradeApi.discard(3);
    expect(invoke.mock.calls).toEqual([
      ["upgrade_list", { project: "/p" }],
      ["upgrade_stop", { id: 3 }],
      ["upgrade_publish", { id: 3 }],
      ["upgrade_discard", { id: 3 }],
    ]);
    const changed = vi.fn();
    await upgradeApi.onChanged("/p", changed);
    const handler = listen.mock.calls[0][1];
    handler({ payload: "/anderes" });
    expect(changed).not.toHaveBeenCalled();
    handler({ payload: "/p" });
    expect(changed).toHaveBeenCalledOnce();
  });

  it("gibt es nur für neue Hauptversionen, die DEVwerft anheben kann", () => {
    const outdated: Outdated = { name: "zod", current: "3.25.0", target: "4.1.0", kind: "major", security: false };
    const report: ProjectReport = { project: jump.project, pinned: true, outdated: [outdated], jumps: ["zod"], error: null };
    expect(canJump(report, outdated)).toBe(true);
    expect(canJump(report, { ...outdated, kind: "compatible" })).toBe(false);
    expect(canJump({ ...report, jumps: [] }, outdated)).toBe(false);
  });

  it("bietet nur Agenten an, die ändern dürfen", () => {
    const agent = (kind: string, autonomy: string[], installed = true) => ({ kind, autonomy, installed }) as unknown as HarnessInfo;
    const all = [agent("claude", ["read-only", "careful"]), agent("codex", ["read-only"]), agent("kimi", ["careful"], false)];
    expect(usable(all).map((a) => a.kind)).toEqual(["claude"]);
    expect(levels(all[0])).toEqual(["careful"]);
    expect(levels(undefined)).toEqual([]);
  });

  it("sagt in beiden Sprachen, was gerade geschieht", () => {
    const steps = [
      { title: "Importe", detail: "", done: true },
      { title: "Schema", detail: "", done: false },
    ];
    const stages: Stage[] = ["setting-up", "baseline", "reading", "planning", "raising", "checking", "fixing", "leftovers"];
    for (const locale of ["de", "en"] as const) {
      i18n.set(locale);
      const texts = stages.map((stage) => stageText(state({ stage, steps })));
      expect(new Set(texts).size).toBe(stages.length);
      expect(texts.some((text) => text.startsWith("upgrade."))).toBe(false);
    }
    i18n.set("de");
    expect(stageText(state())).toBe("Startet …");
    expect(stageText(state({ stage: "changing", steps }))).toBe("Schritt 2 von 2: Schema");
    expect(stageText(state({ stage: "changing" }))).toBe("Der Agent ändert den Code …");
  });

  it("nennt Ende und Grund", () => {
    const done = state({ ending: { kind: "done" } });
    expect(endingText(upgrade({}))).toEqual({ text: "Startet …", tone: "neutral" });
    expect(endingText(upgrade({ state: done })).tone).toBe("ok");
    expect(endingText(upgrade({ state: done, published: true })).text).toBe("Der Branch agent/zod ist bereit.");
    expect(endingText(upgrade({ state: done, published: true, pr_url: "https://x" })).text).toBe("Pull Request vorgeschlagen.");
    expect(endingText(upgrade({ state: state({ ending: { kind: "cancelled" } }) })).text).toBe("Angehalten.");
    i18n.set("en");
    const reason = "Auch nach 4 Nachbesserungen sind Prüfungen rot: Tests (Rust)";
    expect(endingText(upgrade({ state: state({ ending: { kind: "stopped", reason, detail: "" } }) }))).toEqual({
      text: "Checks are still failing after 4 rounds of fixes: Tests (Rust)",
      tone: "warn",
    });
  });

  it("zeigt die Prüfungen danach, sonst die davor", () => {
    const before = [{ name: "Tests (Node)", outcome: "failed" as const }];
    const after = [{ name: "Tests (Node)", outcome: "passed" as const }];
    expect(checks(state({ before }))).toEqual({ after: false, notes: before });
    expect(checks(state({ before, after }))).toEqual({ after: true, notes: after });
    expect(jumpText(jump)).toBe("zod 3.25.0 → 4.1.0");
    expect(placeText({ path: "a.js", line: 3, text: "" })).toBe("a.js:3");
  });
});
