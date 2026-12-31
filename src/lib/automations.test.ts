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
  predecessors,
  stateOf,
  suggestedForm,
  triggerText,
  troubled,
  usable,
  type Automation,
  type Run,
  type Suggestion,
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
  again: false,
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
  resumes: null,
  next_run: null,
  hold: null,
  used: { runs: 0, usd: 0, tokens: 0 },
  ...over,
});

const harness = (over: Partial<HarnessInfo>) =>
  ({ kind: "claude", installed: true, autonomy: ["read-only", "careful", "autonomous"], ...over }) as HarnessInfo;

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
      { kind: "monthly", day: 31, hour: 18, minute: 30 },
      { kind: "merged", contains: "doku", mine_only: true },
      { kind: "release" },
      { kind: "care" },
      { kind: "product", on: "up" },
      { kind: "after", automation: "7" },
    ];
    for (const trigger of triggers) {
      for (const limits of [
        { runs_per_day: 2, monthly_usd: 1.5, monthly_tokens: 2_500_000 },
        { runs_per_day: 1, monthly_usd: null, monthly_tokens: null },
      ]) {
        const draft = { ...automation(), trigger, limits, autonomy: "careful" as const };
        const { project, name, task, harness: agent, autonomy } = draft;
        expect(draftOf(formOf(draft), "/p", "claude")).toEqual({ project, name, task, trigger, limits, harness: agent, autonomy });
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
  it("bietet nur an, wer auch bloß lesen kann", () => {
    const kimi = harness({ kind: "kimi", autonomy: ["autonomous"] });
    const missing = harness({ kind: "codex", installed: false });
    expect(usable([harness({}), kimi, missing]).map((h) => h.kind)).toEqual(["claude"]);
  });

  it("gibt bei Ereignissen nie freie Hand", () => {
    expect(levels(harness({}), "schedule")).toContain("autonomous");
    for (const kind of ["issue", "comment", "ci", "merged", "release", "care", "after"] as const) {
      expect(levels(harness({}), kind)).toEqual(["read-only", "careful"]);
    }
    // Hier schreibt niemand mit.
    for (const kind of ["monthly", "product"] as const) expect(levels(harness({}), kind)).toContain("autonomous");
    expect(levels(undefined, "issue")).toEqual([]);
  });
});

describe("Ketten", () => {
  const after = (id: string, before: string) => automation({ id, name: id, trigger: { kind: "after", automation: before } });
  const ids = (all: Automation[], id: string | null) => predecessors(all, id).map((a) => a.id);

  it("bietet nur an, was höchstens drei Glieder ergibt und nicht im Kreis läuft", () => {
    const all = [automation({ id: "a" }), after("b", "a"), after("c", "b"), automation({ id: "z" })];
    expect(ids(all, null)).toEqual(["a", "b", "z"]);
    expect(ids(all, "a")).toEqual([]);
    expect(ids(all, "b")).toEqual(["a", "z"]);
    expect(ids(all, "c")).toEqual(["a", "b", "z"]);
    expect(ids(all, "z")).toEqual(["a", "b"]);
  });

  it("kommt mit Kreisen und Lücken aus einer fremden Datei zurecht", () => {
    expect(ids([after("a", "b"), after("b", "a"), after("c", "weg")], null)).toEqual(["c"]);
    expect(ids([after("a", "b"), after("b", "a")], "a")).toEqual([]);
  });
});

