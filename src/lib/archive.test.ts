import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args), Channel: class {} }));

import {
  archiveApi,
  dayChoices,
  flowLines,
  keyOf,
  marks,
  refOf,
  searchWords,
  sessionLines,
  type ArchiveItem,
  type Offer,
} from "./archive";
import { flowApi, type FlowRecord } from "./flow";
import { handover } from "./handover.svelte";
import { historyApi, type SessionRecord, type SessionSummary } from "./history";

const summary: SessionSummary = {
  id: "a",
  project: "/p",
  harness: "claude",
  model: null,
  title: "Titel",
  started_at: 1,
  updated_at: 2,
  status: "done",
  cost_usd: null,
  tokens: null,
  turns: 1,
  can_resume: true,
};
const item: ArchiveItem = { kind: "session", summary, size: 1, snippet: [] };
const hits = (text: string, query: string) =>
  marks(text, searchWords(query))
    .filter((p) => p.hit)
    .map((p) => p.text);

describe("Suchwörter", () => {
  it("trennen an Leerzeichen, Anführungszeichen halten zusammen", () => {
    expect(searchWords('  Rabatt  "zwei Worte" „noch eins“ ')).toEqual(["Rabatt", "zwei Worte", "noch eins"]);
    expect(searchWords("“in English” too")).toEqual(["in English", "too"]);
    expect(searchWords(' "" ')).toEqual([]);
    expect(searchWords("a ".repeat(20))).toHaveLength(12);
  });
});

describe("Hervorheben", () => {
  it("findet ohne Rücksicht auf Groß und Klein und auf Akzente", () => {
    expect(hits("Die PRÜFUNG am Café", "prufung cafe")).toEqual(["PRÜFUNG", "Café"]);
    expect(hits("Pru\u0308fung", "prüf")).toEqual(["Pru\u0308f"]);
  });

  it("lässt den Text unverändert, auch mit Überschneidungen und Emojis", () => {
    const text = "👍 abcabc 👍 <b>abc</b>";
    const parts = marks(text, ["abca", "bcab", "👍"]);
    expect(parts.map((p) => p.text).join("")).toBe(text);
    expect(parts.filter((p) => p.hit).map((p) => p.text)).toEqual(["👍", "abca", "b", "👍"]);
    expect(marks("nichts", [])).toEqual([{ text: "nichts", hit: false }]);
    expect(marks("", ["x"])).toEqual([]);
    expect(marks("x", ["\u0308"])).toEqual([{ text: "x", hit: false }]);
  });
});

describe("Fristen", () => {
  it("behalten eine von Hand eingetragene Frist", () => {
    expect(dayChoices(null)).toEqual([30, 90, 180, 365]);
    expect(dayChoices(90)).toEqual([30, 90, 180, 365]);
    expect(dayChoices(45)).toEqual([30, 45, 90, 180, 365]);
  });
});

