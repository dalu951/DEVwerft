import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  automationsApi,
  dayName,
  draftOf,
  emptyForm,
  formOf,
  late,
  levels,
  stateOf,
  triggerText,
  troubled,
  usable,
  type Automation,
  type Run,
  type Trigger,
} from "./automations";
import type { HarnessInfo } from "./harness";
import { i18n } from "./i18n/index.svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));

const run = (over: Partial<Run> = {}): Run => ({
  id: "1-1",
  started: 0,
  finished: null,
  cause: "schedule",
  status: "done",
  slot: null,
  subjects: [],
  more: 0,
  hidden: [],
  report: "",
  cost_usd: null,
  tokens: null,
  worktree: null,
  files: [],
  checks: [],
  ...over,
});

const automation = (over: Partial<Automation> = {}): Automation => ({
  ...draftOf({ ...emptyForm(), name: "A", task: "T" }, "/p", "claude"),
  id: "1",
  enabled: true,
  problem: null,
  runs: [],
  next_run: null,
  hold: null,
  used: { runs: 0, usd: 0, tokens: 0 },
  ...over,
});

const harness = (over: Partial<HarnessInfo>) =>
  ({
    kind: "claude",
    installed: true,
    unattended: true,
    autonomy: ["read-only", "careful", "autonomous"],
    ...over,
  }) as HarnessInfo;

beforeEach(() => {
  i18n.set("de");
  vi.mocked(invoke).mockClear();
});

describe("Formular", () => {
  it("überlebt Speichern und Ändern unverändert", () => {
    const triggers: Trigger[] = [
      { kind: "schedule", days: [0, 4], hour: 7, minute: 5 },
      { kind: "issue", contains: "bug", mine_only: true },
      { kind: "comment", contains: "", mine_only: false },
      { kind: "ci", on: "any" },
    ];
    for (const trigger of triggers) {
      for (const limits of [
        { runs_per_day: 2, monthly_usd: 1.5, monthly_tokens: 2_500_000 },
        { runs_per_day: 1, monthly_usd: null, monthly_tokens: null },
      ]) {
        const draft = { ...automation(), trigger, limits, autonomy: "careful" as const };
        const { project, name, task, harness: agent, autonomy } = draft;
        expect(draftOf(formOf(draft), "/p", "claude")).toEqual({
          project,
          name,
          task,
          trigger,
          limits,
          harness: agent,
          autonomy,
        });
      }
    }
  });

  it("nimmt Eingaben, wie Menschen sie tippen", () => {
    const form = { ...emptyForm(), task: " Bericht ", days: [6, 0], time: "", usd: "2,50", runsPerDay: "" };
    const draft = draftOf(form, "/p", "codex");
    expect(draft.task).toBe("Bericht");
    expect(draft.trigger).toEqual({ kind: "schedule", days: [0, 6], hour: 0, minute: 0 });
    expect(draft.limits).toEqual({ runs_per_day: 0, monthly_usd: 2.5, monthly_tokens: null });
  });
});

describe("Agenten", () => {
  it("bietet nur an, wer ohne Aufsicht und auch bloß lesen kann", () => {
    const kimi = harness({ kind: "kimi", unattended: false });
    const free = harness({ kind: "qwen", autonomy: ["autonomous"] });
    const missing = harness({ kind: "codex", installed: false });
    expect(usable([harness({}), kimi, free, missing]).map((h) => h.kind)).toEqual(["claude"]);
  });

  it("gibt bei Ereignissen nie freie Hand", () => {
    expect(levels(harness({}), "schedule")).toContain("autonomous");
    for (const kind of ["issue", "comment", "ci"] as const) {
      expect(levels(harness({}), kind)).toEqual(["read-only", "careful"]);
    }
    expect(levels(undefined, "issue")).toEqual([]);
  });
});

describe("Sätze", () => {
  it("beschreibt den Auslöser", () => {
    const at = (days: number[]): Trigger => ({ kind: "schedule", days, hour: 9, minute: 5 });
    expect(triggerText(at([0, 1, 2, 3, 4, 5, 6]))).toBe("Jeden Tag um 09:05 Uhr");
    expect(triggerText(at([0, 1, 2, 3, 4]))).toBe("Montag bis Freitag um 09:05 Uhr");
    expect(triggerText(at([5]))).toBe("Jeden Samstag um 09:05 Uhr");
    expect(triggerText(at([0, 2]))).toBe("Mo, Mi um 09:05 Uhr");
    expect(triggerText({ kind: "issue", contains: "bug", mine_only: true })).toBe(
      "Bei neuen Issues, mit „bug“, nur von mir",
    );
    expect(triggerText({ kind: "ci", on: "red" })).toBe("Wenn die CI rot wird");
    i18n.set("en");
    expect(triggerText({ kind: "comment", contains: "", mine_only: false })).toBe("On new comments");
    expect(dayName(0, "long")).toBe("Monday");
  });

  it("nennt den wichtigsten Zustand zuerst", () => {
    expect(stateOf(automation({ enabled: false, runs: [run({ status: "running" })] }), true)).toBe("running");
    expect(stateOf(automation({ enabled: false, problem: "x" }), true)).toBe("off");
    expect(stateOf(automation({ hold: "budget" }), true)).toBe("paused");
    expect(stateOf(automation({ hold: "budget", problem: "x" }), false)).toBe("budget");
    expect(stateOf(automation({ problem: "x" }), false)).toBe("problem");
    expect(stateOf(automation(), false)).toBe("on");
  });

  it("erkennt nachgeholte Läufe und rote Prüfungen", () => {
    const slot = "2026-12-23T09:00:00";
    const planned = new Date(slot).getTime() / 1000;
    expect(late(run({ slot, started: planned + 30 }))).toBe(false);
    expect(late(run({ slot, started: planned + 3600 }))).toBe(true);
    expect(late(run())).toBe(false);
    expect(troubled(run({ checks: [{ name: "Tests", outcome: "unavailable" }] }))).toBe(false);
    expect(troubled(run({ checks: [{ name: "Tests", outcome: "timed-out" }] }))).toBe(true);
  });
});

it("fragt vor dem Probelauf nach Budget und Freigabe", async () => {
  await automationsApi.trial("/p", "7");
  const calls = vi.mocked(invoke).mock.calls;
  expect(calls.map((c) => c[0])).toContain("usage_budget_check");
  expect(calls.at(-1)).toEqual(["automation_trial", { id: "7", overBudget: false }]);
});
