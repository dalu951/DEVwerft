import { describe, expect, it } from "vitest";
import { diffLineClass } from "./git";

describe("git helpers", () => {
  it("klassifiziert Diff-Zeilen korrekt", () => {
    expect(diffLineClass("@@ -1,2 +1,3 @@")).toBe("hunk");
    expect(diffLineClass("+added")).toBe("add");
    expect(diffLineClass("+++ b/file.rs")).toBe("");
    expect(diffLineClass("-removed")).toBe("del");
    expect(diffLineClass("--- a/file.rs")).toBe("");
    expect(diffLineClass(" context")).toBe("");
  });
});
