import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  approvals,
  diffLines,
  leaks,
  place,
  prTalksApi,
  replies,
  suggested,
  type Round,
  type Talk,
  type TalksOverview,
} from "./prTalks";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke, Channel: class {} }));

beforeEach(() => invoke.mockResolvedValue(null));
afterEach(() => invoke.mockReset());

const talk = (id: string, more: Partial<Talk> = {}): Talk => ({
  id,
  spot: { path: "src/a.ts", line: 3, old: false },
  resolved: false,
  can_resolve: true,
  outdated: false,
  comments: [],
  url: null,
  ...more,
});

const round = (more: Partial<Round> = {}): Round => ({
  number: 3,
  branch: "suche",
  harness: "claude",
  stage: "ready",
  at: 1,
  summary: "",
  drafts: [
    { talk: talk("a"), reply: "Umbenannt.", done: true, sent: false },
    { talk: talk("b", { spot: null, can_resolve: false }), reply: "Ja.", done: true, sent: false },
    { talk: talk("c"), reply: "", done: true, sent: false },
    { talk: talk("d"), reply: "Schon dort.", done: true, sent: true },
  ],
  commit: "abc",
  pushed: false,
  files: ["src/a.ts"],
  checks: [],
  hidden: [],
  ...more,
});

describe("Gespräche in Pull Requests", () => {
  it("nennt die Stelle", () => {
    expect(place(talk("a"))).toBe("src/a.ts:3");
    expect(place(talk("a", { spot: { path: "b.ts", line: null, old: false } }))).toBe("b.ts");
    expect(place(talk("a", { spot: null }))).toBeNull();
  });

  it("schlägt höchstens so viele vor, wie in einen Durchgang passen", () => {
    const talks = ["a", "b", "c", "d"].map((id) => ({ ...talk(id), open: true, chosen: id !== "a" }));
    expect(suggested({ talks, at_once: 2 } as TalksOverview)).toEqual(["b", "c"]);
  });

  it("sendet nur Gewähltes mit Inhalt", () => {
    const edited = replies(round());
    // Gesendetes steht nicht mehr zur Wahl, Leeres ist nicht angehakt.
    expect(Object.keys(edited)).toEqual(["a", "b", "c"]);
    expect(edited.c.send).toBe(false);
    expect(approvals(edited)).toEqual([
      { talk: "a", reply: "Umbenannt.", resolve: true },
      { talk: "b", reply: "Ja.", resolve: false },
    ]);
    edited.a.text = "  Anders. ";
    edited.b.send = false;
    edited.c.send = true;
    expect(approvals(edited)).toEqual([
      { talk: "a", reply: "Anders.", resolve: true },
      { talk: "c", reply: "", resolve: true },
    ]);
  });

  it("erkennt Zugangsdaten in den Änderungen", () => {
    const checks = [{ name: "Secret-Scan", outcome: "failed" as const }];
    expect(leaks(round({ checks }))).toBe(true);
    expect(leaks(round({ checks, commit: null }))).toBe(false);
    expect(leaks(round({ checks: [{ name: "Tests", outcome: "failed" }] }))).toBe(false);
  });

  it("ordnet die Zeilen eines Diffs ein", () => {
    const diff =
      "diff --git a/alt.ts b/neu.ts\nindex 1..2 100644\n--- a/alt.ts\n+++ b/neu.ts\n@@ -1,2 +1,2 @@\n gleich\n--- weg\n+++ da\n";
    expect(diffLines(diff)).toEqual([
      { kind: "file", text: "neu.ts" },
      { kind: "hunk", text: "@@ -1,2 +1,2 @@" },
      { kind: "same", text: " gleich" },
      { kind: "removed", text: "--- weg" },
      { kind: "added", text: "+++ da" },
    ]);
    expect(diffLines("")).toEqual([]);
  });

  it("startet nur mit Budget und reicht die Auswahl weiter", async () => {
    await prTalksApi.start("/p", 3, ["a"], "claude", true);
    expect(invoke).toHaveBeenCalledWith("usage_budget_check", { project: "/p" });
    expect(invoke).toHaveBeenLastCalledWith("talks_start", {
      repo: "/p",
      number: 3,
      talks: ["a"],
      harness: "claude",
      hooks: true,
      overBudget: false,
    });
  });

  it("ruft die Befehle mit Projekt und Nummer auf", async () => {
    const approval = { talk: "a", reply: "Ja", resolve: false };
    await prTalksApi.load("/p", 3);
    await prTalksApi.stop("/p", 3);
    await prTalksApi.diff("/p", 3);
    await prTalksApi.discard("/p", 3);
    await prTalksApi.send("/p", 3, [approval]);
    await prTalksApi.answer("/p", 3, approval);
    await prTalksApi.canRerunCi("/p");
    await prTalksApi.rerunCi("/p", "abc1234");
    expect(invoke.mock.calls).toEqual([
      ["talks_load", { repo: "/p", number: 3 }],
      ["talks_stop", { repo: "/p", number: 3 }],
      ["talks_diff", { repo: "/p", number: 3 }],
      ["talks_discard", { repo: "/p", number: 3 }],
      ["talks_send", { repo: "/p", number: 3, approvals: [approval] }],
      ["talks_answer", { repo: "/p", number: 3, approval }],
      ["ci_can_rerun", { repo: "/p" }],
      ["ci_rerun", { repo: "/p", sha: "abc1234" }],
    ]);
  });
});
