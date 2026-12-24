import { describe, expect, it } from "vitest";
import { commitProblemText, commitRuleNotes, diffLineClass, type CommitProblem } from "./git";

describe("git helpers", () => {
  it("klassifiziert Diff-Zeilen korrekt", () => {
    expect(diffLineClass("@@ -1,2 +1,3 @@")).toBe("hunk");
    expect(diffLineClass("+added")).toBe("add");
    expect(diffLineClass("+++ b/file.rs")).toBe("");
    expect(diffLineClass("-removed")).toBe("del");
    expect(diffLineClass("--- a/file.rs")).toBe("");
    expect(diffLineClass(" context")).toBe("");
  });

  it("nennt nur Regeln, die beim Commit gelten", () => {
    expect(commitRuleNotes({ hooks: [], signed: false, lfs: false, problems: [] })).toEqual([]);
    const notes = commitRuleNotes({ hooks: ["pre-commit", "commit-msg"], signed: true, lfs: true, problems: [] });
    expect(notes).toHaveLength(3);
    expect(notes[0]).toContain("pre-commit, commit-msg");
  });

  it("erklärt jedes Hindernis mit der betroffenen Datei", () => {
    const kinds = ["lfs-missing", "dirty-submodule", "nested-repository"] as const;
    for (const kind of kinds) {
      const problem: CommitProblem = { kind, path: "teile/lib" };
      expect(commitProblemText(problem)).toContain("teile/lib");
    }
    const left = commitProblemText({ kind: "conflict-markers", path: "teile/lib", line: 12 });
    expect(left).toContain("teile/lib");
    expect(left).toContain("12");
    expect(commitProblemText({ kind: "git-missing" })).toContain("Git");
  });
});
