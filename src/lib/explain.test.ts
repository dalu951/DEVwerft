import { beforeEach, describe, expect, it, vi } from "vitest";

const calls = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("#lib/tauri", () => ({ invoke: calls.invoke }));
vi.mock("#lib/budget.svelte", () => ({ withBudget: (_: string, start: (over: boolean) => unknown) => start(false) }));

import { explanations, fromPhone, type Asker } from "./explain.svelte";
import { i18n } from "./i18n/index.svelte";

const choice = { question: "Welche Datenbank?", options: [{ label: "SQLite" }, { label: "PostgreSQL" }] };
const explanation = { about: "x", options: [{ meaning: "a", good: "", mind: "" }, { meaning: "b", good: "", mind: "" }], advice: "" };
let by: Extract<Asker, { project: string }>;
let run = 0;

beforeEach(() => {
  calls.invoke.mockReset();
  i18n.locale = "de";
  by = { project: `/p${run++}`, harness: "claude", topic: "Rezeptbuch" };
});

describe("Erklärungen", () => {
  it("schickt Frage, Thema und Sprache an den Agenten, der gefragt hat", async () => {
    calls.invoke.mockResolvedValue(explanation);
    const asked = explanations.ask(choice, by);
    expect(explanations.get(choice, by)).toEqual({ state: "busy" });
    await asked;
    expect(calls.invoke).toHaveBeenCalledWith("explain_choice", {
      project: by.project,
      harness: "claude",
      record: null,
      choice: { ...choice, topic: "Rezeptbuch" },
      language: "de",
      overBudget: false,
    });
    expect(explanations.get(choice, by)).toEqual({ state: "done", explanation });
  });

  it("fragt nur einmal, auch wenn die Antwort noch unterwegs ist", async () => {
    calls.invoke.mockResolvedValue(explanation);
    await Promise.all([explanations.ask(choice, by), explanations.ask(choice, by)]);
    await explanations.ask(choice, by);
    expect(calls.invoke).toHaveBeenCalledTimes(1);
  });

  it("fragt für eine andere Sprache oder ein anderes Projekt neu", async () => {
    calls.invoke.mockResolvedValue(explanation);
    await explanations.ask(choice, by);
    expect(explanations.get(choice, { ...by, project: "/anders" })).toBeUndefined();
    i18n.locale = "en";
    expect(explanations.get(choice, by)).toBeUndefined();
  });

  it("zeigt einen Fehler und versucht es auf Wunsch noch einmal", async () => {
    calls.invoke.mockRejectedValueOnce(new Error("Kein Netz.")).mockResolvedValue(explanation);
    await explanations.ask(choice, by);
    expect(explanations.get(choice, by)).toEqual({ state: "failed", error: "Kein Netz." });
    await explanations.ask(choice, by);
    expect(explanations.get(choice, by)?.state).toBe("done");
  });
});

describe("Erklärungen am Handy", () => {
  it("nennen dem Rechner nur, welche Frage gemeint ist", async () => {
    const ask = vi.fn().mockResolvedValue(explanation);
    const phone = fromPhone(ask, { what: "explain-request", session: 7, request: "r1" });
    await explanations.ask(choice, phone, 2);
    await explanations.ask(choice, phone, 2);
    expect(ask).toHaveBeenCalledOnce();
    expect(ask).toHaveBeenCalledWith({ what: "explain-request", session: 7, request: "r1", question: 2, language: "de" });
    expect(calls.invoke).not.toHaveBeenCalled();
    expect(explanations.get(choice, phone)).toEqual({ state: "done", explanation });
    expect(explanations.get(choice, fromPhone(ask, { what: "explain-request", session: 8, request: "r1" }))).toBeUndefined();
  });
});
