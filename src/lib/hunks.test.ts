import { afterEach, describe, expect, it } from "vitest";
import { changeLabel, countHunks, lineNumber, type ReviewFile } from "./hunks";
import { i18n } from "./i18n/index.svelte";

afterEach(() => i18n.set("de"));

describe("hunks", () => {
  it("nimmt bevorzugt die neue Zeilennummer, sonst die alte", () => {
    expect(lineNumber({ kind: "added", old_line: null, new_line: 12, text: "x" })).toBe(12);
    expect(lineNumber({ kind: "removed", old_line: 7, new_line: null, text: "x" })).toBe(7);
    expect(lineNumber({ kind: "context", old_line: 3, new_line: 4, text: "x" })).toBe(4);
    expect(lineNumber({ kind: "context", old_line: null, new_line: null, text: "" })).toBeNull();
  });

  it("zählt Abschnitte über mehrere Dateien hinweg", () => {
    const hunk = (id: string) => ({ id, section: "", old_start: 1, new_start: 1, added: 1, removed: 0, lines: [] });
    const files: ReviewFile[] = [
      { path: "a.ts", change: "modified", whole_file: false, binary: false, hunks: [hunk("1"), hunk("2")] },
      { path: "b.ts", change: "added", whole_file: true, binary: false, hunks: [hunk("3")] },
      { path: "c.ts", change: "deleted", whole_file: true, binary: false, hunks: [] },
    ];
    expect(countHunks([])).toBe(0);
    expect(countHunks(files)).toBe(3);
  });

  it("liefert Änderungslabels in Deutsch und Englisch", () => {
    i18n.set("de");
    expect(changeLabel.added).toBe("neue Datei");
    expect(changeLabel.untracked).toBe("neue Datei");
    expect(changeLabel.modified).toBe("geändert");
    expect(changeLabel.deleted).toBe("gelöscht");
    expect(changeLabel.renamed).toBe("umbenannt");
    expect(changeLabel["type-change"]).toBe("Typ geändert");

    i18n.set("en");
    expect(changeLabel.added).toBe("new file");
    expect(changeLabel.untracked).toBe("new file");
    expect(changeLabel.modified).toBe("modified");
    expect(changeLabel.deleted).toBe("deleted");
    expect(changeLabel.renamed).toBe("renamed");
    expect(changeLabel["type-change"]).toBe("type changed");
  });
});