describe("Sätze", () => {
  it("beschreibt die neuen Auslöser", () => {
    const monthly = (day: number): Trigger => ({ kind: "monthly", day, hour: 9, minute: 0 });
    expect(triggerText(monthly(15))).toBe("Am 15. jedes Monats um 09:00 Uhr");
    expect(triggerText(monthly(31))).toBe("Am letzten Tag jedes Monats um 09:00 Uhr");
    expect(triggerText({ kind: "merged", contains: "", mine_only: true })).toBe("Bei zusammengeführten Pull Requests, nur von mir");
    expect(triggerText({ kind: "release" })).toBe("Bei jeder neuen Version");
    expect(triggerText({ kind: "product", on: "down" })).toBe("Wenn das Produkt gestört ist");
    expect(triggerText({ kind: "care" })).toBe("Wenn die Repo-Pflege fertig ist");
    expect(triggerText({ kind: "after", automation: "1" }, [automation({ name: "Bericht" })])).toBe("Wenn „Bericht“ fertig ist");
    expect(triggerText({ kind: "after", automation: "9" })).toBe("Nach einer Automation, die es nicht mehr gibt");
  });

  it("beschreibt den Auslöser", () => {
    const at = (days: number[]): Trigger => ({ kind: "schedule", days, hour: 9, minute: 5 });
    expect(triggerText(at([0, 1, 2, 3, 4, 5, 6]))).toBe("Jeden Tag um 09:05 Uhr");
    expect(triggerText(at([0, 1, 2, 3, 4]))).toBe("Montag bis Freitag um 09:05 Uhr");
    expect(triggerText(at([5]))).toBe("Jeden Samstag um 09:05 Uhr");
    expect(triggerText(at([0, 2]))).toBe("Mo, Mi um 09:05 Uhr");
    expect(triggerText({ kind: "issue", contains: "bug", mine_only: true })).toBe("Bei neuen Issues, mit „bug“, nur von mir");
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

  it("wartet nach einer Nutzungsgrenze, auch wenn es für heute genug wäre", () => {
    expect(stateOf(automation({ resumes: 9 }), false)).toBe("limit");
    expect(stateOf(automation({ resumes: 9, hold: "runs-per-day" }), false)).toBe("limit");
    expect(stateOf(automation({ resumes: 9, hold: "budget" }), false)).toBe("budget");
    expect(stateOf(automation({ resumes: 9, problem: "x" }), false)).toBe("problem");
    expect(stateOf(automation({ resumes: 9 }), true)).toBe("paused");
  });

  it("erkennt nachgeholte Läufe und rote Prüfungen", () => {
    const slot = "2026-12-23T09:00:00";
    const planned = new Date(slot).getTime() / 1000;
    expect(late(run({ slot, started: planned + 30 }))).toBe(false);
    expect(late(run({ slot, started: planned + 3600 }))).toBe(true);
    expect(late(run())).toBe(false);
    // Die Wiederholung nennt ihren eigenen Grund.
    expect(late(run({ slot, started: planned + 3600, again: true }))).toBe(false);
    expect(troubled(run({ checks: [{ name: "Tests", outcome: "unavailable" }] }))).toBe(false);
    expect(troubled(run({ checks: [{ name: "Tests", outcome: "timed-out" }] }))).toBe(true);
  });
});

it("sagt die Wiederholung ab", async () => {
  await automationsApi.skip("7");
  expect(vi.mocked(invoke).mock.calls.at(-1)).toEqual(["automation_skip", { id: "7" }]);
});

it("fragt vor dem Probelauf nach Budget und Freigabe", async () => {
  await automationsApi.trial("/p", "7");
  const calls = vi.mocked(invoke).mock.calls;
  expect(calls.map((c) => c[0])).toContain("usage_budget_check");
  expect(calls.at(-1)).toEqual(["automation_trial", { id: "7", overBudget: false }]);
});

describe("Vorschlag aus Wiederholungen", () => {
  const found: Suggestion = {
    id: "7",
    project: "/p",
    task: "Schreib den Wochenbericht",
    trigger: { kind: "schedule", days: [0], hour: 8, minute: 15 },
    harness: "codex",
    days: 3,
    at: 0,
  };

  it("füllt das Formular aus, und der Agent darf nur lesen", () => {
    const form = { ...emptyForm(), ...suggestedForm(found) };
    expect(draftOf(form, "/p", "codex")).toMatchObject({ task: found.task, trigger: found.trigger, autonomy: "read-only" });
    expect(form.harness).toBe("codex");
  });

  it("fragt nach dem Projekt und antwortet mit der Kennung", async () => {
    await automationsApi.suggestion("/p");
    await automationsApi.settle("7");
    expect(invoke).toHaveBeenCalledWith("automation_suggestion", { project: "/p" });
    expect(invoke).toHaveBeenCalledWith("automation_suggestion_settle", { id: "7" });
  });
});
