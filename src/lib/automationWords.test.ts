import { invoke } from "@tauri-apps/api/core";
import { beforeEach, expect, it, vi } from "vitest";
import {
  agentHelps,
  daysText,
  monthDayText,
  parseClock,
  questionText,
  templateForm,
  TEMPLATES,
  timeText,
  wordsApi,
  type Ask,
  type Question,
  type Why,
} from "./automationWords";
import { automationsApi, draftOf, emptyForm } from "./automations";
import { i18n } from "./i18n/index.svelte";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => Promise.resolve(null)) }));

const question = (ask: Ask, why: Why): Question => ({ state: "question", ask, why, times: [], days: [], kinds: [], month_days: [], known: null, known_day: null });

/** Alle Paare, die `words::understand` in Rust liefert. */
const PAIRS: [Ask, Why][] = [
  ...(["missing", "once", "several", "rhythm", "except", "period"] as const).map((why): [Ask, Why] => ["days", why]),
  ...(["missing", "vague", "half-day", "midnight", "several"] as const).map((why): [Ask, Why] => ["time", why]),
  ["trigger", "several"],
  ["trigger", "event"],
  ["ci", "missing"],
  ["product", "missing"],
  ["after", "missing"],
  ...(["missing", "several", "except", "period"] as const).map((why): [Ask, Why] => ["month-day", why]),
];

beforeEach(() => {
  i18n.set("de");
  vi.mocked(invoke).mockClear();
});

it("hat zu jeder Rückfrage einen eigenen Text in beiden Sprachen", () => {
  for (const locale of ["de", "en"] as const) {
    i18n.set(locale);
    const texts = PAIRS.map(([ask, why]) => questionText(question(ask, why)));
    expect(new Set(texts).size).toBe(PAIRS.length);
    expect(texts.filter((text) => !text || text.startsWith("automations."))).toEqual([]);
  }
});

it("benennt Tage und Uhrzeiten", () => {
  expect(daysText([0, 1, 2, 3, 4, 5, 6])).toBe("Jeden Tag");
  expect(daysText([0, 1, 2, 3, 4])).toBe("Montag bis Freitag");
  expect(daysText([0])).toBe("Jeden Montag");
  expect(daysText([5, 6])).toBe("Samstag, Sonntag");
  expect(monthDayText(15)).toBe("Am 15. jedes Monats");
  expect(monthDayText(31)).toBe("Am letzten Tag des Monats");
  expect(timeText({ hour: 8, minute: 5 })).toBe("08:05 Uhr");
  expect(parseClock("08:05")).toEqual({ hour: 8, minute: 5 });
  expect(parseClock("")).toBeNull();
});

it("bietet den Agenten nur an, wenn im Satz keine Zeit zu finden war", () => {
  expect(agentHelps(question("days", "missing"), {})).toBe(true);
  expect(agentHelps(question("days", "missing"), { kind: "schedule" })).toBe(false);
  expect(agentHelps(question("days", "rhythm"), {})).toBe(false);
  expect(agentHelps(question("time", "missing"), {})).toBe(false);
});

it("fragt den Kern und erst nach dem Budget den Agenten", async () => {
  await wordsApi.read("Jeden Montag", { days: [0] });
  expect(invoke).toHaveBeenLastCalledWith("automation_read", { sentence: "Jeden Montag", answers: { days: [0] } });
  await wordsApi.ask("/p", "codex", "Irgendwann");
  const calls = vi.mocked(invoke).mock.calls;
  expect(calls.map((c) => c[0])).toContain("usage_budget_check");
  expect(calls.at(-1)).toEqual(["automation_ask", { project: "/p", harness: "codex", sentence: "Irgendwann", overBudget: false }]);
  await automationsApi.next({ kind: "ci", on: "red" });
  expect(invoke).toHaveBeenLastCalledWith("automation_next", { trigger: { kind: "ci", on: "red" } });
});

it("jede Vorlage füllt das Formular vollständig", () => {
  expect(TEMPLATES.length).toBeGreaterThanOrEqual(8);
  for (const locale of ["de", "en"] as const) {
    i18n.set(locale);
    const names = TEMPLATES.map((template) => {
      const draft = draftOf({ ...emptyForm(), ...templateForm(template) }, "/p", "claude");
      expect(draft.trigger).toEqual(template.trigger);
      expect(draft.task.length).toBeGreaterThan(40);
      return draft.name;
    });
    expect(new Set(names).size).toBe(TEMPLATES.length);
  }
});