describe("Nachlesen", () => {
  it("zeigt alle Einträge einer Sitzung, auch Fragen mit Antwort", () => {
    const record = {
      ...summary,
      resume_id: null,
      entries: [
        { type: "task", text: "Los", files: ["bild.png"] },
        { type: "text", text: "Gut" },
        { type: "tool", name: "Bash", detail: "npm test", failed: true },
        { type: "notice", text: "Hinweis" },
        {
          type: "request",
          event: { kind: "question", request_id: "1", questions: [{ question: "Welche Farbe?" }] },
          answered: "Blau",
        },
        { type: "request", event: { kind: "approval", request_id: "2", tool: "Bash", detail: "rm x", reason: null }, answered: null },
        { type: "request", event: { kind: "notice", message: "x" }, answered: null },
        { type: "result", success: true, summary: "Fertig", cost: null, tokens: null },
      ],
    } as unknown as SessionRecord;
    expect(sessionLines(record)).toEqual([
      { type: "task", text: "Los", files: ["bild.png"] },
      { type: "text", text: "Gut" },
      { type: "tool", name: "Bash", text: "npm test", failed: true },
      { type: "note", text: "Hinweis" },
      { type: "note", text: "Welche Farbe?\nBlau" },
      { type: "note", text: "Bash rm x" },
      { type: "note", text: "" },
      { type: "result", success: true, text: "Fertig" },
    ]);
  });

  it("zeigt Ziel, Plan und Ergebnis eines Ablaufs", () => {
    const record = {
      title: "Rabatt",
      goal: "Rabatt",
      events: [
        { kind: "phase", phase: "plan", state: "running", detail: "beginnt" },
        { kind: "activity", phase: "plan", tool: "Read", detail: "a.ts" },
        { kind: "plan", text: "1. Test" },
        { kind: "phase", phase: "plan", state: "done", detail: "Plan steht" },
        { kind: "phase", phase: "tests", state: "done", detail: "" },
        { kind: "retry", phase: "verify", round: 2, reason: "Test rot" },
        { kind: "retry", phase: "verify", round: 3, reason: "" },
        { kind: "check", phase: "verify", name: "npm", outcome: "passed" },
        { kind: "finished", success: false, summary: "Halt", branch: null, commit: null, pr_url: null },
      ],
    } as unknown as FlowRecord;
    expect(flowLines(record)).toEqual([
      { type: "task", text: "Rabatt" },
      { type: "tool", name: "Read", text: "a.ts", failed: false },
      { type: "plan", text: "1. Test" },
      { type: "text", text: "Plan steht" },
      { type: "note", text: "Test rot" },
      { type: "result", success: false, text: "Halt" },
    ]);
  });
});

describe("Aufrufe", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockResolvedValue(undefined);
  });

  it("Entfernen legt überall in den Papierkorb", async () => {
    await historyApi.remove("a");
    await flowApi.remove("b");
    await archiveApi.discard(refOf(item));
    expect(invoke.mock.calls).toEqual([
      ["archive_discard", { item: { kind: "session", id: "a" } }],
      ["archive_discard", { item: { kind: "flow", id: "b" } }],
      ["archive_discard", { item: { kind: "session", id: "a" } }],
    ]);
    expect(keyOf(item)).toBe("session:a");
  });

  it("geben die Namen weiter, die das Backend erwartet", async () => {
    const offer: Offer = { harness: "codex", id: "x", title: "", started_at: 0, updated_at: 0 };
    await archiveApi.list(null, 50);
    await archiveApi.search("wort", "/p");
    await archiveApi.trash();
    await archiveApi.restore(refOf(item));
    await archiveApi.purge(null);
    await archiveApi.settings();
    await archiveApi.due(30);
    await archiveApi.setRule(null);
    await archiveApi.handoff(refOf(item), "de");
    await archiveApi.offers("/p");
    await archiveApi.adopt("/p", offer, "neu");
    expect(invoke.mock.calls).toEqual([
      ["archive_list", { project: null, limit: 50 }],
      ["archive_search", { query: "wort", project: "/p" }],
      ["archive_trash"],
      ["archive_restore", { item: { kind: "session", id: "a" } }],
      ["archive_purge", { items: null }],
      ["archive_settings"],
      ["archive_due", { afterDays: 30 }],
      ["archive_set_rule", { afterDays: null }],
      ["archive_handoff", { item: { kind: "session", id: "a" }, language: "de" }],
      ["terminal_offers", { project: "/p" }],
      ["terminal_adopt", { project: "/p", harness: "codex", id: "x", historyId: "neu" }],
    ]);
  });
});

describe("Übergabe an Sitzungen", () => {
  it("gilt einmal und nur für das eigene Projekt", () => {
    handover.set("/p", { kind: "brief", brief: "Text", from: "claude" });
    expect(handover.take("/q")).toBeNull();
    expect(handover.take("/p")).toEqual({ kind: "brief", brief: "Text", from: "claude" });
    expect(handover.take("/p")).toBeNull();
  });
});
