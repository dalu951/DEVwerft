import { beforeEach, describe, expect, it } from "vitest";
import { sessionLines } from "#lib/archive";
import { cautions, resetText, type Outlook } from "#lib/checkpoint";
import type { SessionRecord } from "#lib/history";
import { i18n } from "#lib/i18n/index.svelte";

const outlook = (change: Partial<Outlook> = {}): Outlook => ({
  files: [{ path: "a.txt", fate: "changes" }],
  total: 1,
  untouched: [],
  commits: 0,
  other_branch: null,
  has_data: false,
  ...change,
});

describe("Zurückgehen", () => {
  beforeEach(() => i18n.set("de"));

  it("warnt nur vor dem, was zutrifft", () => {
    expect(cautions(outlook())).toEqual([]);
    const all = cautions(outlook({ commits: 2, other_branch: "main", has_data: true, untouched: ["a", "b", "c", "d"] }));
    expect(all).toHaveLength(4);
    expect(all[0]).toContain("„main“");
    expect(all[2]).toContain("2 Commits");
    expect(all[3]).toBe("Bleibt, wie es ist: a, b, c …");
  });

  it("sagt nichts, wenn sich keine Datei ändert", () => {
    expect(cautions(outlook({ files: [], total: 0, commits: 3 }))).toEqual([]);
  });

  it("steht im Verlauf zum Nachlesen", () => {
    const entries = [
      { type: "reset", task: "Umbau", to: "a", checkpoint: "b" },
      { type: "reset", task: null, to: "b", checkpoint: "c" },
    ];
    expect(sessionLines({ entries } as unknown as SessionRecord)).toEqual([
      { type: "note", text: resetText("Umbau") },
      { type: "note", text: "Zurücksetzen rückgängig gemacht" },
    ]);
    expect(resetText("Umbau")).toContain("vor „Umbau“");
  });
});
