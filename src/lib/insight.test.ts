import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { i18n } from "./i18n/index.svelte";
import { blameNotes, edgePath, insight, laneColor, laneX, PAGE, pagesFor, ROW, visibleRows, type Blame } from "./insight";

const commit = (id: string, author = "Mia") => ({ id, summary: `Änderung ${id}`, author, time: Math.floor(Date.now() / 1000) });

beforeEach(() => invoke.mockReset().mockResolvedValue(null));
afterEach(() => i18n.set("de"));

describe("Verlauf mit Zweigen", () => {
  it("zeichnet nur, was zu sehen ist, auch bei 50.000 Commits", () => {
    expect(visibleRows(0, 480, 0)).toEqual([0, 0]);
    expect(visibleRows(0, 480, 5)).toEqual([0, 5]);
    const [first, last] = visibleRows(25_000 * ROW, 480, 50_000);
    expect(first).toBeLessThan(25_000);
    expect(last).toBeGreaterThanOrEqual(25_016);
    expect(last - first).toBeLessThan(40);
    expect(visibleRows(50_000 * ROW, 480, 50_000)[1]).toBe(50_000);
  });

  it("bleibt gültig, wenn der Verlauf kürzer wird als die Leiste steht", () => {
    const [first, last] = visibleRows(9_000, 480, 10);
    expect(first).toBeLessThanOrEqual(last);
    expect(last).toBe(10);
  });

  it("nennt die Seiten zu den sichtbaren Zeilen", () => {
    expect(pagesFor([0, 0])).toEqual([]);
    expect(pagesFor([0, PAGE])).toEqual([0]);
    expect(pagesFor([PAGE - 1, PAGE + 1])).toEqual([0, 1]);
  });

  it("zieht gerade und geschwungene Linien von Zeile zu Zeile", () => {
    expect(edgePath({ from: 0, to: 0, color: 0 }, 0)).toBe(`M${laneX(0)} ${ROW / 2}V${ROW * 1.5}`);
    const bend = edgePath({ from: 0, to: 2, color: 1 }, 1);
    expect(bend).toContain("C");
    expect(bend.endsWith(`${laneX(2)} ${ROW * 2.5}`)).toBe(true);
    expect(laneColor(0)).toBe(laneColor(6));
  });
});

describe("Herkunft je Zeile", () => {
  it("beschriftet nur die erste Zeile eines Blocks und lässt neue Zeilen leer", () => {
    const blame: Blame = { commits: [commit("aaaaaaaaaa"), commit("bbbbbbbbbb", "Jonas")], lines: [0, 0, null, 0, 1] };
    const notes = blameNotes(blame);
    expect(notes.map((n) => n?.text.split(" · ")[0] ?? null)).toEqual(["Mia", "", null, "Mia", "Jonas"]);
    expect(notes[1]?.commit).toBe("aaaaaaaaaa");
    expect(notes[1]?.title).toContain("Änderung aaaaaaaaaa");
    expect(notes[1]?.title).toContain("aaaaaaa · Mia");
  });

  it("übersteht eine Angabe ohne passenden Commit", () => {
    expect(blameNotes({ commits: [], lines: [3] })).toEqual([null]);
  });
});

describe("Aufrufe", () => {
  it("geben die Angaben unter den Namen weiter, die der Kern erwartet", async () => {
    await insight.graph("/p", "head", 100, PAGE);
    expect(invoke).toHaveBeenLastCalledWith("git_graph", { repo: "/p", scope: "head", offset: 100, count: PAGE });
    await insight.blame("/p", "a.ts", "x");
    expect(invoke).toHaveBeenLastCalledWith("git_blame", { project: "/p", file: "a.ts", text: "x" });
    await insight.fileHistory("/p", "a.ts", 100);
    expect(invoke).toHaveBeenLastCalledWith("git_file_history", { project: "/p", file: "a.ts", limit: 100 });
    await insight.fileDiff("/p", { ...commit("c1"), kind: "renamed", path: "sub/neu.ts", renamed_from: "sub/alt.ts" });
    expect(invoke).toHaveBeenLastCalledWith("git_file_diff", { repo: "/p", sha: "c1", path: "sub/neu.ts", renamedFrom: "sub/alt.ts" });
  });
});
